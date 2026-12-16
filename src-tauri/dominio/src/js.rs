//! Utilidades que reproducen la semántica de JavaScript (una sola copia para todo el dominio).
//!
//! Antes de la unificación había copias en `aptitud_spd`, `documentos_gestion`, `etiquetas`, `gs1`, `auditoria`,
//! `calendario_pauta`, `documentos`, `caducidad_spd` y `entrada_envase`. Se compararon todas sobre las mismas
//! entradas (600 000 números, todos los caracteres Unicode y todas las fechas difíciles) y daban lo mismo. Las
//! únicas diferencias con JS estaban en el signo del cero (`Math.round(-0.2)` es `-0` en JS; las copias daban
//! `+0`), que aquí se reproduce. Valores comprobados con Node en `pruebas/js.rs`.

use std::cmp::Ordering;
use std::ops::Range;

use serde_json::Value;

// ───────────────────────── espacios y cadenas ─────────────────────────

/// `\s` de JavaScript (WhiteSpace + LineTerminator). No es `char::is_whitespace`: JS incluye U+FEFF y no U+0085.
pub fn es_espacio_js(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// `\s` de JavaScript como clase de la crate `regex` (la `\s` de `regex` no es la misma).
pub const CLASE_ESPACIO_JS: &str = r"[\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}]";

/// `String.prototype.trim` de JavaScript.
pub fn trim_js(s: &str) -> &str {
    s.trim_matches(es_espacio_js)
}

/// `String.prototype.trimEnd` de JavaScript.
pub fn trim_end_js(s: &str) -> &str {
    s.trim_end_matches(es_espacio_js)
}

/// `.replace(/\s+/g, ' ')` de JavaScript.
pub fn colapsar_espacios_js(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut en_espacio = false;
    for c in s.chars() {
        if es_espacio_js(c) {
            if !en_espacio {
                out.push(' ');
            }
            en_espacio = true;
        } else {
            out.push(c);
            en_espacio = false;
        }
    }
    out
}

/// Longitud en unidades UTF-16 (la `length` de JavaScript).
pub fn longitud_js(s: &str) -> usize {
    s.encode_utf16().count()
}

/// `s.slice(0, n)` de JS en unidades UTF-16. Un par sustituto partido (que en JS dejaría un sustituto suelto)
/// sale como U+FFFD, que es lo que daría al codificarlo a UTF-8.
pub fn cortar_utf16(s: &str, n: usize) -> String {
    let u: Vec<u16> = s.encode_utf16().take(n).collect();
    String::from_utf16_lossy(&u)
}

/// Comparación de cadenas como `<` y `Array.prototype.sort()` de JS: por unidades UTF-16, no por puntos de código.
pub fn cmp_utf16(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

// ───────────────────────── números ─────────────────────────

/// `String(x)` / `Number.prototype.toString()` / `JSON.stringify(x)` (si es finito) de un número de JS.
pub fn numero_js(x: f64) -> String {
    if x.is_nan() {
        return "NaN".to_string();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity" } else { "-Infinity" }.to_string();
    }
    if x == 0.0 {
        return "0".to_string(); // también -0
    }
    if x < 0.0 {
        return format!("-{}", numero_js(-x));
    }
    // `{:e}` de Rust da los dígitos MÁS CORTOS que reconstruyen el f64, igual que JS (Number::toString, ECMA-262).
    let e = format!("{x:e}");
    let (mant, exp) = e.split_once('e').unwrap_or((e.as_str(), "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let digitos: String = mant.chars().filter(|c| c.is_ascii_digit()).collect();
    let k = digitos.len() as i32;
    let n = exp + 1;
    if k <= n && n <= 21 {
        format!("{digitos}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &digitos[..n as usize], &digitos[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{digitos}", "0".repeat((-n) as usize))
    } else {
        let signo = if n - 1 < 0 { '-' } else { '+' };
        let exp_abs = (n - 1).abs();
        if k == 1 {
            format!("{digitos}e{signo}{exp_abs}")
        } else {
            format!("{}.{}e{signo}{exp_abs}", &digitos[..1], &digitos[1..])
        }
    }
}

/// `Math.round` de JavaScript: las mitades suben hacia +∞ (`f64::round` las aleja de cero), y entre -0,5 y -0
/// devuelve `-0`.
pub fn round_js(x: f64) -> f64 {
    if x.is_nan() || x.is_infinite() || x == 0.0 {
        return x;
    }
    if (-0.5..0.0).contains(&x) {
        return -0.0;
    }
    let f = x.floor();
    if x - f >= 0.5 {
        f + 1.0
    } else {
        f
    }
}

/// `Math.max(a, b)` de JavaScript: NaN si cualquiera es NaN (`f64::max` lo ignora) y `+0` gana a `-0`.
pub fn max_js(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() && b.is_sign_negative() {
            -0.0
        } else {
            0.0
        }
    } else {
        a.max(b)
    }
}

/// `Math.min(a, b)` de JavaScript: NaN si cualquiera es NaN y `-0` gana a `+0`.
pub fn min_js(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() || b.is_sign_negative() {
            -0.0
        } else {
            0.0
        }
    } else {
        a.min(b)
    }
}

/// `String(v)` de JavaScript para un valor cualquiera (`None` = `undefined`).
pub fn texto_js(v: Option<&Value>) -> String {
    match v {
        None => "undefined".to_string(),
        Some(Value::Null) => "null".to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => numero_js(n.as_f64().unwrap_or(f64::NAN)),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(a)) => a
            .iter()
            .map(|x| match x {
                Value::Null => String::new(),
                otro => texto_js(Some(otro)),
            })
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".to_string(),
    }
}

/// `Array.prototype.slice(inicio)`/`slice(inicio, fin)` de JavaScript sobre una longitud (índices truncados,
/// negativos desde el final). Devuelve el rango resultante.
pub fn rango_slice_js(largo: usize, inicio: f64, fin: Option<f64>) -> Range<usize> {
    let n = largo as f64;
    let norm = |v: f64| -> usize {
        let v = if v.is_nan() { 0.0 } else { v.trunc() };
        let r = if v < 0.0 {
            max_js(n + v, 0.0)
        } else {
            min_js(v, n)
        };
        r as usize
    };
    let a = norm(inicio);
    let b = fin.map(norm).unwrap_or(largo);
    if b <= a {
        a..a
    } else {
        a..b
    }
}

// ───────────────────────── fechas ─────────────────────────

/// Año bisiesto del calendario gregoriano proléptico (el de `Date`).
pub fn es_bisiesto(anio: i64) -> bool {
    (anio.rem_euclid(4) == 0 && anio.rem_euclid(100) != 0) || anio.rem_euclid(400) == 0
}

/// Días del mes `mes` (1-12) del año `anio`, sin las rarezas de `Date.UTC`.
pub fn dias_del_mes(anio: i64, mes: u32) -> u32 {
    match mes {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if es_bisiesto(anio) {
                29
            } else {
                28
            }
        }
    }
}

/// Último día del mes como `new Date(Date.UTC(anio, mes, 0)).getUTCDate()`. Ojo: `Date.UTC` lee los años
/// 0‥99 como 1900‥1999 (rareza de JS que se reproduce tal cual).
pub fn ultimo_dia_mes_js(anio: i64, mes: u32) -> u32 {
    let a = if (0..=99).contains(&anio) {
        anio + 1900
    } else {
        anio
    };
    dias_del_mes(a, mes)
}

/// Lee `AAAA-MM-DD` con dígitos ASCII (el `\d` de JS sin bandera `u`). Devuelve (año, mes, día) SIN validar
/// que la fecha exista.
pub fn partes_fecha_ascii(fecha: &str) -> Option<(i64, u32, u32)> {
    let b = fecha.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let digitos = |r: Range<usize>| -> Option<u32> {
        let mut v = 0u32;
        for &c in &b[r] {
            if !c.is_ascii_digit() {
                return None;
            }
            v = v * 10 + u32::from(c - b'0');
        }
        Some(v)
    };
    let a = digitos(0..4)?;
    let m = digitos(5..7)?;
    let d = digitos(8..10)?;
    Some((i64::from(a), m, d))
}

/// Parte de fecha de `Date.prototype.toISOString()` (sin recortar): `AAAA-MM-DD`, o `±AAAAAA-MM-DD` fuera de
/// 0000-9999.
pub fn iso_fecha_js(anio: i64, mes: u32, dia: u32) -> String {
    if (0..=9999).contains(&anio) {
        format!("{anio:04}-{mes:02}-{dia:02}")
    } else {
        let signo = if anio < 0 { '-' } else { '+' };
        format!("{signo}{:06}-{mes:02}-{dia:02}", anio.abs())
    }
}
