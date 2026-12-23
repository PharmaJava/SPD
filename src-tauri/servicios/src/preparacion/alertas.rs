//! A quién afecta una alerta de calidad: `previsualizarAlertaCalidad` (antes de guardarla), `afectadosAlertaCalidad`
//! (una ya registrada) y `vistaAfectadosAlerta` (la lista para imprimir).
//!
//! El cruce es el de siempre (`envases::trazabilidad_de`, con las claves del dominio) y dónde está cada cosa lo decide
//! `alta_alerta`. Aquí sólo se ponen los nombres y los teléfonos. Nada se retira ni se cambia: son LECTURAS, y se auditan
//! porque enseñan de golpe datos de salud de muchos pacientes. No se consulta nada en internet.

use std::collections::{BTreeMap, HashMap};

use rusqlite::params_from_iter;
use spd_dominio::alertas_calidad::{AlertaCalidad, TrazabilidadAlerta};
use spd_dominio::alta_alerta::{
    alcance, comprobar_alta, situacion_blister, situacion_caja, AlcanceAlerta, SituacionBlister,
    SituacionCaja,
};
use spd_dominio::etiquetas::escapar_html as esc;

use super::entrega::{fecha_hora_local, linea_farmacia, CSS_JUSTIFICANTE};
use super::util::*;
use crate::bd::Bd;
use crate::cima::url_aemps;
use crate::clinica::envases::{enlace_aemps, trazabilidad_de};
use crate::contexto::{Contexto, DatosAuditoria};
use crate::contrato::{
    AfectadosAlerta, AlertaCalidadEntrada, BlisterAfectado, CajaAfectada, EstadoPreparacion,
    PacienteAfectado, VistaImprimible,
};
use crate::error::ResultadoSpd;

/// Paciente con sus teléfonos y los de su centro. Si no hay ninguno, el del primer contacto que tenga.
fn leer_pacientes(bd: &Bd, ids: &[i64]) -> ResultadoSpd<HashMap<i64, PacienteAfectado>> {
    let mut m = HashMap::new();
    for t in ids.chunks(400) {
        for r in todas(
            bd,
            &format!(
                "SELECT pa.id, pa.nombre, pa.apellido1, pa.apellido2, pa.habitacion, pa.telefono, pa.telefono2,
                        c.nombre AS centro, c.telefono AS centro_telefono,
                        (SELECT co.nombre || ': ' || co.telefono FROM contacto co
                          WHERE co.paciente_id = pa.id AND co.baja_en IS NULL AND trim(COALESCE(co.telefono, '')) <> ''
                          ORDER BY co.id LIMIT 1) AS contacto
                   FROM paciente pa LEFT JOIN centro c ON c.id = pa.centro_id WHERE pa.id IN ({})",
                marcadores(t.len())
            ),
            params_from_iter(t.iter()),
        )? {
            let id = js_num(campo(&r, "id")) as i64;
            let telefonos: Vec<String> = ["telefono", "telefono2"]
                .iter()
                .filter_map(|k| texto_no_vacio(campo(&r, k)).map(|s| s.trim().to_string()))
                .collect();
            let telefono = (!telefonos.is_empty()).then(|| telefonos.join(" / "));
            let centro_telefono = opt_texto(campo(&r, "centro_telefono")).filter(|s| !s.trim().is_empty());
            let contacto = (telefono.is_none() && centro_telefono.is_none())
                .then(|| opt_texto(campo(&r, "contacto")))
                .flatten();
            m.insert(
                id,
                PacienteAfectado {
                    id,
                    nombre: nombre_completo(&r),
                    centro: opt_texto(campo(&r, "centro")),
                    habitacion: opt_texto(campo(&r, "habitacion")).filter(|s| !s.trim().is_empty()),
                    telefono,
                    centro_telefono,
                    contacto,
                },
            );
        }
    }
    Ok(m)
}

fn nombre_medicamento(bd: &Bd, cn: &str) -> ResultadoSpd<Option<String>> {
    Ok(
        una(bd, "SELECT nombre FROM medicamento WHERE cn = ?", [cn])?
            .and_then(|r| opt_texto(campo(&r, "nombre"))),
    )
}

/// Pone nombres, teléfonos y situación a lo que ha dado el cruce.
fn componer(
    bd: &Bd,
    t: &TrazabilidadAlerta,
    alc: AlcanceAlerta,
    id: Option<i64>,
    url: Option<String>,
    hoy: &str,
) -> ResultadoSpd<AfectadosAlerta> {
    let mut ids: Vec<i64> = t
        .envases
        .iter()
        .filter_map(|e| e.paciente_id)
        .chain(t.preparaciones.iter().map(|p| p.paciente_id))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    let pacientes = leer_pacientes(bd, &ids)?;
    let paciente = |id: i64| {
        pacientes
            .get(&id)
            .cloned()
            .ok_or_else(|| interno("paciente afectado"))
    };
    let mut nombres: HashMap<String, String> = HashMap::new();
    for e in &t.envases {
        if !nombres.contains_key(&e.cn) {
            let n = nombre_medicamento(bd, &e.cn)?.unwrap_or_else(|| format!("CN {}", e.cn));
            nombres.insert(e.cn.clone(), n);
        }
    }
    let nombre_de = |cn: &str| nombres.get(cn).cloned().unwrap_or_default();

    let (mut cajas, mut cajas_en_casa) = (Vec::new(), Vec::new());
    for e in &t.envases {
        let aparte = e.aparte == Some(true);
        let destino = match situacion_caja(e.estado, aparte) {
            SituacionCaja::EnCustodia => &mut cajas,
            SituacionCaja::EnCasa => &mut cajas_en_casa,
            SituacionCaja::Fuera => continue,
        };
        // Una caja sin paciente no debería existir: el cruce ya lo avisa.
        let Some(pid) = e.paciente_id else { continue };
        destino.push(CajaAfectada {
            envase_id: e.id,
            paciente: paciente(pid)?,
            medicamento: nombre_de(&e.cn),
            cn: e.cn.clone(),
            lote: e.lote.clone(),
            caducidad: e.caducidad.clone(),
            unidades_restantes: e.unidades_restantes,
            aparte,
        });
    }

    let (mut sin_entregar, mut entregados) = (Vec::new(), Vec::new());
    for p in &t.preparaciones {
        let r = una(
            bd,
            "SELECT id_publico, fecha_inicio, fecha_fin, estado FROM preparacion WHERE id = ?",
            [p.preparacion_id],
        )?
        .ok_or_else(|| interno("preparación afectada"))?;
        let fecha_fin = js_texto(campo(&r, "fecha_fin"));
        let situacion = situacion_blister(p.actuacion, &fecha_fin, hoy);
        if situacion == SituacionBlister::SinEfecto {
            continue;
        }
        // Medicamento y lotes afectados que lleva dentro (ordenados y sin repetir).
        let mut dentro: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for e in t.envases.iter().filter(|e| p.envase_ids.contains(&e.id)) {
            let lotes = dentro.entry(nombre_de(&e.cn)).or_default();
            if !lotes.contains(&e.lote) {
                lotes.push(e.lote.clone());
            }
        }
        let b = BlisterAfectado {
            preparacion_id: p.preparacion_id,
            id_publico: js_texto(campo(&r, "id_publico")),
            paciente: paciente(p.paciente_id)?,
            fecha_inicio: js_texto(campo(&r, "fecha_inicio")),
            fecha_fin,
            estado: serde_json::from_value(campo(&r, "estado").clone())
                .unwrap_or(EstadoPreparacion::Entregado),
            entregado_en: p.entregado_en.clone(),
            en_curso: situacion == SituacionBlister::Entregado { en_curso: true },
            contenido: dentro
                .iter()
                .map(|(m, l)| format!("{m}, lote {}", l.join(" y ")))
                .collect::<Vec<_>>()
                .join("; "),
        };
        match situacion {
            SituacionBlister::Entregado { .. } => entregados.push(b),
            _ => sin_entregar.push(b),
        }
    }
    // Primero a quien todavía lo está tomando; después, lo más reciente.
    entregados.sort_by(|a, b| {
        b.en_curso
            .cmp(&a.en_curso)
            .then(b.fecha_fin.cmp(&a.fecha_fin))
            .then(a.paciente.nombre.cmp(&b.paciente.nombre))
    });
    sin_entregar.sort_by(|a, b| a.fecha_inicio.cmp(&b.fecha_inicio));

    let a = &t.alerta;
    let medicamento = match a.cn.as_deref() {
        Some(cn) => nombre_medicamento(bd, cn)?,
        None => None,
    };
    Ok(AfectadosAlerta {
        id,
        referencia: a.referencia.clone(),
        cn: a.cn.clone(),
        lote: a.lote.clone(),
        fecha: a.fecha.clone(),
        descripcion: a.descripcion.clone(),
        url,
        alcance: alc,
        medicamento,
        cajas,
        cajas_en_casa,
        blisteres_sin_entregar: sin_entregar,
        blisteres_entregados: entregados,
        avisos: t.avisos.clone(),
    })
}

fn describir(referencia: &str, cn: Option<&str>, lote: Option<&str>) -> String {
    let mut s = format!("alerta {referencia}");
    if let Some(c) = cn {
        s += &format!(", CN {c}");
    }
    match lote {
        Some(l) => s += &format!(", lote «{l}»"),
        None => s += ", todos los lotes",
    }
    s
}

/// Lo que afectaría una alerta que TODAVÍA no se ha guardado. Comprueba lo escrito igual que al guardarla.
pub fn previsualizar_alerta(
    ctx: &dyn Contexto,
    a: &AlertaCalidadEntrada,
) -> ResultadoSpd<AfectadosAlerta> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let hoy = hoy_iso(ctx);
    let alta = comprobar_alta(
        &a.referencia,
        a.cn.as_deref(),
        a.lote.as_deref(),
        a.fecha.as_deref(),
        &hoy,
    )
    .map_err(invalido)?;
    let url = enlace_aemps(a.url.as_deref())?;
    ctx.auditar(
        DatosAuditoria::new("consultar", "alerta_calidad").con_motivo(format!(
            "a quién afectaría la {} (antes de registrarla)",
            describir(&alta.referencia, alta.cn.as_deref(), alta.lote.as_deref())
        )),
    )?;
    let t = trazabilidad_de(
        bd,
        &AlertaCalidad {
            referencia: alta.referencia.clone(),
            cn: alta.cn.clone(),
            lote: alta.lote.clone(),
            fecha: alta.fecha.clone(),
            descripcion: texto_o_null(a.descripcion.as_deref()),
        },
    )?;
    let ya = una(
        bd,
        "SELECT id FROM alerta_calidad WHERE referencia = ? AND cn IS ? AND lote IS ?",
        rusqlite::params![alta.referencia, alta.cn, alta.lote],
    )?
    .map(|r| js_num(campo(&r, "id")) as i64);
    let r = componer(bd, &t, alta.alcance, ya, url, &hoy)?;
    ctx.persistir();
    Ok(r)
}

fn leer_afectados(ctx: &dyn Contexto, id: f64, para: &str) -> ResultadoSpd<AfectadosAlerta> {
    let bd = bd(ctx)?;
    let no_existe = || no_encontrado("Esa alerta no está registrada.");
    if !(id.is_finite() && id.fract() == 0.0 && id > 0.0) {
        return Err(no_existe());
    }
    let id = id as i64;
    let r = una(
        bd,
        "SELECT referencia, cn, lote, fecha, descripcion, url FROM alerta_calidad WHERE id = ?",
        [id],
    )?
    .ok_or_else(no_existe)?;
    let opt = |k: &str| opt_texto(campo(&r, k)).filter(|s| !s.trim().is_empty());
    let alerta = AlertaCalidad {
        referencia: js_texto(campo(&r, "referencia")),
        cn: opt("cn"),
        lote: opt("lote"),
        fecha: opt("fecha"),
        descripcion: opt("descripcion"),
    };
    let alc = alcance(alerta.cn.as_deref(), alerta.lote.as_deref()).ok_or_else(|| {
        invalido(
            "Esta alerta no lleva CN ni lote: no se puede saber a quién afecta. Revísala a mano.",
        )
    })?;
    ctx.auditar(
        DatosAuditoria::new("consultar", "alerta_calidad")
            .con_id(id)
            .con_motivo(format!(
                "{para} de la {}",
                describir(
                    &alerta.referencia,
                    alerta.cn.as_deref(),
                    alerta.lote.as_deref()
                )
            )),
    )?;
    let t = trazabilidad_de(bd, &alerta)?;
    componer(
        bd,
        &t,
        alc,
        Some(id),
        url_aemps(Some(campo(&r, "url"))),
        &hoy_iso(ctx),
    )
}

/// A quién afecta HOY una alerta ya registrada.
pub fn afectados_alerta(ctx: &dyn Contexto, id: f64) -> ResultadoSpd<AfectadosAlerta> {
    exigir_sesion(ctx)?;
    let r = leer_afectados(ctx, id, "pacientes afectados")?;
    ctx.persistir();
    Ok(r)
}

fn telefono_html(p: &PacienteAfectado) -> String {
    let mut l = Vec::new();
    if let Some(t) = &p.telefono {
        l.push(esc(t));
    }
    if let Some(t) = &p.centro_telefono {
        l.push(format!("Centro: {}", esc(t)));
    }
    if let Some(t) = &p.contacto {
        l.push(esc(t));
    }
    if l.is_empty() {
        "Sin teléfono anotado".into()
    } else {
        l.join("<br>")
    }
}

fn paciente_html(p: &PacienteAfectado) -> String {
    let mut s = format!("<strong>{}</strong>", esc(&p.nombre));
    if let Some(c) = &p.centro {
        s += &format!("<br>{}", esc(c));
        if let Some(h) = &p.habitacion {
            s += &format!(", hab. {}", esc(h));
        }
    }
    s
}

fn seccion(titulo: &str, cabeceras: &[&str], filas: Vec<Vec<String>>) -> String {
    if filas.is_empty() {
        return format!("<h2>{titulo} (0)</h2><p>Ninguno.</p>");
    }
    let cab: String = cabeceras.iter().map(|c| format!("<th>{c}</th>")).collect();
    let cuerpo: String = filas
        .iter()
        .map(|f| {
            format!(
                "<tr>{}</tr>",
                f.iter()
                    .map(|c| format!("<td>{c}</td>"))
                    .collect::<String>()
            )
        })
        .collect();
    format!(
        "<h2>{titulo} ({})</h2><table><thead><tr>{cab}</tr></thead><tbody>{cuerpo}</tbody></table>",
        filas.len()
    )
}

/// Lista de trabajo para imprimir: qué apartar, qué no entregar y a quién llamar, con hueco para anotar el aviso.
pub fn vista_afectados_alerta(ctx: &dyn Contexto, id: f64) -> ResultadoSpd<VistaImprimible> {
    exigir_sesion(ctx)?;
    let a = leer_afectados(ctx, id, "lista para imprimir")?;
    ctx.persistir();
    let (farmacia, con_nombre) = linea_farmacia(bd(ctx)?)?;
    let codigo = |id: &str| {
        esc(&id
            .replace('-', "")
            .chars()
            .take(8)
            .collect::<String>()
            .to_uppercase())
    };
    let periodo = |b: &BlisterAfectado| {
        format!(
            "{} – {}",
            formato_fecha(&b.fecha_inicio),
            formato_fecha(&b.fecha_fin)
        )
    };
    let caja = |c: &CajaAfectada| {
        format!(
            "{} (CN {}), lote {}{}",
            esc(&c.medicamento),
            esc(&c.cn),
            esc(&c.lote),
            if c.aparte {
                " · va aparte del blíster"
            } else {
                ""
            }
        )
    };
    const HECHO: &str = "<span class=\"caja\"></span>";
    let entregados = seccion(
        "Blísteres ya entregados: avisar",
        &[
            "Paciente",
            "Teléfono",
            "Blíster",
            "Lleva",
            "Avisado (día, hora y quién)",
        ],
        a.blisteres_entregados
            .iter()
            .map(|b| {
                vec![
                    paciente_html(&b.paciente),
                    telefono_html(&b.paciente),
                    format!(
                        "{}<br>{}{}",
                        codigo(&b.id_publico),
                        periodo(b),
                        if b.en_curso {
                            "<br><strong>Lo está tomando</strong>"
                        } else {
                            ""
                        }
                    ),
                    esc(&b.contenido),
                    String::new(),
                ]
            })
            .collect(),
    );
    let en_casa = seccion(
        "Cajas que tiene el paciente: avisar",
        &[
            "Paciente",
            "Teléfono",
            "Caja",
            "Avisado (día, hora y quién)",
        ],
        a.cajas_en_casa
            .iter()
            .map(|c| {
                vec![
                    paciente_html(&c.paciente),
                    telefono_html(&c.paciente),
                    caja(c),
                    String::new(),
                ]
            })
            .collect(),
    );
    let sin_entregar = seccion(
        "Blísteres sin entregar: no entregar",
        &["Paciente", "Blíster", "Lleva", "Apartado"],
        a.blisteres_sin_entregar
            .iter()
            .map(|b| {
                vec![
                    paciente_html(&b.paciente),
                    format!("{}<br>{}", codigo(&b.id_publico), periodo(b)),
                    esc(&b.contenido),
                    HECHO.into(),
                ]
            })
            .collect(),
    );
    let cajas = seccion(
        "Cajas en la farmacia: apartar",
        &["Paciente", "Caja", "Quedan", "Apartada"],
        a.cajas
            .iter()
            .map(|c| {
                vec![
                    paciente_html(&c.paciente),
                    caja(c),
                    esc(&numero(c.unidades_restantes)),
                    HECHO.into(),
                ]
            })
            .collect(),
    );
    let que = match (&a.cn, &a.lote) {
        (Some(cn), Some(l)) => format!(
            "{} (CN {}), lote {}",
            esc(a.medicamento.as_deref().unwrap_or("Medicamento")),
            esc(cn),
            esc(l)
        ),
        (Some(cn), None) => format!(
            "{} (CN {}), <strong>todos los lotes</strong>",
            esc(a.medicamento.as_deref().unwrap_or("Medicamento")),
            esc(cn)
        ),
        (None, l) => format!(
            "Lote {} de cualquier medicamento",
            esc(l.as_deref().unwrap_or("—"))
        ),
    };
    let fila = |t: &str, v: Option<String>| {
        v.map(|v| format!("<tr><th>{t}</th><td>{v}</td></tr>"))
            .unwrap_or_default()
    };
    let html = format!(
        "<!DOCTYPE html><html lang=\"es\"><head><meta charset=\"utf-8\"><title>Alerta de calidad {ref_}</title><style>{CSS_JUSTIFICANTE} tr{{page-break-inside:avoid}}</style></head><body><main>\
<h1>Alerta de calidad {ref_}: a quién afecta</h1><p>{farmacia}</p>\
<table><tbody><tr><th>Afecta a</th><td>{que}</td></tr>{}{}{}<tr><th>Lista hecha el</th><td>{}</td></tr></tbody></table>\
{entregados}{en_casa}{sin_entregar}{cajas}\
<p class=\"pie\">Sólo aparece lo registrado en el programa. Comprueba también las existencias de la farmacia. Contiene datos de salud: guárdala o destrúyela como tal.</p>\
</main></body></html>",
        fila("Fecha de la alerta", a.fecha.as_deref().map(formato_fecha)),
        fila("Qué pasa", a.descripcion.as_deref().map(esc)),
        fila("Nota oficial", a.url.as_deref().map(esc)),
        esc(&fecha_hora_local(&ahora_iso(ctx))),
        ref_ = esc(&a.referencia),
    );
    let faltan: Vec<String> = if con_nombre {
        vec![]
    } else {
        vec!["farmacia.nombre".into()]
    };
    Ok(VistaImprimible {
        html,
        imprimible: faltan.is_empty(),
        problemas: faltan
            .iter()
            .map(|f| format!("falta el dato «{f}»"))
            .collect(),
        faltan,
    })
}

fn numero(x: f64) -> String {
    spd_dominio::js::numero_js(x).replace('.', ",")
}
