//! Envases (cajas custodiadas), entrada con controles y alertas de calidad (port de `clinica/envases.ts`).
//!
//! Toda la medicación que entra en un SPD la ha dispensado la farmacia: no existe campo de procedencia ni camino para
//! registrar cajas que traiga el paciente.

use std::collections::HashSet;

use chrono::Duration;
use rusqlite::{params, params_from_iter, Row};
use serde_json::{json, Map, Value};
use spd_dominio::alertas_calidad::{
    envases_afectados, trazabilidad_inversa, AlertaCalidad, ContextoTrazabilidad, EntregaRef,
    LineaPreparacionRef, PreparacionRef, TrazabilidadAlerta,
};
use spd_dominio::alta_alerta::comprobar_alta;
use spd_dominio::aptitud_spd::normalizar;
use spd_dominio::entrada_envase::{
    validar_entrada_envase, Aviso, ContextoEntrada, EntradaEnvase, EnvaseExistente,
    OrigenLectura as OrigenDominio, DIAS_AVISO_CADUCIDAD_POR_DEFECTO,
};
use spd_dominio::gs1::{normalizar_cn, parsear_gs1, OpcionesGS1};
use spd_dominio::js::trim_js;
use spd_dominio::tipos::{Envase, EstadoEnvase as EstadoDominio};

use super::cobertura::estado_envase;
use super::comun::*;
use super::medicamentos::{leer_medicamento, nombres_principios};
use crate::bd::Bd;
use crate::cima::url_aemps;
use crate::contexto::{Contexto, DatosAuditoria};
use crate::contrato::{
    AlertaCalidadEntrada, DescripcionEstado, EntradaEnvaseParams, EnvaseDto, EnvaseNormalizado,
    EstadoCierreEnvase, EstadoEnvase, OrigenLectura, ResultadoEntradaEnvase, SpdAptitud,
};
use crate::error::{ErrorSpd, ResultadoSpd};

fn estado_contrato(s: &str) -> EstadoEnvase {
    match s {
        "agotado" => EstadoEnvase::Agotado,
        "devuelto" => EstadoEnvase::Devuelto,
        "retirado" => EstadoEnvase::Retirado,
        "desechado" => EstadoEnvase::Desechado,
        _ => EstadoEnvase::EnUso,
    }
}

fn envase_dto(r: &Row<'_>, hoy: &str) -> rusqlite::Result<EnvaseDto> {
    let caducidad: String = r.get("caducidad")?;
    let dias = dias_entre(hoy, &caducidad);
    let origen: String = r.get("origen_lectura")?;
    let estado: String = r.get("estado")?;
    Ok(EnvaseDto {
        caducada: caducidad.as_str() < hoy,
        caduca_pronto: caducidad.as_str() >= hoy
            && dias.is_some_and(|d| d as f64 <= DIAS_AVISO_CADUCIDAD_POR_DEFECTO),
        id: r.get("id")?,
        paciente_id: r.get("paciente_id")?,
        tratamiento_id: r.get("tratamiento_id")?,
        cn: r.get("cn")?,
        medicamento_nombre: r
            .get::<_, Option<String>>("medicamento_nombre")?
            .unwrap_or_default(),
        lote: r.get("lote")?,
        caducidad,
        numero_serie: r.get("numero_serie")?,
        origen_lectura: if origen == "datamatrix" {
            OrigenLectura::Datamatrix
        } else {
            OrigenLectura::Manual
        },
        unidades_inicio: r.get("unidades_inicio")?,
        unidades_restantes: r.get("unidades_restantes")?,
        estado: estado_contrato(&estado),
        recibido_en: r.get("recibido_en")?,
    })
}

const SQL_ENVASE: &str = "SELECT e.*, m.nombre AS medicamento_nombre FROM envase e LEFT JOIN medicamento m ON m.cn = e.cn";

fn leer_envase(bd: &Bd, id: f64, hoy: &str) -> ResultadoSpd<Option<EnvaseDto>> {
    una(bd, &format!("{SQL_ENVASE} WHERE e.id = ?"), [id], |r| {
        envase_dto(r, hoy)
    })
}

pub fn listar_envases(
    ctx: &dyn Contexto,
    paciente_id: f64,
    incluir_cerrados: bool,
) -> ResultadoSpd<Vec<EnvaseDto>> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    if una(
        bd,
        "SELECT 1 FROM paciente WHERE id = ?",
        [paciente_id],
        |r| r.get::<_, i64>(0),
    )?
    .is_none()
    {
        return Err(no_encontrado("Paciente no encontrado."));
    }
    let hoy = hoy_iso(ctx);
    todas(
        bd,
        &format!(
            "{SQL_ENVASE} WHERE e.paciente_id = ? {} ORDER BY e.caducidad, e.id",
            if incluir_cerrados {
                ""
            } else {
                "AND e.estado = 'en_uso'"
            }
        ),
        [paciente_id],
        |r| envase_dto(r, &hoy),
    )
}

// ───────────────────── Asociación a la línea de tratamiento ─────────────────────

const UNIDADES: [&str; 8] = ["mg", "g", "mcg", "µg", "ug", "ui", "ml", "%"];

/// Quita la dosis y deja el principio activo en minúsculas sin tildes: «Metformina 850 mg» → «metformina».
/// `normalizar(s).replace(/\d[\d.,]*\s*(mg|g|mcg|µg|ug|ui|ml|%).*$/, '').trim()`.
fn clave_principio(s: &str) -> String {
    let n = normalizar(Some(s));
    let mut corte = None;
    for (i, c) in n.char_indices() {
        if !c.is_ascii_digit() {
            continue;
        }
        let resto = &n[i..];
        let tras_num =
            resto.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ',');
        let tras_esp = tras_num.trim_start_matches(spd_dominio::js::es_espacio_js);
        if UNIDADES.iter().any(|u| tras_esp.starts_with(u)) {
            corte = Some(i);
            break;
        }
    }
    let base = match corte {
        Some(i) => &n[..i],
        None => n.as_str(),
    };
    trim_js(base).to_string()
}

fn coincide_principio(tratamiento_pa: &str, nombres_med: &[String], nombre_med: &str) -> bool {
    let t = clave_principio(tratamiento_pa);
    if t.is_empty() {
        return false;
    }
    if nombres_med.len() == 1 {
        let n = clave_principio(&nombres_med[0]);
        return n == t || n.starts_with(&format!("{t} ")) || t.starts_with(&format!("{n} "));
    }
    if nombres_med.is_empty() {
        // Sin principio activo en el catálogo: sólo si el nombre empieza por él (genéricos).
        let n = normalizar(Some(nombre_med));
        return t.encode_utf16().count() >= 5 && (n == t || n.starts_with(&format!("{t} ")));
    }
    false // combinación: sólo por CN preferente; nunca por un componente
}

fn aviso(codigo: &str, texto: impl Into<String>) -> Aviso {
    Aviso {
        codigo: codigo.to_string(),
        texto: texto.into(),
    }
}

struct Asociacion {
    tratamiento_id: Option<i64>,
    info: Vec<Aviso>,
    bloqueos: Vec<Aviso>,
}

fn medicamento_basico(bd: &Bd, cn: &str) -> ResultadoSpd<Option<(String, Option<String>)>> {
    una(
        bd,
        "SELECT nombre, principios_activos FROM medicamento WHERE cn = ?",
        [cn],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
}

fn resolver_tratamiento(
    bd: &Bd,
    paciente_id: f64,
    cn: Option<&str>,
    pedido: Option<f64>,
) -> ResultadoSpd<Asociacion> {
    if let Some(tid) = pedido {
        let t = una(
            bd,
            "SELECT id, paciente_id, finalizado_en, principio_activo, cn_preferente FROM tratamiento WHERE id = ?",
            [tid],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<String>>(4)?,
                ))
            },
        )?;
        let Some((id, pid, fin, pa, cn_pref)) = t else {
            return Err(invalido("El tratamiento indicado no existe."));
        };
        if pid as f64 != paciente_id {
            return Err(invalido(
                "El tratamiento indicado pertenece a otro paciente.",
            ));
        }
        if fin.as_deref().is_some_and(|f| !f.is_empty()) {
            return Err(invalido("El tratamiento indicado está finalizado."));
        }
        if let Some(cn) = cn {
            if let Some((nombre, pas)) = medicamento_basico(bd, cn)? {
                if cn_pref.as_deref() != Some(cn)
                    && !coincide_principio(&pa, &nombres_principios(pas.as_deref()), &nombre)
                {
                    return Ok(Asociacion {
                        tratamiento_id: None,
                        info: vec![],
                        bloqueos: vec![aviso(
                            "TRATAMIENTO_NO_COINCIDE",
                            format!("{nombre} (CN {cn}) no corresponde al tratamiento de {pa}: no se asigna esta caja a esa línea."),
                        )],
                    });
                }
            }
        }
        return Ok(Asociacion {
            tratamiento_id: Some(id),
            info: vec![aviso(
                "TRATAMIENTO_ASOCIADO",
                format!("Asociada al tratamiento de {pa}."),
            )],
            bloqueos: vec![],
        });
    }
    let Some(cn) = cn else {
        return Ok(Asociacion {
            tratamiento_id: None,
            info: vec![],
            bloqueos: vec![],
        });
    };
    let med = medicamento_basico(bd, cn)?;
    let candidatos: Vec<(i64, String)> = todas(
        bd,
        "SELECT id, principio_activo, cn_preferente FROM tratamiento WHERE paciente_id = ? AND finalizado_en IS NULL AND emblistable = 1 ORDER BY id",
        [paciente_id],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)),
    )?
    .into_iter()
    .filter(|(_, pa, pref)| {
        pref.as_deref() == Some(cn)
            || med.as_ref().is_some_and(|(n, pas)| coincide_principio(pa, &nombres_principios(pas.as_deref()), n))
    })
    .map(|(id, pa, _)| (id, pa))
    .collect();
    Ok(match candidatos.len() {
        1 => Asociacion {
            tratamiento_id: Some(candidatos[0].0),
            info: vec![aviso("TRATAMIENTO_ASOCIADO", format!("Asociada al tratamiento de {}.", candidatos[0].1))],
            bloqueos: vec![],
        },
        0 => Asociacion {
            tratamiento_id: None,
            info: vec![aviso("TRATAMIENTO_NO_ASOCIADO", "No hay un tratamiento emblistable de este paciente que coincida con el principio activo: la caja se guarda sin asociar. Asígnala a su línea antes de preparar.")],
            bloqueos: vec![],
        },
        n => Asociacion {
            tratamiento_id: None,
            info: vec![aviso(
                "TRATAMIENTO_AMBIGUO",
                format!(
                    "Hay {n} tratamientos del paciente que podrían corresponder ({}): la caja se guarda sin asociar y no se adivina. Asígnala a mano.",
                    candidatos.iter().map(|c| c.1.as_str()).collect::<Vec<_>>().join(", ")
                ),
            )],
            bloqueos: vec![],
        },
    })
}

// ───────────────────────────── Entrada ─────────────────────────────

struct Evaluacion {
    resultado: ResultadoEntradaEnvase,
    asociacion_id: Option<i64>,
    gtin: Option<String>,
    crudo: Option<String>,
    hay_duplicado: bool,
}

/// «Registrado en segundos» (doble clic, dos lecturas seguidas): una caja idéntica reciente es un posible doble registro.
const VENTANA_DUPLICADO_MIN: i64 = 10;

fn normalizado_contrato(n: &spd_dominio::entrada_envase::EnvaseNormalizado) -> EnvaseNormalizado {
    EnvaseNormalizado {
        cn: n.cn.clone(),
        lote: n.lote.clone(),
        caducidad: n.caducidad.clone(),
        numero_serie: n.numero_serie.clone(),
        origen_lectura: match n.origen_lectura {
            OrigenDominio::Datamatrix => OrigenLectura::Datamatrix,
            OrigenDominio::Manual => OrigenLectura::Manual,
        },
        unidades: n.unidades,
    }
}

/// `fin_previsto_periodo`: el `finPrevistoPeriodo` que puede traer el objeto (no está en el contrato; el TS lo lee).
fn evaluar_entrada(
    ctx: &dyn Contexto,
    bd: &Bd,
    e: &EntradaEnvaseParams,
    fin_previsto_periodo: Option<&str>,
) -> ResultadoSpd<Evaluacion> {
    let pac = una(
        bd,
        "SELECT id, estado FROM paciente WHERE id = ?",
        [e.paciente_id],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
    )?;
    let Some((pid, estado_pac)) = pac else {
        return Err(no_encontrado("Paciente no encontrado."));
    };
    if estado_pac == "baja" || estado_pac == "fallecido" {
        return Err(invalido(format!(
            "El paciente está en estado «{estado_pac}»: no se pueden registrar cajas."
        )));
    }
    let hoy = hoy_iso(ctx);

    let lectura = e
        .lectura_datamatrix
        .clone()
        .filter(|l| !trim_js(l).is_empty());
    let parsed = lectura.as_deref().map(|l| {
        parsear_gs1(
            l,
            &OpcionesGS1 {
                separadores: None,
                hoy: fecha_iso(&hoy),
            },
        )
    });
    let gs1_bueno = parsed.as_ref().filter(|p| p.gtin.is_some() && !p.ambiguo);
    let cn_codigo = gs1_bueno.and_then(|p| p.cn.clone());
    let cn_teclado = if trim_js(&e.cn).is_empty() {
        None
    } else {
        normalizar_cn(&e.cn)
    };
    let cn_candidato = cn_codigo.clone().or_else(|| cn_teclado.clone());

    let asociacion =
        resolver_tratamiento(bd, e.paciente_id, cn_candidato.as_deref(), e.tratamiento_id)?;
    let cn_ultimo = match asociacion.tratamiento_id {
        Some(t) => una(
            bd,
            "SELECT cn FROM envase WHERE tratamiento_id = ? ORDER BY id DESC LIMIT 1",
            [t],
            |r| r.get::<_, Option<String>>(0),
        )?
        .flatten()
        .filter(|c| !c.is_empty()),
        None => None,
    };
    let mut cns: Vec<String> = Vec::new();
    for c in [&cn_codigo, &cn_teclado].into_iter().flatten() {
        if !c.is_empty() && !cns.contains(c) {
            cns.push(c.clone());
        }
    }
    let existentes: Vec<EnvaseExistente> = if cns.is_empty() {
        vec![]
    } else {
        todas(
            bd,
            &format!(
                "SELECT cn, numero_serie, lote, estado FROM envase WHERE cn IN ({})",
                marcadores(cns.len())
            ),
            params_from_iter(cns.iter()),
            |r| {
                Ok(EnvaseExistente {
                    cn: r.get(0)?,
                    numero_serie: r.get::<_, Option<String>>(1)?.filter(|s| !s.is_empty()),
                    lote: r.get(2)?,
                    estado: r.get(3)?,
                })
            },
        )?
    };
    let conocidos: HashSet<String> = if cns.is_empty() {
        HashSet::new()
    } else {
        todas(
            bd,
            &format!(
                "SELECT cn FROM medicamento WHERE cn IN ({})",
                marcadores(cns.len())
            ),
            params_from_iter(cns.iter()),
            |r| r.get(0),
        )?
        .into_iter()
        .collect()
    };
    let alertas = todas(
        bd,
        "SELECT referencia, cn, lote FROM alerta_calidad",
        [],
        |r| {
            Ok(AlertaCalidad {
                referencia: r.get(0)?,
                cn: r.get::<_, Option<String>>(1)?.filter(|s| !s.is_empty()),
                lote: r.get::<_, Option<String>>(2)?.filter(|s| !s.is_empty()),
                fecha: None,
                descripcion: None,
            })
        },
    )?;
    let contexto = ContextoEntrada {
        envases_existentes: existentes,
        cn_conocidos: conocidos,
        cn_ultimo_de_la_linea: cn_ultimo,
        alertas_calidad: alertas,
        dias_aviso_caducidad: None,
        fin_previsto_periodo: fin_previsto_periodo
            .filter(|f| es_fecha_iso(f))
            .map(str::to_string),
    };

    // Unidades: si faltan, las del medicamento (nunca se inventan: sin dato, bloquea).
    let mut info: Vec<Aviso> = asociacion.info.clone();
    let mut unidades = e.unidades;
    let med_candidato = match &cn_candidato {
        Some(c) => leer_medicamento(bd, c)?,
        None => None,
    };
    if unidades.is_none() {
        if let Some(u) = med_candidato
            .as_ref()
            .and_then(|m| m.unidades_envase)
            .filter(|u| *u != 0.0 && !u.is_nan())
        {
            unidades = Some(u);
            info.push(aviso(
                "UNIDADES_POR_DEFECTO",
                format!("Se han puesto las unidades del envase según el catálogo ({}). Compruébalas con la caja.", num_js(u)),
            ));
        }
    }

    let r = validar_entrada_envase(
        &EntradaEnvase {
            cn: e.cn.clone(),
            lote: e.lote.clone(),
            caducidad: e.caducidad.clone(),
            numero_serie: e.numero_serie.clone(),
            lectura_datamatrix: lectura.clone(),
            // Sin dato, NaN: el dominio lo bloquea («deben ser mayores que cero»), como el `undefined` del TS.
            unidades: unidades.unwrap_or(f64::NAN),
            hoy: hoy.clone(),
        },
        &contexto,
    )
    .map_err(interno)?;

    let mut bloqueos: Vec<Aviso> = r.bloqueos.clone();
    bloqueos.extend(asociacion.bloqueos.clone());
    // Una caja se registra con unidades ENTERAS: las fracciones sólo salen al consumir comprimidos partidos.
    if let Some(u) = unidades {
        if u.is_finite()
            && u > 0.0
            && u.fract() != 0.0
            && !bloqueos.iter().any(|b| b.codigo == "UNIDADES_NO_MULTIPLO")
        {
            bloqueos.push(aviso(
                "UNIDADES_NO_ENTERAS",
                "Una caja se registra con un número ENTERO de unidades (28, 30, 56…).",
            ));
        }
    }
    let mut atencion: Vec<Aviso> = r.atencion.clone();
    let cn_final = r
        .envase_normalizado
        .as_ref()
        .map(|n| n.cn.clone())
        .or(cn_candidato.clone());
    let med = match &cn_final {
        Some(c) => leer_medicamento(bd, c)?,
        None => None,
    };
    if let (Some(c), None) = (&cn_final, &med) {
        // El envase referencia al catálogo: sin ficha local no se puede guardar.
        atencion.retain(|a| a.codigo != "CN_DESCONOCIDO");
        bloqueos.push(aviso(
            "CN_NO_EN_CATALOGO",
            format!("El CN {c} no está en el catálogo local: consúltalo en CIMA o dalo de alta antes de registrar la caja."),
        ));
    }
    if let (Some(m), Some(u)) = (&med, e.unidades) {
        if let Some(ue) = m.unidades_envase.filter(|x| *x != 0.0 && !x.is_nan()) {
            if u > ue {
                atencion.push(aviso(
                    "UNIDADES_SUPERAN_FORMATO",
                    format!("Has puesto {} unidades, pero el envase de {} es de {}: compruébalo con la caja.", num_js(u), m.nombre, num_js(ue)),
                ));
            }
        }
    }
    // Posible doble registro: una caja idéntica del mismo paciente en uso o registrada hace minutos.
    let mut duplicados: Vec<i64> = Vec::new();
    if let Some(n0) = &r.envase_normalizado {
        let desde = iso_segundos(ctx.ahora() - Duration::minutes(VENTANA_DUPLICADO_MIN));
        duplicados = todas(
            bd,
            "SELECT id, numero_serie, estado, recibido_en FROM envase
        WHERE paciente_id = ? AND cn = ? AND lote = ? AND caducidad = ? AND unidades_inicio = ? AND (estado = 'en_uso' OR recibido_en >= ?) ORDER BY id",
            params![pid, n0.cn, n0.lote, n0.caducidad, n0.unidades, desde],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?)),
        )?
        .into_iter()
        // Dos números de serie distintos son dos cajas distintas: no hay duda.
        .filter(|(_, ns)| {
            !matches!((&n0.numero_serie, ns), (Some(a), Some(b)) if !a.is_empty() && !b.is_empty() && a != b)
        })
        .map(|(id, _)| id)
        .collect();
        if !duplicados.is_empty() {
            atencion.push(aviso(
                "POSIBLE_DUPLICADO",
                format!(
                    "Ya hay {} de este paciente con el mismo CN, lote, caducidad y unidades (nº {}). Si es OTRA caja física confirma que no es un doble registro; si no, no la registres otra vez.",
                    if duplicados.len() == 1 { "una caja".to_string() } else { format!("{} cajas", duplicados.len()) },
                    duplicados.iter().map(i64::to_string).collect::<Vec<_>>().join(", ")
                ),
            ));
        }
    }
    if let Some(m) = &med {
        if m.descripcion_estado != DescripcionEstado::Confirmada {
            atencion.push(aviso(
                "DESCRIPCION_SIN_CONFIRMAR",
                format!("Falta confirmar la descripción física de {}: un farmacéutico debe hacerlo antes de preparar con esta caja.", m.nombre),
            ));
        }
        match m.spd_aptitud {
            Some(SpdAptitud::NoApto) => atencion.push(aviso(
                "MEDICAMENTO_NO_APTO_SPD",
                format!(
                    "{} figura como NO APTO para SPD: {}.",
                    m.nombre,
                    m.spd_motivo.as_deref().unwrap_or("sin motivo")
                ),
            )),
            Some(SpdAptitud::Precaucion) => info.push(aviso(
                "MEDICAMENTO_PRECAUCION_SPD",
                trim_js(&format!(
                    "{}: precaución para SPD. {}",
                    m.nombre,
                    m.spd_motivo.as_deref().unwrap_or("")
                ))
                .to_string(),
            )),
            _ => {}
        }
    }
    let ok = bloqueos.is_empty();
    let mut info_total = r.info.clone();
    info_total.extend(info);
    let resultado = ResultadoEntradaEnvase {
        ok,
        bloqueos,
        atencion,
        info: info_total,
        normalizado: if ok {
            r.envase_normalizado.as_ref().map(normalizado_contrato)
        } else {
            None
        },
        medicamento_nombre: med.as_ref().map(|m| m.nombre.clone()),
        envase_id: None,
    };
    Ok(Evaluacion {
        resultado,
        asociacion_id: asociacion.tratamiento_id,
        gtin: gs1_bueno.and_then(|p| p.gtin.clone()),
        crudo: lectura,
        hay_duplicado: !duplicados.is_empty(),
    })
}

pub fn comprobar_entrada_envase(
    ctx: &dyn Contexto,
    e: &EntradaEnvaseParams,
    fin_previsto_periodo: Option<&str>,
) -> ResultadoSpd<ResultadoEntradaEnvase> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    Ok(evaluar_entrada(ctx, bd, e, fin_previsto_periodo)?.resultado)
}

pub fn registrar_envase(
    ctx: &dyn Contexto,
    e: &EntradaEnvaseParams,
    fin_previsto_periodo: Option<&str>,
) -> ResultadoSpd<ResultadoEntradaEnvase> {
    let u = exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let res = bd.transaccion(|bd| -> ResultadoSpd<ResultadoEntradaEnvase> {
        let ev = evaluar_entrada(ctx, bd, e, fin_previsto_periodo)?;
        let Some(n) = ev.resultado.normalizado.clone().filter(|_| ev.resultado.ok) else {
            return Ok(ev.resultado);
        };
        if ev.hay_duplicado && e.confirmar_duplicado != Some(true) {
            // Sin confirmación explícita NO se guarda: parece el mismo registro hecho dos veces.
            let mut r = ev.resultado.clone();
            let pos = r.atencion.iter().position(|a| a.codigo == "POSIBLE_DUPLICADO");
            if let Some(p) = pos {
                let a = r.atencion.remove(p);
                r.bloqueos.push(aviso(
                    "POSIBLE_DUPLICADO",
                    format!("{} No se ha guardado: repite la operación confirmando que es otra caja.", a.texto),
                ));
            }
            r.ok = false;
            return Ok(r);
        }
        let insertado = bd.run(
            "INSERT INTO envase(paciente_id,tratamiento_id,cn,gtin,lote,caducidad,numero_serie,datamatrix_crudo,origen_lectura,unidades_inicio,unidades_restantes,recibido_en,recibido_por,estado)
           VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,'en_uso')",
            params![
                e.paciente_id as i64,
                ev.asociacion_id,
                n.cn,
                ev.gtin,
                n.lote,
                n.caducidad,
                n.numero_serie,
                if n.origen_lectura == OrigenLectura::Datamatrix { ev.crudo.clone() } else { None },
                if n.origen_lectura == OrigenLectura::Datamatrix { "datamatrix" } else { "manual" },
                n.unidades,
                n.unidades,
                ahora_iso(ctx),
                u.id
            ],
        );
        let id = match insertado {
            Ok(x) => x.ultimo_id,
            Err(err) if err.mensaje.to_uppercase().contains("UNIQUE") => {
                return Err(ErrorSpd::new("Ese nº de serie ya está registrado para este CN: caja duplicada.", COD_DUPLICADO));
            }
            Err(err) => return Err(err),
        };
        let dto = leer_envase(bd, id as f64, &hoy_iso(ctx))?.ok_or_else(|| interno("envase"))?;
        let mut aud = DatosAuditoria::new("crear", "envase").con_id(id).con_despues(serde_json::to_value(&dto).unwrap_or(Value::Null));
        if ev.hay_duplicado {
            aud = aud.con_motivo("Registrada tras confirmar que es otra caja física con los mismos datos que una existente");
        }
        ctx.auditar(aud)?;
        let mut r = ev.resultado;
        r.envase_id = Some(id);
        Ok(r)
    })?;
    if res.envase_id.is_some() {
        ctx.persistir();
    }
    Ok(res)
}

pub fn cerrar_envase(
    ctx: &dyn Contexto,
    id: f64,
    estado: EstadoCierreEnvase,
    motivo: Option<&str>,
) -> ResultadoSpd<EnvaseDto> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let dto = bd.transaccion(|bd| -> ResultadoSpd<EnvaseDto> {
        let antes = leer_envase(bd, id, &hoy_iso(ctx))?
            .ok_or_else(|| no_encontrado("Envase no encontrado."))?;
        let e = match estado {
            EstadoCierreEnvase::Devuelto => "devuelto",
            EstadoCierreEnvase::Retirado => "retirado",
            EstadoCierreEnvase::Desechado => "desechado",
        };
        let m = texto_obligatorio(motivo, "el motivo", 500)?;
        if antes.estado != EstadoEnvase::EnUso {
            let actual = serde_json::to_value(antes.estado)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default();
            return Err(invalido(format!("El envase ya está cerrado ({actual}).")));
        }
        bd.run(
            "UPDATE envase SET estado = ?, cerrado_en = ?, motivo_cierre = ? WHERE id = ?",
            params![e, ahora_iso(ctx), m, antes.id],
        )?;
        let despues = leer_envase(bd, id, &hoy_iso(ctx))?.ok_or_else(|| interno("envase"))?;
        ctx.auditar(
            DatosAuditoria::new("cerrar", "envase")
                .con_id(antes.id)
                .con_antes(serde_json::to_value(&antes).unwrap_or(Value::Null))
                .con_despues(serde_json::to_value(&despues).unwrap_or(Value::Null))
                .con_motivo(m),
        )?;
        Ok(despues)
    })?;
    ctx.persistir();
    Ok(dto)
}

/// `ajustarUnidadesEnvase`: la caja tenía DE VERDAD menos unidades de las que cuenta el programa (se ha acabado a
/// mitad de un blíster). Sólo baja (la regla es del dominio: `otra_caja::validar_ajuste_unidades`), con motivo y
/// auditoría antes/después. Con 0 unidades la caja queda «agotada», como la deja el consumo al validar.
///
/// No se toca una caja que está en un blíster ya PREPARADO y sin validar: su reparto está congelado y cambiarle las
/// unidades por debajo lo dejaría sin cuadrar. Antes hay que validarlo o anularlo.
pub fn ajustar_unidades_envase(
    ctx: &dyn Contexto,
    id: f64,
    unidades: f64,
    motivo: Option<&str>,
) -> ResultadoSpd<EnvaseDto> {
    let u = exigir_sesion(ctx)?;
    if u.rol == crate::contrato::RolUsuario::Administrativo {
        return Err(ErrorSpd::new(
            "Un usuario administrativo no puede corregir las unidades de una caja.",
            "PERMISO",
        ));
    }
    let bd = bd(ctx)?;
    let m = texto_obligatorio(motivo, "el motivo", 500)?;
    let dto = bd.transaccion(|bd| -> ResultadoSpd<EnvaseDto> {
        let antes = leer_envase(bd, id, &hoy_iso(ctx))?
            .ok_or_else(|| no_encontrado("Envase no encontrado."))?;
        let ajuste = spd_dominio::otra_caja::validar_ajuste_unidades(
            antes.unidades_restantes,
            antes.unidades_inicio,
            antes.estado == EstadoEnvase::EnUso,
            unidades,
        )
        .map_err(invalido)?;
        let preparadas: Vec<String> = todas(
            bd,
            "SELECT DISTINCT p.id_publico FROM preparacion_linea l JOIN preparacion p ON p.id = l.preparacion_id
              WHERE l.envase_id = ? AND p.estado = 'preparado' ORDER BY p.id",
            [antes.id],
            |r| r.get::<_, String>(0),
        )?;
        if !preparadas.is_empty() {
            return Err(ErrorSpd::new(
                format!(
                    "La caja {} (lote {}) está en un blíster ya preparado y sin validar ({}): su reparto no se cambia. Valídalo o anúlalo antes de corregir sus unidades.",
                    antes.id,
                    antes.lote,
                    preparadas.iter().map(|p| p.chars().take(8).collect::<String>()).collect::<Vec<_>>().join(", ")
                ),
                "ESTADO",
            ));
        }
        let (estado, cerrado, motivo_cierre) = if ajuste.agotada {
            ("agotado", Some(ahora_iso(ctx)), Some(format!("Sin unidades (recuento real): {m}")))
        } else {
            ("en_uso", None, None)
        };
        let r = bd.run(
            "UPDATE envase SET unidades_restantes = ?, estado = ?, cerrado_en = ?, motivo_cierre = ?
              WHERE id = ? AND unidades_restantes = ? AND estado = 'en_uso'",
            params![ajuste.unidades_restantes, estado, cerrado, motivo_cierre, antes.id, antes.unidades_restantes],
        )?;
        if r.cambios != 1 {
            return Err(ErrorSpd::new(
                format!("La caja {} ha cambiado mientras se corregía: vuelve a intentarlo.", antes.id),
                "ESTADO",
            ));
        }
        let despues = leer_envase(bd, id, &hoy_iso(ctx))?.ok_or_else(|| interno("envase"))?;
        let estado_txt = |e: EstadoEnvase| serde_json::to_value(e).unwrap_or(Value::Null);
        ctx.auditar(
            DatosAuditoria::new("modificar", "envase")
                .con_id(antes.id)
                .con_antes(json!({ "unidadesRestantes": antes.unidades_restantes, "estado": estado_txt(antes.estado) }))
                .con_despues(json!({ "unidadesRestantes": despues.unidades_restantes, "estado": estado_txt(despues.estado) }))
                .con_motivo(format!("Ajuste de unidades al recuento real: {m}")),
        )?;
        Ok(despues)
    })?;
    ctx.persistir();
    Ok(dto)
}

// ───────────────────────────── Alertas de calidad ─────────────────────────────

/// Trazabilidad inversa con datos reales de una alerta (sin guardar nada).
pub fn trazabilidad_de(bd: &Bd, alerta: &AlertaCalidad) -> ResultadoSpd<TrazabilidadAlerta> {
    // El cruce (CN sin ceros iniciales, lote sin separadores) lo hace el dominio; aquí se trae todo lo que podría casar.
    let envases: Vec<Envase> = todas(
        bd,
        "SELECT e.*, COALESCE(t.emblistable, 1) AS trat_emblistable FROM envase e LEFT JOIN tratamiento t ON t.id = e.tratamiento_id",
        [],
        |f| {
            let estado: String = f.get("estado")?;
            let emb: Option<f64> = f.get("trat_emblistable")?;
            Ok(Envase {
                id: f.get("id")?,
                tratamiento_id: f.get::<_, Option<i64>>("tratamiento_id")?.unwrap_or(0),
                cn: f.get("cn")?,
                lote: f.get("lote")?,
                caducidad: f.get("caducidad")?,
                numero_serie: f.get::<_, Option<String>>("numero_serie")?.filter(|s| !s.is_empty()),
                unidades_restantes: f.get("unidades_restantes")?,
                estado: estado_envase(&estado).unwrap_or(EstadoDominio::EnUso),
                paciente_id: Some(f.get("paciente_id")?),
                aparte: (emb == Some(0.0)).then_some(true),
            })
        },
    )?;
    let ids_envase: Vec<i64> = envases_afectados(&envases, std::slice::from_ref(alerta))
        .afectados
        .iter()
        .map(|a| a.envase.id)
        .collect();
    let lineas = por_trozos(&ids_envase, |t| {
        todas(
            bd,
            &format!(
                "SELECT preparacion_id, envase_id FROM preparacion_linea WHERE envase_id IN ({})",
                marcadores(t.len())
            ),
            params_from_iter(t.iter()),
            |r| {
                Ok(LineaPreparacionRef {
                    preparacion_id: r.get(0)?,
                    envase_id: r.get(1)?,
                    extra: Map::new(),
                })
            },
        )
    })?;
    let mut ids_prep: Vec<i64> = Vec::new();
    for l in &lineas {
        if !ids_prep.contains(&l.preparacion_id) {
            ids_prep.push(l.preparacion_id);
        }
    }
    let mut preparaciones = Vec::new();
    let mut entregas = Vec::new();
    for t in ids_prep.chunks(400) {
        let ph = marcadores(t.len());
        preparaciones.extend(todas(
            bd,
            &format!("SELECT id, paciente_id, estado, fecha_inicio, fecha_fin FROM preparacion WHERE id IN ({ph})"),
            params_from_iter(t.iter()),
            |p| Ok(PreparacionRef { id: p.get(0)?, paciente_id: p.get(1)?, estado: p.get(2)?, fecha_inicio: p.get(3)?, fecha_fin: p.get(4)? }),
        )?);
        entregas.extend(todas(
            bd,
            &format!(
                "SELECT preparacion_id, entregado_en FROM entrega WHERE preparacion_id IN ({ph})"
            ),
            params_from_iter(t.iter()),
            |p| {
                Ok(EntregaRef {
                    preparacion_id: p.get(0)?,
                    entregado_en: p.get(1)?,
                })
            },
        )?);
    }
    trazabilidad_inversa(
        std::slice::from_ref(alerta),
        &ContextoTrazabilidad {
            envases,
            lineas_preparacion: lineas,
            preparaciones,
            entregas,
        },
    )
    .into_iter()
    .next()
    .ok_or_else(|| interno("trazabilidad"))
}

/// Enlace a la nota oficial: sólo a la web de la AEMPS (es lo único que el programa abre). Vacío = sin enlace.
pub fn enlace_aemps(v: Option<&str>) -> ResultadoSpd<Option<String>> {
    let Some(t) = url_http(v, "dirección de la alerta")? else {
        return Ok(None);
    };
    url_aemps(Some(&json!(t))).map(Some).ok_or_else(|| {
        invalido("El enlace tiene que ser de la web de la AEMPS (https://www.aemps.gob.es/…). Si no lo tienes, déjalo vacío.")
    })
}

pub fn importar_alerta_calidad(
    ctx: &dyn Contexto,
    a: &AlertaCalidadEntrada,
) -> ResultadoSpd<TrazabilidadAlerta> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let res = bd.transaccion(|bd| -> ResultadoSpd<TrazabilidadAlerta> {
        let alta = comprobar_alta(
            texto(Some(&a.referencia), "la referencia de la alerta", 100)?.as_deref().unwrap_or_default(),
            texto(a.cn.as_deref(), "CN", 40)?.as_deref(),
            texto(a.lote.as_deref(), "lote", 60)?.as_deref(),
            texto(a.fecha.as_deref(), "fecha", 10)?.as_deref(),
            &hoy_iso(ctx),
        )
        .map_err(invalido)?;
        let (referencia, cn, lote, fecha) = (alta.referencia, alta.cn, alta.lote, alta.fecha);
        let descripcion = texto(a.descripcion.as_deref(), "descripción", 2000)?;
        let url = enlace_aemps(a.url.as_deref())?;
        let existente = una(
            bd,
            "SELECT id FROM alerta_calidad WHERE referencia = ? AND cn IS ? AND lote IS ?",
            params![referencia, cn, lote],
            |r| r.get::<_, i64>(0),
        )?;
        if existente.is_none() {
            let id = bd
                .run(
                    "INSERT INTO alerta_calidad(referencia,cn,lote,fecha,descripcion,url,importado_en) VALUES (?,?,?,?,?,?,?)",
                    params![referencia, cn, lote, fecha, descripcion, url, ahora_iso(ctx)],
                )?
                .ultimo_id;
            ctx.auditar(
                DatosAuditoria::new("importar", "alerta_calidad")
                    .con_id(id)
                    .con_despues(json!({ "referencia": referencia, "cn": cn, "lote": lote, "fecha": fecha, "descripcion": descripcion, "url": url })),
            )?;
        }
        // Sólo informa: nada se marca como «retirado» automáticamente.
        trazabilidad_de(
            bd,
            &AlertaCalidad { referencia: referencia.clone(), cn: cn.clone(), lote: lote.clone(), fecha: fecha.clone(), descripcion: descripcion.clone() },
        )
    })?;
    ctx.persistir();
    Ok(res)
}
