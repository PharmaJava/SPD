//! «Buscar por lote»: en qué blísteres se usó un lote y en qué cajas en custodia está (para una retirada o una
//! alerta de calidad).
//!
//! El cruce es el MISMO que el de las alertas de calidad (`alertas_calidad::clave_lote` y `clave_cn`): mayúsculas,
//! sin separadores y sin ceros iniciales de cada grupo de dígitos. Sin CN, casa ese lote de CUALQUIER medicamento
//! (y se dice): en una retirada es mejor ver de más que de menos.
//!
//! FUNCIONES PURAS.

use serde::{Deserialize, Serialize};

use crate::alertas_calidad::{clave_cn, clave_lote};
use crate::gs1::normalizar_cn;
use crate::js::{longitud_js, trim_js};

/// Lote más largo que se admite al buscar (como en la entrada de cajas).
pub const MAX_LOTE: usize = 60;

/// Búsqueda ya comprobada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BusquedaLote {
    /// El lote tal como se escribió (sin espacios a los lados).
    pub lote: String,
    /// CN de 6 dígitos, si se indicó.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cn: Option<String>,
    /// Clave de cruce del lote.
    pub clave_lote: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clave_cn: Option<String>,
}

/// Comprueba lo escrito. El lote es obligatorio; un CN que no se entiende se rechaza (no se busca «sin CN» a
/// escondidas: el resultado sería otro).
pub fn preparar_busqueda(lote: &str, cn: Option<&str>) -> Result<BusquedaLote, String> {
    let l = trim_js(lote).to_string();
    if l.is_empty() {
        return Err("Escribe el lote que buscas.".to_string());
    }
    if longitud_js(&l) > MAX_LOTE {
        return Err(format!(
            "El lote es demasiado largo (más de {MAX_LOTE} caracteres)."
        ));
    }
    let clave = clave_lote(Some(&l));
    if clave.is_empty() {
        return Err("El lote no tiene ninguna letra ni ningún número.".to_string());
    }
    let cn = match cn.map(trim_js).filter(|c| !c.is_empty()) {
        None => None,
        Some(c) => Some(normalizar_cn(c).ok_or_else(|| {
            format!("El CN «{c}» no se entiende: escríbelo con sus 6 dígitos (o déjalo vacío).")
        })?),
    };
    Ok(BusquedaLote {
        lote: l,
        clave_cn: cn.as_deref().map(|c| clave_cn(Some(c))),
        cn,
        clave_lote: clave,
    })
}

/// ¿Esta caja (CN y lote) es del lote buscado?
pub fn casa(b: &BusquedaLote, cn: &str, lote: &str) -> bool {
    if clave_lote(Some(lote)) != b.clave_lote {
        return false;
    }
    match &b.clave_cn {
        None => true,
        Some(c) => &clave_cn(Some(cn)) == c,
    }
}
