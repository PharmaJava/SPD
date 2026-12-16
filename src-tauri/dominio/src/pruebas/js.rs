//! Pruebas de `js.rs`. Cada valor esperado está comprobado con Node (`String(x)`, `Math.round`, `trim`…).
use crate::js::*;
use serde_json::json;
use std::cmp::Ordering;

#[test]
fn numero_js_como_string_de_js() {
    let casos: &[(f64, &str)] = &[
        (0.0, "0"),
        (-0.0, "0"),
        (1e21, "1e+21"),
        (-1e21, "-1e+21"),
        (1e-7, "1e-7"),
        (-1e-7, "-1e-7"),
        (1e-6, "0.000001"),
        (9.999999999999999e20, "999999999999999900000"),
        (f64::NAN, "NaN"),
        (f64::INFINITY, "Infinity"),
        (f64::NEG_INFINITY, "-Infinity"),
        (0.1 + 0.2, "0.30000000000000004"),
        (123456789012345680000.0, "123456789012345680000"),
        (9007199254740992.0, "9007199254740992"),
        (5e-324, "5e-324"),
        (f64::MAX, "1.7976931348623157e+308"),
        (123.456, "123.456"),
        (1e20, "100000000000000000000"),
        (-3e-7, "-3e-7"),
        (1.5, "1.5"),
    ];
    for &(x, esperado) in casos {
        assert_eq!(numero_js(x), esperado, "{x:?}");
    }
}

#[test]
fn round_js_como_math_round() {
    let casos: &[(f64, f64)] = &[
        (1.5, 2.0),
        (-1.5, -1.0),
        (2.5, 3.0),
        (-2.5, -2.0),
        (0.49999999999999994, 0.0),
        (123.456, 123.0),
        (1.005, 1.0),
        (1e21, 1e21),
        (-4503599627370495.5, -4503599627370495.0),
    ];
    for &(x, esperado) in casos {
        assert_eq!(round_js(x), esperado, "{x:?}");
    }
    // Math.round(-0.5), (-0.2), (-1e-7) y (-0) son -0 en JS.
    for x in [-0.5, -0.2, -1e-7, -0.0] {
        let r = round_js(x);
        assert!(r == 0.0 && r.is_sign_negative(), "{x:?} → {r:?}");
    }
    assert!(round_js(0.2) == 0.0 && r_positivo(round_js(0.2)));
    assert!(round_js(f64::NAN).is_nan());
    assert_eq!(round_js(f64::INFINITY), f64::INFINITY);
}

fn r_positivo(x: f64) -> bool {
    x.is_sign_positive()
}

#[test]
fn max_y_min_como_math() {
    assert!(max_js(1.0, f64::NAN).is_nan());
    assert!(min_js(f64::NAN, 1.0).is_nan());
    assert_eq!(max_js(2.0, 3.0), 3.0);
    assert_eq!(min_js(2.0, 3.0), 2.0);
    // Math.max(-0, 0) y Math.max(0, -0) son +0; Math.min(0, -0) y Math.min(-0, 0) son -0.
    assert!(max_js(-0.0, 0.0).is_sign_positive());
    assert!(max_js(0.0, -0.0).is_sign_positive());
    assert!(min_js(0.0, -0.0).is_sign_negative());
    assert!(min_js(-0.0, 0.0).is_sign_negative());
}

#[test]
fn espacios_como_js() {
    for c in [
        '\t', '\n', '\u{0B}', '\u{0C}', '\r', ' ', '\u{A0}', '\u{1680}', '\u{2000}', '\u{200A}',
        '\u{2028}', '\u{2029}', '\u{202F}', '\u{205F}', '\u{3000}', '\u{FEFF}',
    ] {
        assert!(es_espacio_js(c), "{c:?}");
    }
    // U+0085 no es espacio en JS (sí para char::is_whitespace); U+180E tampoco desde Unicode 6.3.
    for c in ['\u{85}', '\u{180E}', '\u{200B}', 'a'] {
        assert!(!es_espacio_js(c), "{c:?}");
    }
    assert_eq!(trim_js(" \u{FEFF}a\u{85}\u{A0}\u{3000}"), "a\u{85}");
    assert_eq!(longitud_js(trim_js("x\u{85}")), 2);
    assert_eq!(trim_js(""), "");
    assert_eq!(trim_js("\u{3000}\u{FEFF}"), "");
    assert_eq!(trim_end_js("  a \u{FEFF}"), "  a");
    assert_eq!(
        colapsar_espacios_js("a\u{A0}\u{3000}b \u{FEFF} c\u{85}d"),
        "a b c\u{85}d"
    );
    let re = regex::Regex::new(&format!("^{CLASE_ESPACIO_JS}+$")).unwrap();
    assert!(re.is_match("\u{FEFF}\u{3000}\u{A0}\t"));
    assert!(!re.is_match("\u{85}"));
}

#[test]
fn cadenas_en_unidades_utf16() {
    assert_eq!(longitud_js("😀"), 2);
    assert_eq!(longitud_js(""), 0);
    assert_eq!(cortar_utf16("a😀b", 2), "a\u{FFFD}");
    assert_eq!(cortar_utf16("a😀b", 3), "a😀");
    // ["b","a","😀","￿"].sort() → a, b, 😀, ￿ (U+1F600 empieza por D83D < FFFF).
    let mut v = vec!["b", "a", "😀", "\u{FFFF}"];
    v.sort_by(|a, b| cmp_utf16(a, b));
    assert_eq!(v, vec!["a", "b", "😀", "\u{FFFF}"]);
    assert_eq!(cmp_utf16("😀", "\u{FFFF}"), Ordering::Less);
}

#[test]
fn texto_js_y_slice() {
    assert_eq!(texto_js(None), "undefined");
    assert_eq!(texto_js(Some(&json!(null))), "null");
    assert_eq!(texto_js(Some(&json!([1, null, "a", [2, 3]]))), "1,,a,2,3");
    assert_eq!(texto_js(Some(&json!({"a": 1}))), "[object Object]");
    assert_eq!(texto_js(Some(&json!(1e21))), "1e+21");
    // [0,1,2,3,4].slice(-2) → [3,4]; .slice(1, -1) → [1,2,3]; .slice(NaN, 2) → [0,1]; .slice(3, 1) → [].
    assert_eq!(rango_slice_js(5, -2.0, None), 3..5);
    assert_eq!(rango_slice_js(5, 1.0, Some(-1.0)), 1..4);
    assert_eq!(rango_slice_js(5, f64::NAN, Some(2.0)), 0..2);
    assert_eq!(rango_slice_js(5, 3.0, Some(1.0)), 3..3);
    assert_eq!(rango_slice_js(5, -10.0, Some(99.0)), 0..5);
}

#[test]
fn fechas_como_date() {
    // new Date(Date.UTC(a, 2, 0)).getUTCDate(): 50 → 28 (año 1950), 100 → 28, 1900 → 28, 2000 → 29.
    assert_eq!(ultimo_dia_mes_js(50, 2), 28);
    assert_eq!(ultimo_dia_mes_js(100, 2), 28);
    assert_eq!(ultimo_dia_mes_js(1900, 2), 28);
    assert_eq!(ultimo_dia_mes_js(2000, 2), 29);
    // Date.UTC(0, 2, 0) es febrero de 1900 (28), aunque el año 0 proléptico es bisiesto (29).
    assert_eq!(ultimo_dia_mes_js(0, 2), 28);
    assert_eq!(dias_del_mes(0, 2), 29);
    assert_eq!(ultimo_dia_mes_js(1, 2), 28);
    assert_eq!(ultimo_dia_mes_js(4, 2), 29);
    assert!(es_bisiesto(2024) && !es_bisiesto(2100) && es_bisiesto(2000));
    assert_eq!(partes_fecha_ascii("2026-02-31"), Some((2026, 2, 31)));
    assert_eq!(partes_fecha_ascii("２０２６-01-01"), None);
    assert_eq!(partes_fecha_ascii("2026-1-01"), None);
    assert_eq!(partes_fecha_ascii(""), None);
    // new Date(Date.UTC(-1,0,1)).toISOString() → -000001-01-01…; año 10000 → +010000-01-01…
    assert_eq!(iso_fecha_js(-1, 1, 1), "-000001-01-01");
    assert_eq!(iso_fecha_js(10000, 1, 1), "+010000-01-01");
    assert_eq!(iso_fecha_js(26, 3, 9), "0026-03-09");
}
