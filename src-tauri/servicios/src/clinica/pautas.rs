//! Lectura de pautas desde la base, conversión al dominio y texto legible (port de `clinica/pautas.ts`).

use std::collections::HashMap;

use rusqlite::params_from_iter;
use spd_dominio::tipos::{DosisMomento, PatronPauta as PatronDominio, Pauta};

use super::comun::{marcadores, por_trozos, todas};
use crate::bd::Bd;
use crate::contrato::{DosisPautaDto, OrigenPauta, PatronPauta, PautaDto};
use crate::error::ResultadoSpd;

#[derive(Debug, Clone, PartialEq)]
pub struct MomentoFila {
    pub id: i64,
    pub nombre: String,
    pub orden: f64,
}

pub fn cargar_momentos(bd: &Bd) -> ResultadoSpd<Vec<MomentoFila>> {
    todas(
        bd,
        "SELECT id, nombre, orden FROM momento_toma ORDER BY orden, id",
        [],
        |r| {
            Ok(MomentoFila {
                id: r.get("id")?,
                nombre: r.get("nombre")?,
                orden: r.get("orden")?,
            })
        },
    )
}

pub fn patron_desde(s: &str) -> Option<PatronPauta> {
    Some(match s {
        "diario" => PatronPauta::Diario,
        "dias_semana" => PatronPauta::DiasSemana,
        "cada_n_dias" => PatronPauta::CadaNDias,
        "ciclo" => PatronPauta::Ciclo,
        "si_precisa" => PatronPauta::SiPrecisa,
        _ => return None,
    })
}

pub fn patron_str(p: PatronPauta) -> &'static str {
    match p {
        PatronPauta::Diario => "diario",
        PatronPauta::DiasSemana => "dias_semana",
        PatronPauta::CadaNDias => "cada_n_dias",
        PatronPauta::Ciclo => "ciclo",
        PatronPauta::SiPrecisa => "si_precisa",
    }
}

pub fn origen_desde(s: &str) -> Option<OrigenPauta> {
    Some(match s {
        "receta" => OrigenPauta::Receta,
        "informe_medico" => OrigenPauta::InformeMedico,
        "comunicacion_medico" => OrigenPauta::ComunicacionMedico,
        "paciente" => OrigenPauta::Paciente,
        "revision_farmaceutica" => OrigenPauta::RevisionFarmaceutica,
        "correccion" => OrigenPauta::Correccion,
        _ => return None,
    })
}

pub fn origen_str(o: OrigenPauta) -> &'static str {
    match o {
        OrigenPauta::Receta => "receta",
        OrigenPauta::InformeMedico => "informe_medico",
        OrigenPauta::ComunicacionMedico => "comunicacion_medico",
        OrigenPauta::Paciente => "paciente",
        OrigenPauta::RevisionFarmaceutica => "revision_farmaceutica",
        OrigenPauta::Correccion => "correccion",
    }
}

struct FilaVersion {
    id: i64,
    tratamiento_id: i64,
    version: f64,
    vigente_desde: String,
    vigente_hasta: Option<String>,
    patron: String,
    dias_semana: Option<String>,
    cada_n_dias: Option<f64>,
    ciclo_on: Option<f64>,
    ciclo_off: Option<f64>,
    fecha_ancla: Option<String>,
    instrucciones: Option<String>,
    origen: String,
    origen_detalle: Option<String>,
}

/// `Number(x)` de un trozo de «1,3,5» (vacío → 0, no numérico → NaN).
fn numero_de_texto(t: &str) -> f64 {
    let t = t.trim();
    if t.is_empty() {
        0.0
    } else {
        t.parse().unwrap_or(f64::NAN)
    }
}

/// Todas las versiones de pauta (con dosis) de los tratamientos dados, por tratamiento y en orden de versión.
pub fn cargar_pautas(
    bd: &Bd,
    tratamiento_ids: &[i64],
) -> ResultadoSpd<HashMap<i64, Vec<PautaDto>>> {
    let mut mapa: HashMap<i64, Vec<PautaDto>> = HashMap::new();
    if tratamiento_ids.is_empty() {
        return Ok(mapa);
    }
    let versiones = por_trozos(tratamiento_ids, |t| {
        todas(
            bd,
            &format!(
                "SELECT * FROM pauta_version WHERE tratamiento_id IN ({}) ORDER BY tratamiento_id, version",
                marcadores(t.len())
            ),
            params_from_iter(t.iter()),
            |r| {
                Ok(FilaVersion {
                    id: r.get("id")?,
                    tratamiento_id: r.get("tratamiento_id")?,
                    version: r.get("version")?,
                    vigente_desde: r.get("vigente_desde")?,
                    vigente_hasta: r.get("vigente_hasta")?,
                    patron: r.get("patron")?,
                    dias_semana: r.get("dias_semana")?,
                    cada_n_dias: r.get("cada_n_dias")?,
                    ciclo_on: r.get("ciclo_on")?,
                    ciclo_off: r.get("ciclo_off")?,
                    fecha_ancla: r.get("fecha_ancla")?,
                    instrucciones: r.get("instrucciones")?,
                    origen: r.get("origen")?,
                    origen_detalle: r.get("origen_detalle")?,
                })
            },
        )
    })?;
    let ids_version: Vec<i64> = versiones.iter().map(|v| v.id).collect();
    let dosis = por_trozos(&ids_version, |t| {
        todas(
            bd,
            &format!(
                "SELECT pauta_version_id, momento_id, unidades FROM pauta_dosis WHERE pauta_version_id IN ({}) ORDER BY momento_id",
                marcadores(t.len())
            ),
            params_from_iter(t.iter()),
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?, r.get::<_, f64>(2)?)),
        )
    })?;
    let mut por_version: HashMap<i64, Vec<DosisPautaDto>> = HashMap::new();
    for (v, m, u) in dosis {
        por_version.entry(v).or_default().push(DosisPautaDto {
            momento_id: m,
            unidades: u,
        });
    }
    for v in versiones {
        // Un patrón u origen fuera de la lista no puede estar (CHECK de la base).
        let Some(patron) = patron_desde(&v.patron) else {
            continue;
        };
        let origen = origen_desde(&v.origen).unwrap_or(OrigenPauta::Correccion);
        let ancla_vieja = matches!(patron, PatronPauta::CadaNDias | PatronPauta::Ciclo);
        let dto = PautaDto {
            id: Some(v.id as f64),
            version: Some(v.version),
            vigente_desde: v.vigente_desde.clone(),
            vigente_hasta: v.vigente_hasta,
            patron,
            dias_semana: v
                .dias_semana
                .filter(|d| !d.is_empty())
                .map(|d| d.split(',').map(numero_de_texto).collect()),
            cada_n_dias: v.cada_n_dias,
            ciclo_on: v.ciclo_on,
            ciclo_off: v.ciclo_off,
            // Filas anteriores a que la ancla fuera obligatoria: su fase efectiva SIEMPRE fue vigente_desde.
            fecha_ancla: match v.fecha_ancla.filter(|a| !a.is_empty()) {
                Some(a) => Some(a),
                None if ancla_vieja => Some(v.vigente_desde),
                None => None,
            },
            instrucciones: v.instrucciones,
            origen,
            origen_detalle: v.origen_detalle,
            dosis: por_version.remove(&v.id).unwrap_or_default(),
        };
        mapa.entry(v.tratamiento_id).or_default().push(dto);
    }
    Ok(mapa)
}

fn patron_dominio(p: PatronPauta) -> PatronDominio {
    match p {
        PatronPauta::Diario => PatronDominio::Diario,
        PatronPauta::DiasSemana => PatronDominio::DiasSemana,
        PatronPauta::CadaNDias => PatronDominio::CadaNDias,
        PatronPauta::Ciclo => PatronDominio::Ciclo,
        PatronPauta::SiPrecisa => PatronDominio::SiPrecisa,
    }
}

/// `pautaADominio`. El id del momento es entero en el dominio; uno con decimales no existe en la base y lo rechaza
/// antes `guardar_pauta` con el mensaje del TS.
pub fn pauta_a_dominio(p: &PautaDto) -> Pauta {
    Pauta {
        vigente_desde: p.vigente_desde.clone(),
        vigente_hasta: p.vigente_hasta.clone(),
        patron: patron_dominio(p.patron),
        dias_semana: p.dias_semana.clone(),
        cada_n_dias: p.cada_n_dias,
        ciclo_on: p.ciclo_on,
        ciclo_off: p.ciclo_off,
        fecha_ancla: p.fecha_ancla.clone().filter(|a| !a.is_empty()),
        dosis: p
            .dosis
            .iter()
            .map(|d| DosisMomento {
                momento_id: d.momento_id as i64,
                unidades: d.unidades,
            })
            .collect(),
    }
}

const DIAS: [&str; 7] = [
    "lunes",
    "martes",
    "miércoles",
    "jueves",
    "viernes",
    "sábado",
    "domingo",
];

/// `fmtUnidades`: `String(u).replace('.', ',')`.
pub fn fmt_unidades(u: f64) -> String {
    super::comun::num_js(u).replacen('.', ",", 1)
}

fn lista(items: &[String]) -> String {
    if items.len() <= 1 {
        return items.join("");
    }
    format!(
        "{} y {}",
        items[..items.len() - 1].join(", "),
        items[items.len() - 1]
    )
}

/// «1 desayuno + 1 cena, a diario» · «lunes: 1 desayuno» · «1 cena, cada 3 días».
pub fn texto_pauta(p: &PautaDto, momentos: &[MomentoFila]) -> String {
    let orden: HashMap<i64, &MomentoFila> = momentos.iter().map(|m| (m.id, m)).collect();
    let buscar = |id: f64| -> Option<&&MomentoFila> {
        if id.fract() == 0.0 {
            orden.get(&(id as i64))
        } else {
            None
        }
    };
    let mut dosis: Vec<&DosisPautaDto> = p.dosis.iter().collect();
    dosis.sort_by(|a, b| {
        let oa = buscar(a.momento_id).map_or(999.0, |m| m.orden);
        let ob = buscar(b.momento_id).map_or(999.0, |m| m.orden);
        oa.partial_cmp(&ob)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(
                a.momento_id
                    .partial_cmp(&b.momento_id)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
    });
    let dosis = dosis
        .iter()
        .map(|d| {
            let nombre = buscar(d.momento_id).map_or_else(
                || format!("momento {}", super::comun::num_js(d.momento_id)),
                |m| m.nombre.clone(),
            );
            format!("{} {}", fmt_unidades(d.unidades), nombre.to_lowercase())
        })
        .collect::<Vec<_>>()
        .join(" + ");
    match p.patron {
        PatronPauta::Diario => format!("{dosis}, a diario"),
        PatronPauta::DiasSemana => {
            // `[...new Set(...)].sort((a,b) => a-b)`
            let mut ds: Vec<f64> = Vec::new();
            for &d in p.dias_semana.as_deref().unwrap_or(&[]) {
                if !ds.iter().any(|x| x == &d || (x.is_nan() && d.is_nan())) {
                    ds.push(d);
                }
            }
            ds.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            if ds.len() == 7 {
                return format!("{dosis}, a diario");
            }
            let nombres: Vec<String> = ds
                .iter()
                .map(|&d| {
                    if d.fract() == 0.0 && (1.0..=7.0).contains(&d) {
                        DIAS[d as usize - 1].to_string()
                    } else {
                        format!("día {}", super::comun::num_js(d))
                    }
                })
                .collect();
            format!("{}: {dosis}", lista(&nombres))
        }
        PatronPauta::CadaNDias => {
            if p.cada_n_dias == Some(1.0) {
                format!("{dosis}, a diario")
            } else {
                format!(
                    "{dosis}, cada {} días",
                    p.cada_n_dias
                        .map_or("undefined".into(), super::comun::num_js)
                )
            }
        }
        PatronPauta::Ciclo => {
            if p.ciclo_off == Some(0.0) {
                format!("{dosis}, a diario")
            } else {
                format!(
                    "{dosis}, {} días con toma y {} de descanso",
                    p.ciclo_on.map_or("undefined".into(), super::comun::num_js),
                    p.ciclo_off.map_or("undefined".into(), super::comun::num_js)
                )
            }
        }
        PatronPauta::SiPrecisa => format!("si precisa: {dosis}"),
    }
}

/// Conjunto ordenado de días (para guardar «1,3,5»): `[...new Set(d)].sort((a,b)=>a-b).join(',')`.
pub fn dias_semana_texto(dias: &[f64]) -> String {
    let mut vistos: Vec<f64> = Vec::new();
    for &d in dias {
        if !vistos.contains(&d) {
            vistos.push(d);
        }
    }
    vistos.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    vistos
        .iter()
        .map(|d| super::comun::num_js(*d))
        .collect::<Vec<_>>()
        .join(",")
}
