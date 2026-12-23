//! Dar de alta A MANO una alerta de calidad y saber a quién afecta.
//!
//! El cruce con las cajas es SIEMPRE el de `alertas_calidad` (mismas claves de lote y CN): aquí sólo se decide si lo
//! escrito identifica algo, a cuánto alcanza y qué hay que hacer con cada caja y cada blíster.
//!
//! - Sin CN ni lote no se guarda: no identificaría ninguna caja.
//! - Un lote sin ninguna letra ni cifra («---») se rechaza: el cruce lo tomaría por «sin lote», y una alerta de un lote
//!   se convertiría, sin decirlo, en una de TODOS los lotes de ese CN.
//! - Sólo con CN alcanza a todos los lotes: es una alerta legítima, pero hay que decirlo antes de guardar.
//!
//! FUNCIONES PURAS.

use serde::{Deserialize, Serialize};

use crate::alertas_calidad::{clave_cn, clave_lote, Actuacion};
use crate::gs1::normalizar_cn;
use crate::js::trim_js;
use crate::situacion_paciente::sumar_meses;
use crate::tipos::EstadoEnvase;

/// A qué cajas llega la alerta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlcanceAlerta {
    /// Ese lote de ese medicamento.
    LoteDelMedicamento,
    /// Ese lote, sea del medicamento que sea (no se indicó CN).
    LoteDeCualquierMedicamento,
    /// TODOS los lotes de ese medicamento (no se indicó lote).
    TodosLosLotes,
}

/// Alerta ya comprobada: el CN con sus 6 cifras y el lote tal como se escribió.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AltaAlerta {
    pub referencia: String,
    pub cn: Option<String>,
    pub lote: Option<String>,
    pub fecha: Option<String>,
    pub alcance: AlcanceAlerta,
}

fn escrito(v: Option<&str>) -> Option<&str> {
    v.map(trim_js).filter(|t| !t.is_empty())
}

/// Alcance de una alerta ya guardada. `None` si no identifica nada (no debería existir).
pub fn alcance(cn: Option<&str>, lote: Option<&str>) -> Option<AlcanceAlerta> {
    match (escrito(cn).is_some(), !clave_lote(escrito(lote)).is_empty()) {
        (true, true) => Some(AlcanceAlerta::LoteDelMedicamento),
        (false, true) => Some(AlcanceAlerta::LoteDeCualquierMedicamento),
        (true, false) => Some(AlcanceAlerta::TodosLosLotes),
        (false, false) => None,
    }
}

/// Comprueba lo escrito antes de guardar (y antes de enseñar a quién afecta). El error se puede enseñar tal cual.
pub fn comprobar_alta(
    referencia: &str,
    cn: Option<&str>,
    lote: Option<&str>,
    fecha: Option<&str>,
    hoy: &str,
) -> Result<AltaAlerta, String> {
    let referencia = trim_js(referencia);
    if referencia.is_empty() {
        return Err("Escribe la referencia de la alerta (p. ej. R_12/2026).".into());
    }
    let cn = match escrito(cn) {
        None => None,
        Some(t) => Some(
            normalizar_cn(t)
                .filter(|c| (3..=6).contains(&clave_cn(Some(c)).len()))
                .ok_or_else(|| {
                    format!("El CN de la alerta («{t}») no es válido: son las 6 cifras que lleva la caja. Una alerta con un CN que no se entiende no se podría cruzar con las cajas.")
                })?,
        ),
    };
    let lote = escrito(lote);
    if let Some(l) = lote {
        if clave_lote(Some(l)).is_empty() {
            return Err(format!(
                "El lote «{l}» no tiene ninguna letra ni cifra. Si la alerta es de todos los lotes, déjalo vacío."
            ));
        }
    }
    let Some(alcance) = alcance(cn.as_deref(), lote) else {
        return Err(
            "La alerta necesita un CN o un lote: sin ellos no identifica ninguna caja.".into(),
        );
    };
    let fecha = escrito(fecha);
    if let Some(f) = fecha {
        if sumar_meses(f, 0).as_deref() != Some(f) {
            return Err("La fecha de la alerta no es válida (AAAA-MM-DD).".into());
        }
        if f > hoy {
            return Err("La fecha de la alerta es futura: revísala.".into());
        }
    }
    Ok(AltaAlerta {
        referencia: referencia.to_string(),
        cn,
        lote: lote.map(str::to_string),
        fecha: fecha.map(str::to_string),
        alcance,
    })
}

/// Dónde está una caja afectada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SituacionCaja {
    /// En la farmacia: hay que apartarla.
    EnCustodia,
    /// La tiene el paciente: hay que avisarle.
    EnCasa,
    /// Gastada en blísteres, retirada o desechada: ya no está.
    Fuera,
}

/// `aparte`: medicación que no va en el blíster (insulina, jarabes…). Cuando se agota aquí es que se la llevó entera.
pub fn situacion_caja(estado: EstadoEnvase, aparte: bool) -> SituacionCaja {
    match estado {
        EstadoEnvase::EnUso => SituacionCaja::EnCustodia,
        EstadoEnvase::Devuelto => SituacionCaja::EnCasa,
        EstadoEnvase::Agotado if aparte => SituacionCaja::EnCasa,
        _ => SituacionCaja::Fuera,
    }
}

/// Qué pasa con un blíster en el que se usó una caja afectada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SituacionBlister {
    /// Sigue en la farmacia: no se entrega.
    SinEntregar,
    /// Lo tiene el paciente. `en_curso`: todavía le quedan días (es lo primero que hay que avisar).
    Entregado { en_curso: bool },
    /// Anulado sin haberse entregado: nada que hacer.
    SinEfecto,
}

pub fn situacion_blister(
    actuacion: Option<Actuacion>,
    fecha_fin: &str,
    hoy: &str,
) -> SituacionBlister {
    match actuacion {
        Some(Actuacion::AvisarPacienteEntregado) => SituacionBlister::Entregado {
            en_curso: fecha_fin >= hoy,
        },
        Some(_) => SituacionBlister::SinEntregar,
        None => SituacionBlister::SinEfecto,
    }
}
