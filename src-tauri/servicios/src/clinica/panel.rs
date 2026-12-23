//! Panel «Hoy» (port de `clinica/panel.ts`): lo que hay que hacer, ordenado por gravedad (bloqueo > atención > info).

use std::collections::{HashMap, HashSet};

use spd_dominio::agenda::{clave_orden, planificar, PlanAgenda};
use spd_dominio::alertas_calidad::{envases_afectados, AlertaCalidad};
use spd_dominio::entrada_envase::DIAS_AVISO_CADUCIDAD_POR_DEFECTO;
use spd_dominio::origen_paciente::comparar_es;
use spd_dominio::tipos::{Envase, EstadoEnvase};

use super::cobertura::{cobertura_por_paciente, estado_envase};
use super::comun::*;
use super::medicamentos::SQL_FICHAS_INCOMPLETAS;
use super::pacientes::exigir_paciente;
use crate::bd::Bd;
use crate::contexto::Contexto;
use chrono::{DateTime, Utc};

use crate::contrato::{CifrasHoy, EstadoCopias, FilaAgenda, GravedadTarea, PanelHoy, TareaHoy};
use crate::copias::{estado_de_copias, DIAS_COPIA_ATRASADA};
use crate::error::{ErrorSpd, ResultadoSpd};

const UMBRAL_COBERTURA_DIAS: i64 = 7;
const ORDEN_TIPO: [&str; 13] = [
    "sin_carpeta_copias",
    "sin_consentimiento",
    "alerta_calidad",
    "caja_caducada",
    "cobertura_baja",
    "caja_caduca",
    "preparacion_validada",
    "preparacion_preparada",
    "preparacion_borrador",
    "ficha_incompleta",
    "revision_vencida",
    "sin_copias",
    "copia_atrasada",
];

fn rango(g: GravedadTarea) -> u8 {
    match g {
        GravedadTarea::Bloqueo => 0,
        GravedadTarea::Atencion => 1,
        GravedadTarea::Info => 2,
    }
}

fn ajuste(bd: &Bd, clave: &str) -> ResultadoSpd<Option<String>> {
    Ok(una(
        bd,
        "SELECT valor FROM ajuste WHERE clave = ?",
        [clave],
        |r| r.get::<_, Option<String>>(0),
    )?
    .flatten())
}

/// Estado de las copias para el panel: la carpeta es la de los ajustes y las copias son las que HAY en ella
/// (`copias::estado_de_copias`, la misma fuente que `estadoCopias` del grupo sistema). El TS leía `ultima_copia` y
/// `total_copias` de `ajuste`, que nadie escribía: el aviso de copia atrasada no salía nunca.
///
/// `atrasada` es la regla del panel: sin carpeta, sin ninguna copia o con la última de hace más de
/// [`DIAS_COPIA_ATRASADA`] días (días naturales contra `hoy`).
pub fn estado_copias_panel(bd: &Bd, ahora: DateTime<Utc>, hoy: &str) -> ResultadoSpd<EstadoCopias> {
    let carpeta = ajuste(bd, "carpeta_copias")?;
    let mut e = estado_de_copias(
        carpeta
            .as_deref()
            .filter(|c| !spd_dominio::js::trim_js(c).is_empty()),
        ahora,
    );
    let dia = e
        .ultima
        .as_deref()
        .filter(|u| u.len() >= 10 && fecha_con_forma(&u[..10]))
        .map(|u| u[..10].to_string());
    e.atrasada = e.carpeta.is_none()
        || dia.is_none_or(|d| dias_entre(&d, hoy).is_some_and(|n| n > DIAS_COPIA_ATRASADA));
    Ok(e)
}

/// `/^\d{4}-\d{2}-\d{2}/` sobre los 10 primeros caracteres.
fn fecha_con_forma(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// `exigirConsentimientos` de `preparacion/util.ts`: si falta el ajuste, se exige.
// Copia del grupo preparación (función de una línea que lee un ajuste); al integrar, usar la suya.
fn exigir_consentimientos(bd: &Bd) -> ResultadoSpd<bool> {
    Ok(match ajuste(bd, "exigir_consentimientos")? {
        None => true,
        Some(v) => !matches!(
            spd_dominio::js::trim_js(&v).to_lowercase().as_str(),
            "0" | "false" | "no"
        ),
    })
}

fn plural(n: usize, uno: &str, varios: &str) -> String {
    format!("{n} {}", if n == 1 { uno } else { varios })
}

struct Caja {
    id: i64,
    paciente_id: i64,
    tratamiento_id: Option<i64>,
    cn: String,
    lote: String,
    caducidad: String,
    unidades_restantes: f64,
    estado: String,
    med: Option<String>,
}

fn desc_caja(c: &Caja) -> String {
    format!(
        "{} (lote {}, {})",
        c.med.as_deref().unwrap_or(&c.cn),
        c.lote,
        formato_fecha(&c.caducidad)
    )
}

fn tarea(
    tipo: &str,
    gravedad: GravedadTarea,
    paciente: Option<i64>,
    accion: &str,
    texto: String,
) -> TareaHoy {
    TareaHoy {
        tipo: tipo.to_string(),
        gravedad,
        texto,
        paciente_id: paciente,
        accion: Some(accion.to_string()),
    }
}

/// Agrupa en orden de primera aparición (como un `Map` de JS).
fn agrupar<'a>(orden: &mut Vec<i64>, mapa: &mut HashMap<i64, Vec<&'a Caja>>, c: &'a Caja) {
    if !mapa.contains_key(&c.paciente_id) {
        orden.push(c.paciente_id);
    }
    mapa.entry(c.paciente_id).or_default().push(c);
}

/// Último día cubierto por un blíster no anulado, por paciente, y si ese blíster ya se entregó.
fn ultimos_fines(bd: &Bd) -> ResultadoSpd<HashMap<i64, (String, bool)>> {
    let mut m: HashMap<i64, (String, bool)> = HashMap::new();
    // Por fecha: el último que se lee de cada paciente es el que manda.
    for (pid, fin, entregado) in todas(
        bd,
        "SELECT paciente_id, fecha_fin, estado = 'entregado' FROM preparacion WHERE estado <> 'anulado' ORDER BY fecha_fin, id",
        [],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, bool>(2)?)),
    )? {
        m.insert(pid, (fin, entregado));
    }
    Ok(m)
}

fn planificar_spd(hoy: &str, fin: Option<&str>) -> ResultadoSpd<PlanAgenda> {
    planificar(hoy, fin).map_err(|e| ErrorSpd::new(e, "AGENDA"))
}

/// Desde qué día se propone el próximo blíster de un paciente: el siguiente al último que tiene. Sólo es la propuesta
/// que sale marcada al preparar; el periodo lo elige quien prepara y se comprueba como siempre.
pub fn sugerir_inicio(ctx: &dyn Contexto, paciente_id: f64) -> ResultadoSpd<PlanAgenda> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let p = exigir_paciente(bd, paciente_id)?;
    let fin = una(
        bd,
        "SELECT MAX(fecha_fin) FROM preparacion WHERE estado <> 'anulado' AND paciente_id = ?",
        [p.id],
        |r| r.get::<_, Option<String>>(0),
    )?
    .flatten();
    planificar_spd(&hoy_iso(ctx), fin.as_deref())
}

/// Dónde vive un paciente: centro, su nombre, planta y habitación (en el orden de la consulta).
type Sitio = (Option<i64>, Option<String>, Option<String>, Option<String>);

pub fn panel_hoy(ctx: &dyn Contexto) -> ResultadoSpd<PanelHoy> {
    exigir_sesion(ctx)?;
    let bd = bd(ctx)?;
    let hoy = hoy_iso(ctx);
    let mut tareas: Vec<TareaHoy> = Vec::new();
    let pacientes = todas(
        bd,
        "SELECT id, nombre, apellido1, apellido2, estado, proxima_revision FROM paciente",
        [],
        |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
            ))
        },
    )?;
    let mut nombres: HashMap<i64, String> = HashMap::new();
    for p in &pacientes {
        let partes: Vec<&str> = [Some(p.1.as_str()), Some(p.2.as_str()), p.3.as_deref()]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .collect();
        nombres.insert(p.0, partes.join(" "));
    }
    let nombre = |id: i64| {
        nombres
            .get(&id)
            .cloned()
            .unwrap_or_else(|| "undefined".into())
    };
    let en_servicio: Vec<_> = pacientes.iter().filter(|p| p.4 == "activo").collect();

    // 1. Pacientes sin consentimiento del servicio vigente.
    let consentidos: HashSet<i64> = todas(
        bd,
        "SELECT DISTINCT d.paciente_id FROM documento_firmado d JOIN plantilla_documento pl ON pl.id = d.plantilla_id
        WHERE pl.codigo = 'consentimiento_spd' AND d.revocado_en IS NULL",
        [],
        |r| r.get(0),
    )?
    .into_iter()
    .collect();
    // Si el titular desactivó la exigencia, lo pendiente es información (no en rojo) y lo dice.
    let exigido = exigir_consentimientos(bd)?;
    for p in &en_servicio {
        if !consentidos.contains(&p.0) {
            tareas.push(if exigido {
                tarea("sin_consentimiento", GravedadTarea::Bloqueo, Some(p.0), "abrirPaciente",
                    format!("{} no tiene el consentimiento del servicio SPD firmado: no se puede validar ninguna preparación.", nombre(p.0)))
            } else {
                tarea("sin_consentimiento", GravedadTarea::Info, Some(p.0), "abrirPaciente",
                    format!("{} no tiene registrado el consentimiento del servicio SPD (la farmacia no lo exige para validar y lo gestiona fuera del programa).", nombre(p.0)))
            });
        }
    }

    // 2. Cajas en custodia: caducadas, que caducan pronto y afectadas por alertas de calidad.
    let cajas = todas(
        bd,
        "SELECT e.*, m.nombre AS med FROM envase e LEFT JOIN medicamento m ON m.cn = e.cn WHERE e.estado = 'en_uso' ORDER BY e.caducidad, e.id",
        [],
        |r| {
            Ok(Caja {
                id: r.get("id")?,
                paciente_id: r.get("paciente_id")?,
                tratamiento_id: r.get("tratamiento_id")?,
                cn: r.get("cn")?,
                lote: r.get("lote")?,
                caducidad: r.get("caducidad")?,
                unidades_restantes: r.get("unidades_restantes")?,
                estado: r.get("estado")?,
                med: r.get("med")?,
            })
        },
    )?;
    let (mut orden_cad, mut caducadas) = (Vec::new(), HashMap::new());
    let (mut orden_prox, mut proximas) = (Vec::new(), HashMap::new());
    let mut cajas_que_caducan = 0i64;
    for c in &cajas {
        let Some(dias) = dias_entre(&hoy, &c.caducidad) else {
            continue;
        };
        if dias < 0 {
            agrupar(&mut orden_cad, &mut caducadas, c);
            cajas_que_caducan += 1;
        } else if dias as f64 <= DIAS_AVISO_CADUCIDAD_POR_DEFECTO {
            agrupar(&mut orden_prox, &mut proximas, c);
            cajas_que_caducan += 1;
        }
    }
    let lista = |l: &[&Caja]| {
        l.iter()
            .map(|c| desc_caja(c))
            .collect::<Vec<_>>()
            .join("; ")
    };
    for pid in &orden_cad {
        let l = &caducadas[pid];
        tareas.push(tarea(
            "caja_caducada",
            GravedadTarea::Bloqueo,
            Some(*pid),
            "abrirPaciente",
            format!(
                "{}: {} en custodia — {}. Apártala{}.",
                nombre(*pid),
                plural(l.len(), "caja caducada", "cajas caducadas"),
                lista(l),
                if l.len() == 1 { "" } else { "s" }
            ),
        ));
    }
    for pid in &orden_prox {
        let l = &proximas[pid];
        tareas.push(tarea(
            "caja_caduca",
            GravedadTarea::Atencion,
            Some(*pid),
            "abrirPaciente",
            format!(
                "{}: {} en {} días o menos — {}.",
                nombre(*pid),
                plural(l.len(), "caja caduca", "cajas caducan"),
                num_js(DIAS_AVISO_CADUCIDAD_POR_DEFECTO),
                lista(l)
            ),
        ));
    }
    let alertas = todas(
        bd,
        "SELECT referencia, cn, lote, fecha, descripcion FROM alerta_calidad ORDER BY id",
        [],
        |r| {
            Ok(AlertaCalidad {
                referencia: r.get(0)?,
                cn: r.get::<_, Option<String>>(1)?.filter(|s| !s.is_empty()),
                lote: r.get::<_, Option<String>>(2)?.filter(|s| !s.is_empty()),
                fecha: r.get::<_, Option<String>>(3)?.filter(|s| !s.is_empty()),
                descripcion: None,
            })
        },
    )?;
    if !alertas.is_empty() && !cajas.is_empty() {
        let dominio: Vec<Envase> = cajas
            .iter()
            .map(|c| Envase {
                id: c.id,
                tratamiento_id: c.tratamiento_id.unwrap_or(0),
                cn: c.cn.clone(),
                lote: c.lote.clone(),
                caducidad: c.caducidad.clone(),
                numero_serie: None,
                unidades_restantes: c.unidades_restantes,
                estado: estado_envase(&c.estado).unwrap_or(EstadoEnvase::EnUso),
                paciente_id: None,
                aparte: None,
            })
            .collect();
        let por_id: HashMap<i64, &Caja> = cajas.iter().map(|c| (c.id, c)).collect();
        let mut orden: Vec<i64> = Vec::new();
        let mut por_paciente: HashMap<i64, Vec<(&Caja, Vec<String>)>> = HashMap::new();
        for af in envases_afectados(&dominio, &alertas).afectados {
            let Some(c) = por_id.get(&af.envase.id) else {
                continue;
            };
            if !por_paciente.contains_key(&c.paciente_id) {
                orden.push(c.paciente_id);
            }
            por_paciente
                .entry(c.paciente_id)
                .or_default()
                .push((c, af.alertas.iter().map(|x| x.referencia.clone()).collect()));
        }
        for pid in orden {
            let l = &por_paciente[&pid];
            let detalle = l
                .iter()
                .map(|(c, refs)| {
                    let mut unicas: Vec<&str> = Vec::new();
                    for r in refs {
                        if !unicas.contains(&r.as_str()) {
                            unicas.push(r);
                        }
                    }
                    format!("{} [{}]", desc_caja(c), unicas.join(", "))
                })
                .collect::<Vec<_>>()
                .join("; ");
            tareas.push(tarea("alerta_calidad", GravedadTarea::Bloqueo, Some(pid), "abrirPaciente",
                format!("{}: alerta de calidad que afecta a {} en custodia — {detalle}. Apártalas y revisa los blísteres.", nombre(pid), plural(l.len(), "caja", "cajas"))));
        }
    }

    // 3. Cobertura baja.
    let cobertura = cobertura_por_paciente(bd, &hoy)?;
    let mut pacientes_sin_cobertura = 0i64;
    for p in &en_servicio {
        if let Some(Some(dias)) = cobertura.get(&p.0) {
            if *dias < UMBRAL_COBERTURA_DIAS {
                pacientes_sin_cobertura += 1;
                tareas.push(tarea("cobertura_baja", GravedadTarea::Atencion, Some(p.0), "registrarEnvase",
                    format!("{}: las cajas en custodia sólo cubren {} (menos de {UMBRAL_COBERTURA_DIAS}).", nombre(p.0), plural(*dias as usize, "día", "días"))));
            }
        }
    }

    // 4. Preparaciones pendientes.
    let preps = todas(
        bd,
        "SELECT id, id_publico, paciente_id, estado, fecha_inicio, fecha_fin FROM preparacion WHERE estado IN ('borrador','preparado','validado') ORDER BY fecha_inicio, id",
        [],
        |r| Ok((r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?)),
    )?;
    for (id_publico, pid, estado, inicio, fin) in &preps {
        let (tipo, frase) = match estado.as_str() {
            "borrador" => ("preparacion_borrador", "está en borrador sin terminar"),
            "preparado" => (
                "preparacion_preparada",
                "está preparada y pendiente de validar",
            ),
            _ => ("preparacion_validada", "está validada y sin entregar"),
        };
        tareas.push(tarea(
            tipo,
            GravedadTarea::Atencion,
            Some(*pid),
            "verPreparacion",
            format!(
                "{}: la preparación {} ({} – {}) {frase}.",
                nombres
                    .get(pid)
                    .cloned()
                    .unwrap_or_else(|| "Paciente".into()),
                id_publico.chars().take(8).collect::<String>(),
                formato_fecha(inicio),
                formato_fecha(fin)
            ),
        ));
    }

    // 5. Fichas de medicamento sin confirmar que están en uso.
    let fichas = todas(bd, SQL_FICHAS_INCOMPLETAS, [], |r| {
        Ok((r.get::<_, String>("cn")?, r.get::<_, String>("nombre")?))
    })?;
    for (cn, n) in &fichas {
        tareas.push(TareaHoy {
            tipo: "ficha_incompleta".into(),
            gravedad: GravedadTarea::Atencion,
            texto: format!("Falta confirmar el aspecto (descripción física) de {n} (CN {cn}), que está en uso."),
            paciente_id: None,
            accion: Some("completarFicha".into()),
        });
    }

    // 6. Revisiones vencidas.
    for p in &en_servicio {
        if let Some(r) =
            p.5.as_deref()
                .filter(|r| !r.is_empty() && *r <= hoy.as_str())
        {
            tareas.push(tarea(
                "revision_vencida",
                GravedadTarea::Info,
                Some(p.0),
                "abrirPaciente",
                if r == hoy {
                    format!("{}: la revisión del tratamiento toca hoy.", nombre(p.0))
                } else {
                    format!(
                        "{}: la revisión del tratamiento venció el {}.",
                        nombre(p.0),
                        formato_fecha(r)
                    )
                },
            ));
        }
    }

    // 7. Copia de seguridad. Sin carpeta elegida NO se hace ninguna copia (ni la manual ni la automática diaria, y no
    // se copia a escondidas en el mismo disco): eso bloquea, no es un recordatorio. Con carpeta, avisa si aún no hay
    // ninguna copia en ella o si la última tiene más de 7 días.
    let copias = estado_copias_panel(bd, ctx.ahora(), &hoy)?;
    if copias.carpeta.is_none() {
        tareas.push(TareaHoy {
            tipo: "sin_carpeta_copias".into(),
            gravedad: GravedadTarea::Bloqueo,
            texto: "No se está haciendo ninguna copia de seguridad: elige una carpeta de copias (mejor un disco externo o un USB) en Ajustes → Copias de seguridad.".into(),
            paciente_id: None,
            accion: Some("elegirCarpetaCopias".into()),
        });
    } else if copias.ultima.is_none() {
        tareas.push(TareaHoy {
            tipo: "sin_copias".into(),
            gravedad: GravedadTarea::Atencion,
            texto: "Todavía no se ha hecho ninguna copia de seguridad.".into(),
            paciente_id: None,
            accion: Some("crearCopia".into()),
        });
    } else if copias.atrasada {
        tareas.push(TareaHoy {
            tipo: "copia_atrasada".into(),
            gravedad: GravedadTarea::Atencion,
            texto: format!(
                "La última copia de seguridad es del {}: hace más de {DIAS_COPIA_ATRASADA} días.",
                formato_fecha(copias.ultima.as_deref().unwrap_or(""))
            ),
            paciente_id: None,
            accion: Some("crearCopia".into()),
        });
    }

    // 8. Agenda: a quién le toca blíster. Sólo quien está en servicio y tiene algún tratamiento abierto que emblistar
    // (`cobertura` trae justo ésos): al resto no hay nada que prepararle.
    let fines = ultimos_fines(bd)?;
    let sitios: HashMap<i64, Sitio> = todas(
        bd,
        "SELECT p.id, p.centro_id, c.nombre, p.planta, p.habitacion FROM paciente p LEFT JOIN centro c ON c.id = p.centro_id",
        [],
        |r| Ok((r.get::<_, i64>(0)?, (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))),
    )?
    .into_iter()
    .collect();
    let mut agenda: Vec<FilaAgenda> = Vec::new();
    for p in &en_servicio {
        let Some(cob) = cobertura.get(&p.0) else {
            continue;
        };
        let (centro_id, centro, planta, habitacion) = sitios.get(&p.0).cloned().unwrap_or_default();
        agenda.push(FilaAgenda {
            paciente_id: p.0,
            paciente: nombre(p.0),
            centro_id,
            centro,
            planta,
            habitacion,
            plan: planificar_spd(&hoy, fines.get(&p.0).map(|f| f.0.as_str()))?,
            sin_entregar: fines.get(&p.0).is_some_and(|f| !f.1),
            cobertura_dias: *cob,
            falta_consentimiento: exigido && !consentidos.contains(&p.0),
        });
    }
    agenda.sort_by(|a, b| {
        clave_orden(&a.plan)
            .cmp(&clave_orden(&b.plan))
            .then_with(|| comparar_es(&a.paciente, &b.paciente))
    });

    let idx = |t: &str| {
        ORDEN_TIPO
            .iter()
            .position(|x| *x == t)
            .map_or(-1, |i| i as i64)
    };
    tareas.sort_by(|a, b| {
        rango(a.gravedad)
            .cmp(&rango(b.gravedad))
            .then(idx(&a.tipo).cmp(&idx(&b.tipo)))
            .then_with(|| comparar_es(&a.texto, &b.texto))
    });
    Ok(PanelHoy {
        fecha: hoy,
        tareas,
        cifras: CifrasHoy {
            pacientes_activos: en_servicio.len() as i64,
            preparaciones_pendientes: preps.len() as i64,
            cajas_que_caducan,
            pacientes_sin_cobertura,
            fichas_incompletas: fichas.len() as i64,
        },
        copias,
        agenda,
    })
}
