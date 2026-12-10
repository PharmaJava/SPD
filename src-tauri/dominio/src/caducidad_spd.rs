//! Port de `src/dominio/caducidad-spd.ts`.
//!
//! Caducidad y validación de un SPD.
//!
//! Regla general (documentos de referencia CTI-SPD / SEFAC): el SPD vale como máximo 14 días desde el
//! desemblistado hasta el último día de administración, y nunca más que el lote que antes caduque.
//!
//! CRITERIO ESTRICTO (docs/12 #13): los días son NATURALES y el de la preparación CUENTA como el primero. Preparado
//! el día D con validez 14, el último día cubierto es D+13 (14 días: D … D+13). Un periodo de 15 días con validez 14
//! BLOQUEA aunque empiece el mismo día de la preparación.
//!
//! DECISIÓN DE ANTONIO (28-oct-2026): el programa permite, de forma OPCIONAL y explícita, validez de hasta 30 días:
//!   - viene APAGADO; el titular lo activa en Ajustes leyendo un aviso;
//!   - cada preparación por encima de 14 días exige una justificación escrita;
//!   - queda marcada en la preparación, en la etiqueta interna y en la auditoría.
//!
//! FUNCIONES PURAS. Fechas ISO AAAA-MM-DD, aritmética en UTC (reproduce la de `Date` de JS).

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::auditoria::cmp_utf16;
use crate::documentos_gestion::trim_js;

pub const DIAS_VALIDEZ_ESTANDAR: i64 = 14;
pub const DIAS_VALIDEZ_MAXIMA_EXTENDIDA: i64 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rol {
    Titular,
    Farmaceutico,
    Tecnico,
    Administrativo,
}

/// Sólo un farmacéutico (o el titular, que lo es) puede validar un SPD.
pub fn puede_validar(rol: Rol) -> bool {
    matches!(rol, Rol::Farmaceutico | Rol::Titular)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntradaCaducidad {
    /// Caducidades (AAAA-MM-DD) de cada lote incluido en el blíster.
    pub caducidades_lotes: Vec<String>,
    /// Día en que se desemblista/prepara.
    pub fecha_preparacion: String,
    /// Validez que se pretende, en días.
    pub dias_validez: f64,
    /// Ajuste del titular: ¿se admiten validez de más de 14 días?
    pub validez_extendida_permitida: bool,
    /// Justificación escrita, obligatoria si diasValidez > 14.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub justificacion: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitadaPor {
    Validez,
    Lote,
}

/// El orden de los campos es el de las claves del objeto en el TS (`JSON.stringify`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultadoCaducidad {
    pub ok: bool,
    /// Validez superior a la estándar: hay que marcarla en la preparación.
    pub fuera_de_estandar: bool,
    pub avisos: Vec<String>,
    pub errores: Vec<String>,
    /// Último día de administración permitido (= caducidad del SPD): preparación + validez − 1 días.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caducidad_spd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limitada_por: Option<LimitadaPor>,
}

fn es_bisiesto(a: i64) -> bool {
    (a % 4 == 0 && a % 100 != 0) || a % 400 == 0
}

fn dias_del_mes(a: i64, m: i64) -> i64 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if es_bisiesto(a) => 29,
        _ => 28,
    }
}

/// Fecha ISO REAL de calendario: `/^\d{4}-\d{2}-\d{2}$/` (dígitos ASCII) + ida y vuelta por `Date`.
fn partes_fecha(s: &str) -> Option<(i64, i64, i64)> {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    if ![0, 1, 2, 3, 5, 6, 8, 9]
        .iter()
        .all(|&i| b[i].is_ascii_digit())
    {
        return None;
    }
    let a: i64 = s[0..4].parse().ok()?;
    let m: i64 = s[5..7].parse().ok()?;
    let d: i64 = s[8..10].parse().ok()?;
    if !(1..=12).contains(&m) || d < 1 || d > dias_del_mes(a, m) {
        return None;
    }
    Some((a, m, d))
}

fn es_fecha(s: &str) -> bool {
    partes_fecha(s).is_some()
}

/// Días desde 1970-01-01 (algoritmo de Howard Hinnant, calendario gregoriano proléptico como `Date`).
fn dias_desde_civil(a: i64, m: i64, d: i64) -> i64 {
    let a = if m <= 2 { a - 1 } else { a };
    let era = a.div_euclid(400);
    let ae = a - era * 400;
    let mp = (m + 9) % 12;
    let dia_anio = (153 * mp + 2) / 5 + d - 1;
    let dia_era = ae * 365 + ae / 4 - ae / 100 + dia_anio;
    era * 146097 + dia_era - 719468
}

fn civil_desde_dias(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let dia_era = z - era * 146097;
    let ae = (dia_era - dia_era / 1460 + dia_era / 36524 - dia_era / 146096) / 365;
    let dia_anio = dia_era - (365 * ae + ae / 4 - ae / 100);
    let mp = (5 * dia_anio + 2) / 153;
    let d = dia_anio - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (ae + era * 400 + if m <= 2 { 1 } else { 0 }, m, d)
}

/// `new Date(fecha + 'T00:00:00Z')` + `setUTCDate(+dias)` + `toISOString().slice(0, 10)`.
/// Fuera de 0000-9999, `toISOString` usa el año extendido «±AAAAAA», y el recorte a 10 caracteres se copia tal cual.
fn sumar_dias(fecha: &str, dias: i64) -> String {
    let (a, m, d) = partes_fecha(fecha).unwrap_or((1970, 1, 1));
    let (a, m, d) = civil_desde_dias(dias_desde_civil(a, m, d) + dias);
    let iso = if (0..=9999).contains(&a) {
        format!("{a:04}-{m:02}-{d:02}")
    } else {
        let signo = if a < 0 { '-' } else { '+' };
        format!("{signo}{:06}-{m:02}-{d:02}", a.abs())
    };
    iso.chars().take(10).collect()
}

fn menor_que(a: &str, b: &str) -> bool {
    cmp_utf16(a, b) == Ordering::Less
}

pub fn calcular_caducidad_spd(e: &EntradaCaducidad) -> ResultadoCaducidad {
    let mut r = ResultadoCaducidad {
        ok: false,
        fuera_de_estandar: false,
        avisos: vec![],
        errores: vec![],
        caducidad_spd: None,
        limitada_por: None,
    };
    if !es_fecha(&e.fecha_preparacion) {
        r.errores
            .push("Fecha de preparación no válida.".to_string());
    }
    if e.caducidades_lotes.is_empty() || !e.caducidades_lotes.iter().all(|c| es_fecha(c)) {
        r.errores
            .push("Falta la caducidad de algún lote.".to_string());
    }
    let entero = e.dias_validez.is_finite() && e.dias_validez.fract() == 0.0;
    if !entero || e.dias_validez < 1.0 {
        r.errores
            .push("La validez debe ser un número entero de días.".to_string());
    }
    if !r.errores.is_empty() {
        return r;
    }

    if e.dias_validez > DIAS_VALIDEZ_MAXIMA_EXTENDIDA as f64 {
        r.errores.push(format!(
            "El máximo que admite el programa es {DIAS_VALIDEZ_MAXIMA_EXTENDIDA} días."
        ));
        return r;
    }
    let dias = e.dias_validez as i64;
    if dias > DIAS_VALIDEZ_ESTANDAR {
        if !e.validez_extendida_permitida {
            r.errores.push(format!(
                "Validez de más de {DIAS_VALIDEZ_ESTANDAR} días no activada en Ajustes."
            ));
            return r;
        }
        let justificada = match &e.justificacion {
            Some(j) if !j.is_empty() => trim_js(j).encode_utf16().count() >= 10,
            _ => false,
        };
        if !justificada {
            r.errores.push(
                "Una validez superior a 14 días exige una justificación escrita.".to_string(),
            );
            return r;
        }
        r.fuera_de_estandar = true;
        r.avisos.push(format!(
            "Validez de {dias} días: supera los {DIAS_VALIDEZ_ESTANDAR} de los documentos de referencia. Queda registrada como desviación."
        ));
    }

    let por_validez = sumar_dias(&e.fecha_preparacion, dias - 1); // el día de preparación es el primero
    let mut lotes = e.caducidades_lotes.clone();
    lotes.sort_by(|a, b| cmp_utf16(a, b));
    let menor_lote = lotes[0].clone();
    let (caducidad, limitada) = if menor_que(&menor_lote, &por_validez) {
        (menor_lote, LimitadaPor::Lote)
    } else {
        (por_validez, LimitadaPor::Validez)
    };
    if menor_que(&caducidad, &e.fecha_preparacion) {
        r.errores
            .push("Hay un lote ya caducado: no se puede preparar.".to_string());
        return r;
    }
    r.caducidad_spd = Some(caducidad);
    r.limitada_por = Some(limitada);
    r.ok = true;
    r
}

/// ¿El último día de administración cabe dentro de la caducidad del SPD?
pub fn periodo_cabe(fecha_fin_administracion: &str, caducidad_spd: &str) -> bool {
    // Una fecha ausente o mal formada NUNCA puede decir que «cabe» ('' <= '2026-…' es true).
    if !es_fecha(fecha_fin_administracion) || !es_fecha(caducidad_spd) {
        return false;
    }
    cmp_utf16(fecha_fin_administracion, caducidad_spd) != Ordering::Greater
}
