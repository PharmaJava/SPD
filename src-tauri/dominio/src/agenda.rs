//! Agenda de preparación: a quién le toca blíster y desde qué día. Dominio puro.
//!
//! La cuenta sale de un solo dato: el último día cubierto por los blísteres no anulados del paciente. El siguiente
//! blíster empieza el día después, para que no haya ni un hueco sin medicación ni dos blísteres para el mismo día. Es
//! una PROPUESTA: la fecha la confirma quien prepara, y las comprobaciones del periodo (validez, solape…) son las de siempre.

use chrono::{Duration, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::js::partes_fecha_ascii;

/// Días de antelación con los que un paciente entra en «le toca pronto»: una semana, el periodo normal de un blíster.
pub const DIAS_AGENDA_PRONTO: i64 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SituacionAgenda {
    /// El último blíster ya se acabó: hoy no tiene ninguno.
    Acabado,
    /// Tiene blíster, pero se acaba dentro de [`DIAS_AGENDA_PRONTO`] días.
    Pronto,
    /// Nunca se le ha preparado uno.
    Primero,
    /// Cubierto de sobra: aún no toca.
    MasAdelante,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanAgenda {
    pub situacion: SituacionAgenda,
    /// Último día cubierto por un blíster (AAAA-MM-DD). `None` si nunca ha tenido.
    pub ultimo_fin: Option<String>,
    /// Primer día sin blíster y, por tanto, el que se propone para empezar. Nunca antes de hoy. `None` si es el primero:
    /// ahí no hay de dónde deducirlo.
    pub desde_sugerido: Option<String>,
    /// Días que faltan para quedarse sin blíster: 1 = se acaba hoy; 0 o menos = ya no tiene.
    pub dias: Option<i64>,
}

fn a_fecha(s: &str) -> Result<NaiveDate, String> {
    partes_fecha_ascii(s)
        .and_then(|(a, m, d)| NaiveDate::from_ymd_opt(i32::try_from(a).ok()?, m, d))
        .ok_or_else(|| format!("Fecha no válida en la agenda: «{s}»."))
}

/// Situación de un paciente. Una fecha que no se entiende es un error: no se da por cubierto a nadie por no saber leerla.
pub fn planificar(hoy: &str, ultimo_fin: Option<&str>) -> Result<PlanAgenda, String> {
    let h = a_fecha(hoy)?;
    let Some(fin) = ultimo_fin else {
        return Ok(PlanAgenda {
            situacion: SituacionAgenda::Primero,
            ultimo_fin: None,
            desde_sugerido: None,
            dias: None,
        });
    };
    let siguiente = a_fecha(fin)? + Duration::days(1);
    let dias = (siguiente - h).num_days();
    let situacion = if dias <= 0 {
        SituacionAgenda::Acabado
    } else if dias <= DIAS_AGENDA_PRONTO {
        SituacionAgenda::Pronto
    } else {
        SituacionAgenda::MasAdelante
    };
    Ok(PlanAgenda {
        situacion,
        ultimo_fin: Some(fin.to_string()),
        desde_sugerido: Some(siguiente.max(h).format("%Y-%m-%d").to_string()),
        dias: Some(dias),
    })
}

/// Orden de la lista: primero quien ya no tiene blíster (el que lleva más tiempo, antes), después a quien se le acaba
/// antes, después los que empiezan y al final los que van sobrados.
pub fn clave_orden(p: &PlanAgenda) -> (u8, i64) {
    let grupo = match p.situacion {
        SituacionAgenda::Acabado => 0,
        SituacionAgenda::Pronto => 1,
        SituacionAgenda::Primero => 2,
        SituacionAgenda::MasAdelante => 3,
    };
    (grupo, p.dias.unwrap_or(0))
}
