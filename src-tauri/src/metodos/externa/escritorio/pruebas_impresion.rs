//! Traducción de `tests/principal-impresion.test.ts`, de la parte de `tests/pdf-nombre-sugerido.test.ts` y de
//! `tests/etiquetas-hoja.test.ts` que prueban `argumentosPdf`.

use serde_json::{json, Value};

use super::*;

#[test]
fn mm_a_micras_y_pulgadas() {
    assert_eq!(mm_a_micras(100.0), 100000.0);
    assert_eq!(mm_a_micras(99.1), 99100.0);
    assert_eq!(mm_a_micras(38.1), 38100.0);
    assert!((mm_a_pulgadas(25.4) - 1.0).abs() < 1e-12);
}

#[test]
fn html_solo_texto_no_vacio_y_de_tamano_razonable() {
    assert_eq!(motivo_html_invalido(Some(&json!("<p>x</p>"))), None);
    // `undefined` y `{}`: argumento ausente u objeto.
    assert!(motivo_html_invalido(None).is_some());
    for h in [json!(null), json!(5), json!({}), json!(""), json!("   \n")] {
        assert!(motivo_html_invalido(Some(&h)).is_some(), "{h}");
    }
    let grande = Value::String("a".repeat(MAX_HTML_BYTES + 1));
    assert!(motivo_html_invalido(Some(&grande)).is_some());
}

#[test]
fn opciones_validas_y_por_defecto() {
    assert_eq!(normalizar_opciones(None), Ok(OpcionesImpresion::default()));
    assert_eq!(
        normalizar_opciones(Some(&json!({}))),
        Ok(OpcionesImpresion::default())
    );
    let r = normalizar_opciones(Some(
        &json!({ "impresora": "Zebra ZD220", "anchoMm": 100, "altoMm": 150, "silenciosa": true }),
    ));
    assert_eq!(
        r,
        Ok(OpcionesImpresion {
            impresora: Some("Zebra ZD220".into()),
            ancho_mm: Some(100.0),
            alto_mm: Some(150.0),
            silenciosa: Some(true),
        })
    );
}

#[test]
fn opciones_invalidas_rechazadas() {
    // `{ anchoMm: NaN, altoMm: 10 }` del TS no puede llegar: JSON no tiene NaN (se lee como null → falta el ancho).
    let malas = [
        json!("texto"),
        json!([]),
        json!({ "anchoMm": 100 }),
        json!({ "altoMm": 100 }),
        json!({ "anchoMm": 5, "altoMm": 100 }),
        json!({ "anchoMm": 100, "altoMm": 5000 }),
        json!({ "anchoMm": null, "altoMm": 10 }),
        json!({ "anchoMm": "100", "altoMm": "150" }),
        json!({ "anchoMm": -100, "altoMm": 100 }),
        json!({ "impresora": 5 }),
        json!({ "impresora": "x".repeat(300) }),
        json!({ "silenciosa": "sí" }),
    ];
    for m in malas {
        assert!(normalizar_opciones(Some(&m)).is_err(), "{m}");
    }
}

#[test]
fn print_pulgadas_silencioso_sin_margenes_y_con_impresora() {
    let a = argumentos_print(&OpcionesImpresion {
        impresora: Some("Zebra".into()),
        ancho_mm: Some(100.0),
        alto_mm: Some(150.0),
        silenciosa: Some(true),
    });
    assert!(a.silenciosa && a.fondos && a.sin_margenes);
    assert_eq!(a.impresora.as_deref(), Some("Zebra"));
    let p = a.pagina.expect("tamaño");
    assert!((p.ancho - 100.0 / 25.4).abs() < 1e-9 && (p.alto - 150.0 / 25.4).abs() < 1e-9);
    let b = argumentos_print(&OpcionesImpresion::default());
    assert!(!b.silenciosa);
    assert_eq!(b.impresora, None);
    assert_eq!(b.pagina, None);
}

#[test]
fn pdf_css_manda_tamano_en_pulgadas_si_se_indica_a4_si_no() {
    let a = argumentos_pdf(Some(100.0), Some(150.0));
    assert!(a.preferir_tamano_css);
    assert!((a.pagina.ancho - 100.0 / 25.4).abs() < 1e-9);
    assert!(!a.es_a4);
    assert!(argumentos_pdf(None, None).es_a4);
    assert_eq!(argumentos_pdf(None, None).pagina, A4);
    assert!(argumentos_pdf(Some(1.0), Some(1.0)).es_a4);
}

#[test]
fn nombre_de_fichero_sin_rutas_ni_trucos_con_extension_unica() {
    let n = |s: Value| nombre_fichero_seguro(Some(&s), "pdf");
    assert_eq!(n(json!("Hoja Ana.pdf")), "Hoja Ana.pdf");
    assert_eq!(n(json!("../../etc/passwd")), "_._etc_passwd.pdf");
    assert!(!n(json!("..\\..\\Windows\\x")).contains('\\'));
    assert_eq!(n(json!("")), "documento.pdf");
    assert_eq!(n(json!(null)), "documento.pdf");
    assert_eq!(nombre_fichero_seguro(None, "pdf"), "documento.pdf");
    assert_eq!(n(json!("....")), "documento.pdf");
    assert!(largo_js(&n(json!("a".repeat(500)))) <= 104);
    let raro = n(json!("a<b>:\"c|d?*\u{0000}"));
    assert!(
        !raro.chars().any(|c| "<>:\"|?*\u{0000}".contains(c)),
        "{raro}"
    );
}

#[test]
fn impresora_instalada_comparacion_exacta() {
    let l = ["Zebra ZD220", "HP LaserJet"];
    assert!(impresora_instalada("Zebra ZD220", l));
    assert!(!impresora_instalada("zebra zd220", l));
    assert!(!impresora_instalada("Zebra", l));
}

// ── tests/pdf-nombre-sugerido.test.ts (la prueba de `nombrePdfSugerido` es de la interfaz y sigue en TS) ──
#[test]
fn el_pdf_respeta_el_tamano_pedido_etiqueta_y_cae_a_a4_sin_tamano() {
    let e = argumentos_pdf(Some(60.0), Some(40.0));
    assert!(e.preferir_tamano_css);
    assert!((e.pagina.ancho - 60.0 / 25.4).abs() < 1e-9);
    assert!(argumentos_pdf(None, None).es_a4);
}

// ── tests/etiquetas-hoja.test.ts: la línea de `argumentosPdf` del rollo de 100×150 ──
#[test]
fn rollo_100x150_pdf_en_pulgadas() {
    let pdf = argumentos_pdf(Some(100.0), Some(150.0));
    assert!((pdf.pagina.ancho - 100.0 / 25.4).abs() < 1e-9);
}
