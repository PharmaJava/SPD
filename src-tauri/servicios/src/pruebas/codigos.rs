//! Traducción de `tests/codigos.test.ts`, más pruebas de ida y vuelta: el código generado se vuelve a leer con un
//! descodificador independiente (el QR lleva la clave de recuperación: tiene que leerse).

use serde_json::{json, Value};

use crate::codigos::*;

fn gen(t: Value, s: Value) -> crate::error::ResultadoSpd<String> {
    generar_codigo_svg(Some(&t), Some(&s))
}

/// Matriz con un margen de 4 módulos blancos, ampliada ×4 a escala de grises (para el lector de QR).
fn leer_qr(texto: &str) -> String {
    let m = matriz(texto, Simbologia::Qrcode).unwrap();
    let (margen, escala) = (4usize, 4usize);
    let lado = (m.ancho + 2 * margen) * escala;
    let mut img = rqrr::PreparedImage::prepare_from_greyscale(lado, lado, |x, y| {
        let (mx, my) = (x / escala, y / escala);
        if mx < margen || my < margen || mx >= m.ancho + margen || my >= m.alto + margen {
            return 255;
        }
        if m.oscuro[(my - margen) * m.ancho + (mx - margen)] {
            0
        } else {
            255
        }
    });
    let rejillas = img.detect_grids();
    assert_eq!(rejillas.len(), 1);
    rejillas[0].decode().unwrap().1
}

#[test]
fn qr_devuelve_un_svg() {
    let r = gen(json!("SPD-ABC123"), json!("qrcode")).unwrap();
    assert!(r.starts_with("<svg"));
    assert!(r.contains("</svg>"));
}

#[test]
fn datamatrix_devuelve_un_svg() {
    let r = gen(json!("01084700000000011721010110ABC"), json!("datamatrix")).unwrap();
    assert!(r.starts_with("<svg"));
}

#[test]
fn es_determinista_mismo_texto_mismo_svg() {
    assert_eq!(
        gen(json!("hola"), json!("qrcode")),
        gen(json!("hola"), json!("qrcode"))
    );
}

#[test]
fn textos_distintos_dan_svg_distintos() {
    assert_ne!(
        gen(json!("hola"), json!("qrcode")).unwrap(),
        gen(json!("adios"), json!("qrcode")).unwrap()
    );
}

#[test]
fn texto_vacio_o_no_texto_fallo() {
    for t in [json!(""), Value::Null, json!(12), json!({})] {
        let e = gen(t, json!("qrcode")).unwrap_err();
        assert_eq!(e.codigo, "CODIGO_VACIO");
    }
    // `undefined`: el argumento no llega.
    assert!(generar_codigo_svg(None, Some(&json!("qrcode"))).is_err());
}

#[test]
fn texto_demasiado_largo_fallo() {
    let e = gen(json!("a".repeat(MAX_TEXTO_CODIGO + 1)), json!("qrcode")).unwrap_err();
    assert_eq!(e.codigo, "CODIGO_LARGO");
    assert!(gen(json!("a".repeat(MAX_TEXTO_CODIGO)), json!("qrcode")).is_ok());
}

#[test]
fn el_largo_se_mide_en_unidades_utf16_como_en_js() {
    // 500 emojis = 1000 unidades UTF-16 (cabe); 501 = 1002 (no cabe).
    assert!(gen(json!("😀".repeat(500)), json!("qrcode")).is_ok());
    assert_eq!(
        gen(json!("😀".repeat(501)), json!("qrcode"))
            .unwrap_err()
            .codigo,
        "CODIGO_LARGO"
    );
}

#[test]
fn caracteres_de_control_fallo_salvo_gs() {
    assert!(gen(json!("a\u{0}b"), json!("qrcode")).is_err());
    assert!(gen(json!("a\nb"), json!("datamatrix")).is_err());
    assert!(gen(json!("a\u{7f}b"), json!("qrcode")).is_err());
    assert!(gen(
        json!("01084700000000011721010110ABC\u{1d}2100123"),
        json!("datamatrix")
    )
    .is_ok());
}

#[test]
fn simbologia_no_admitida_fallo() {
    for s in [
        json!("code128"),
        json!(""),
        Value::Null,
        json!(3),
        json!("QRCODE"),
    ] {
        assert_eq!(gen(json!("x"), s).unwrap_err().codigo, "CODIGO_SIMBOLOGIA");
    }
}

#[test]
fn nunca_lanza_devuelve_resultado() {
    assert!(gen(json!("x"), json!("qrcode")).is_ok());
}

#[test]
fn el_qr_se_vuelve_a_leer_igual_uri_de_la_clave_de_recuperacion() {
    let uri = "otpauth://totp/SPD:Farmacia%20de%20prueba?secret=JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP&issuer=SPD";
    assert_eq!(leer_qr(uri), uri);
    assert_eq!(leer_qr("SPD-ABC123"), "SPD-ABC123");
}

#[test]
fn el_datamatrix_se_vuelve_a_leer_igual_con_gs() {
    let t = "01084700000000011721010110ABC\u{1d}2100123";
    let m = matriz(t, Simbologia::Datamatrix).unwrap();
    assert_eq!(m.ancho, m.alto, "sólo símbolos cuadrados");
    let leido = datamatrix::DataMatrix::decode(&m.oscuro, m.ancho).unwrap();
    assert_eq!(leido, t.as_bytes());
}

#[test]
fn el_svg_dibuja_exactamente_los_modulos_oscuros() {
    let m = matriz("hola", Simbologia::Qrcode).unwrap();
    let svg = svg_de_matriz(&m);
    // Cada tramo «M x yhNv1h-Nz» cubre N módulos: la suma tiene que ser el número de módulos oscuros.
    let d = svg
        .split(" d=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let total: usize = d
        .split('M')
        .filter(|t| !t.is_empty())
        .map(|t| {
            t.split('h')
                .nth(1)
                .unwrap()
                .split('v')
                .next()
                .unwrap()
                .parse::<usize>()
                .unwrap()
        })
        .sum();
    assert_eq!(total, m.oscuro.iter().filter(|&&o| o).count());
    assert!(svg.contains(&format!("viewBox=\"0 0 {} {}\"", m.ancho, m.alto)));
    assert!(!svg.contains("<script") && !svg.contains("<text"));
}
