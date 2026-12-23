//! Blísteres hechos que ya no coinciden con el tratamiento de hoy (docs/04 §4.6). Se calcula cada vez comparando lo que
//! se guardó en el blíster con las pautas de hoy: no hay ninguna marca que alguien pueda quitar con un «Entendido».
//! Qué es un desajuste lo decide `spd_dominio::blisteres_afectados`; aquí sólo se lee la base.

use std::collections::HashMap;

use rusqlite::params;
use spd_dominio::blisteres_afectados::{
    aviso_de_blister, desajustes, que_hacer, se_puede_corregir, BlisterHecho, PautaHoy, TomaHecha,
    TratamientoHoy,
};

use super::comun::*;
use super::pautas::{cargar_pautas, pauta_a_dominio};
use crate::bd::Bd;
use crate::contexto::Contexto;
use crate::contrato::{BlisterAfectadoDto, DesajusteDto};
use crate::error::ResultadoSpd;

/// Blísteres que cuentan: hechos, sin anular y con días por delante. `?1` = hoy, `?2` = paciente (NULL: todos los
/// pacientes activos).
const VIGENTES: &str = "p.estado IN ('preparado','validado','entregado') AND p.fecha_fin >= ?1
    AND CASE WHEN ?2 IS NULL THEN p.paciente_id IN (SELECT id FROM paciente WHERE estado = 'activo') ELSE p.paciente_id = ?2 END";

struct Hecho {
    id: i64,
    paciente_id: i64,
    paciente: String,
    blister: BlisterHecho,
}

/// Blísteres preparados, validados o entregados, con días por delante, que ya no coinciden con el tratamiento de hoy.
/// `paciente_id = None`: los de TODOS los pacientes activos (para el panel «Hoy»). Sólo salen los que tienen algo mal,
/// ordenados por el día en que se acaban. Desaparecen al corregirlos, al volver a la pauta que llevaban o al acabarse.
pub fn blisteres_afectados(
    bd: &Bd,
    hoy: &str,
    paciente_id: Option<i64>,
) -> ResultadoSpd<Vec<BlisterAfectadoDto>> {
    let mut hechos: Vec<Hecho> = todas(
        bd,
        &format!(
            "SELECT p.id, p.id_publico, p.paciente_id, p.fecha_inicio, p.fecha_fin, p.estado,
                    COALESCE(p.validado_en, p.preparado_en, '') AS papeles_de,
                    trim(c.nombre || ' ' || c.apellido1 || ' ' || COALESCE(c.apellido2, '')) AS paciente
               FROM preparacion p JOIN paciente c ON c.id = p.paciente_id
              WHERE {VIGENTES} ORDER BY p.fecha_fin, p.id"
        ),
        params![hoy, paciente_id],
        |r| {
            let estado: String = r.get("estado")?;
            let papeles: String = r.get("papeles_de")?;
            Ok(Hecho {
                id: r.get("id")?,
                paciente_id: r.get("paciente_id")?,
                paciente: r.get("paciente")?,
                blister: BlisterHecho {
                    id_publico: r.get("id_publico")?,
                    fecha_inicio: r.get("fecha_inicio")?,
                    fecha_fin: r.get("fecha_fin")?,
                    papeles_de: (estado != "preparado").then_some(papeles),
                    estado,
                    tomas: Vec::new(),
                    aparte: Vec::new(),
                    omitidos: Vec::new(),
                },
            })
        },
    )?;
    if hechos.is_empty() {
        return Ok(Vec::new());
    }
    let posicion: HashMap<i64, usize> = hechos.iter().enumerate().map(|(i, h)| (h.id, i)).collect();
    for (prep, toma) in todas(
        bd,
        &format!(
            "SELECT l.preparacion_id, l.tratamiento_id, l.fecha, l.momento_id, l.unidades, v.instrucciones
               FROM preparacion_linea l JOIN preparacion p ON p.id = l.preparacion_id
               LEFT JOIN pauta_version v ON v.id = l.pauta_version_id
              WHERE {VIGENTES}"
        ),
        params![hoy, paciente_id],
        |r| {
            Ok((
                r.get::<_, i64>(0)?,
                TomaHecha {
                    tratamiento_id: r.get(1)?,
                    fecha: r.get(2)?,
                    momento_id: r.get(3)?,
                    unidades: r.get(4)?,
                    instrucciones: r.get(5)?,
                },
            ))
        },
    )? {
        hechos[posicion[&prep]].blister.tomas.push(toma);
    }
    let sueltos = |tabla: &str| -> ResultadoSpd<Vec<(i64, i64)>> {
        todas(
            bd,
            &format!(
                "SELECT x.preparacion_id, x.tratamiento_id FROM {tabla} x JOIN preparacion p ON p.id = x.preparacion_id WHERE {VIGENTES}"
            ),
            params![hoy, paciente_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
    };
    for (prep, t) in sueltos("preparacion_aparte")? {
        hechos[posicion[&prep]].blister.aparte.push(t);
    }
    for (prep, t) in sueltos("preparacion_omision")? {
        hechos[posicion[&prep]].blister.omitidos.push(t);
    }

    // Los tratamientos de esos pacientes, tal como están hoy (los finalizados también: pueden seguir dentro).
    let filas = todas(
        bd,
        &format!(
            "SELECT t.id, t.paciente_id, t.principio_activo, t.dosis_texto, t.emblistable, t.finalizado_en
               FROM tratamiento t WHERE t.paciente_id IN (SELECT p.paciente_id FROM preparacion p WHERE {VIGENTES}) ORDER BY t.id"
        ),
        params![hoy, paciente_id],
        |r| {
            let dosis: Option<String> = r.get("dosis_texto")?;
            let fin: Option<String> = r.get("finalizado_en")?;
            Ok((
                r.get::<_, i64>("paciente_id")?,
                TratamientoHoy {
                    id: r.get("id")?,
                    nombre: format!(
                        "{} {}",
                        r.get::<_, String>("principio_activo")?,
                        dosis.unwrap_or_default()
                    )
                    .trim()
                    .to_string(),
                    aparte: !col_verdad(r, "emblistable")?,
                    finalizado: fin.is_some_and(|f| !f.is_empty()),
                    pautas: Vec::new(),
                },
            ))
        },
    )?;
    let ids: Vec<i64> = filas.iter().map(|(_, t)| t.id).collect();
    let mut pautas = cargar_pautas(bd, &ids)?;
    let creadas: HashMap<i64, String> = por_trozos(&ids, |t| {
        todas(
            bd,
            &format!(
                "SELECT id, creado_en FROM pauta_version WHERE tratamiento_id IN ({})",
                marcadores(t.len())
            ),
            rusqlite::params_from_iter(t.iter()),
            |r| {
                Ok((
                    r.get(0)?,
                    r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                ))
            },
        )
    })?
    .into_iter()
    .collect();
    let mut tratamientos: HashMap<i64, Vec<TratamientoHoy>> = HashMap::new();
    for (paciente, mut t) in filas {
        t.pautas = pautas
            .remove(&t.id)
            .unwrap_or_default()
            .iter()
            .map(|p| PautaHoy {
                pauta: pauta_a_dominio(p),
                creada_en: p
                    .id
                    .and_then(|i| creadas.get(&(i as i64)).cloned())
                    .unwrap_or_default(),
                instrucciones: p.instrucciones.clone(),
            })
            .collect();
        tratamientos.entry(paciente).or_default().push(t);
    }

    let mut out = Vec::new();
    for h in hechos {
        let suyos = tratamientos
            .get(&h.paciente_id)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let malos = desajustes(&h.blister, suyos, hoy).map_err(interno)?;
        if malos.is_empty() {
            continue;
        }
        out.push(BlisterAfectadoDto {
            preparacion_id: h.id,
            paciente_id: h.paciente_id,
            paciente: h.paciente,
            desajustes: malos
                .iter()
                .map(|d| DesajusteDto {
                    tratamiento_id: d.tratamiento_id,
                    texto: d.texto.clone(),
                    aviso: aviso_de_blister(&h.blister, d, hoy),
                })
                .collect(),
            que_hacer: que_hacer(&h.blister, hoy).to_string(),
            se_puede_corregir: se_puede_corregir(&h.blister, hoy),
            id_publico: h.blister.id_publico,
            estado: h.blister.estado,
            fecha_inicio: h.blister.fecha_inicio,
            fecha_fin: h.blister.fecha_fin,
        });
    }
    Ok(out)
}

/// `blisteresAfectados(pacienteId?)`: los de un paciente, o los de todos los activos.
pub fn listar_blisteres_afectados(
    ctx: &dyn Contexto,
    paciente_id: Option<f64>,
) -> ResultadoSpd<Vec<BlisterAfectadoDto>> {
    exigir_sesion(ctx)?;
    let id = match paciente_id {
        Some(n) if !n.is_finite() || n.fract() != 0.0 => {
            return Err(invalido("Paciente no válido."))
        }
        Some(n) => Some(n as i64),
        None => None,
    };
    blisteres_afectados(bd(ctx)?, &hoy_iso(ctx), id)
}
