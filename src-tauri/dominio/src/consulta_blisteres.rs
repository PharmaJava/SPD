//! Consulta de blísteres: filtros, orden y paginación ya comprobados.
//!
//! El servicio sólo traduce `ConsultaNormalizada` a SQL con columnas de una lista cerrada (`ColumnaOrden`): nada
//! de lo que escribe el usuario llega a la consulta como texto de SQL.
//!
//! Por defecto NO sale el histórico (entregados y anulados): hay que pedirlo. Si se filtra expresamente por
//! «entregado» o «anulado», ese filtro manda.
//!
//! FUNCIONES PURAS.

use serde::{Deserialize, Serialize};

use crate::js::{longitud_js, partes_fecha_ascii, trim_js};

/// Filas por página por defecto y máximo.
pub const POR_PAGINA: i64 = 25;
pub const MAX_POR_PAGINA: i64 = 200;

pub const ESTADOS: [&str; 5] = ["borrador", "preparado", "validado", "entregado", "anulado"];
pub const ESTADOS_HISTORICO: [&str; 2] = ["entregado", "anulado"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum ColumnaOrden {
    Paciente,
    Centro,
    Id,
    Estado,
    #[default]
    FechaInicio,
    FechaFin,
    FechaPreparacion,
}

/// Lo que pide la pantalla.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FiltroBlisteres {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estado: Option<String>,
    /// Centro concreto. 0 = pacientes sin centro (individuales).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub centro_id: Option<i64>,
    /// Blísteres cuyo periodo toca este rango (AAAA-MM-DD).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desde: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hasta: Option<String>,
    /// Nombre del paciente o identificador del blíster.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texto: Option<String>,
    #[serde(default)]
    pub incluir_historico: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orden: Option<ColumnaOrden>,
    #[serde(default)]
    pub descendente: bool,
    /// Desde 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pagina: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub por_pagina: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsultaNormalizada {
    /// Estados que entran (nunca vacío).
    pub estados: Vec<&'static str>,
    pub centro_id: Option<i64>,
    pub desde: Option<String>,
    pub hasta: Option<String>,
    /// Texto en minúsculas y sin espacios a los lados.
    pub texto: Option<String>,
    pub orden: ColumnaOrden,
    pub descendente: bool,
    pub pagina: i64,
    pub por_pagina: i64,
    pub desplazamiento: i64,
}

fn fecha_ok(f: &str) -> bool {
    partes_fecha_ascii(f).is_some_and(|(_, m, d)| (1..=12).contains(&m) && (1..=31).contains(&d))
}

/// Comprueba y completa el filtro. `Err` con el motivo si algo no se entiende (nunca se ignora en silencio).
pub fn normalizar_consulta(f: &FiltroBlisteres) -> Result<ConsultaNormalizada, String> {
    let estados: Vec<&'static str> =
        match f.estado.as_deref().map(trim_js).filter(|e| !e.is_empty()) {
            None | Some("todos") | Some("todas") => ESTADOS
                .iter()
                .copied()
                .filter(|e| f.incluir_historico || !ESTADOS_HISTORICO.contains(e))
                .collect(),
            Some(e) => vec![*ESTADOS
                .iter()
                .find(|x| **x == e)
                .ok_or_else(|| format!("Estado desconocido: «{e}»."))?],
        };
    for (nombre, v) in [("desde", &f.desde), ("hasta", &f.hasta)] {
        if let Some(x) = v.as_deref().filter(|x| !x.is_empty()) {
            if !fecha_ok(x) {
                return Err(format!("La fecha «{nombre}» no es válida (AAAA-MM-DD)."));
            }
        }
    }
    let desde = f.desde.clone().filter(|x| !x.is_empty());
    let hasta = f.hasta.clone().filter(|x| !x.is_empty());
    if let (Some(a), Some(b)) = (&desde, &hasta) {
        if a > b {
            return Err("La fecha «desde» es posterior a «hasta».".to_string());
        }
    }
    if f.centro_id.is_some_and(|c| c < 0) {
        return Err("El centro indicado no es válido.".to_string());
    }
    let texto = f
        .texto
        .as_deref()
        .map(|t| trim_js(t).to_lowercase())
        .filter(|t| !t.is_empty());
    if texto.as_deref().is_some_and(|t| longitud_js(t) > 100) {
        return Err("El texto de búsqueda es demasiado largo.".to_string());
    }
    let por_pagina = f.por_pagina.unwrap_or(POR_PAGINA).clamp(1, MAX_POR_PAGINA);
    let pagina = f.pagina.unwrap_or(1).max(1);
    Ok(ConsultaNormalizada {
        estados,
        centro_id: f.centro_id,
        desde,
        hasta,
        texto,
        orden: f.orden.unwrap_or_default(),
        descendente: f.descendente,
        pagina,
        por_pagina,
        desplazamiento: (pagina - 1) * por_pagina,
    })
}

/// Nº de páginas para `total` filas (al menos 1).
pub fn paginas(total: i64, por_pagina: i64) -> i64 {
    if total <= 0 || por_pagina <= 0 {
        1
    } else {
        (total + por_pagina - 1) / por_pagina
    }
}
