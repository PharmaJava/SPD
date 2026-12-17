//! QR y DataMatrix en SVG, sin red (port de `src/servicios/codigos.ts`).
//!
//! Se usa para el QR de la etiqueta (enlace a la hoja A4 del SPD) y para códigos de custodia. El texto se codifica
//! TAL CUAL (sus bytes UTF-8): este módulo no interpreta nada. Límites: un texto vacío, demasiado largo o con
//! caracteres de control (salvo GS, 0x1D, que usa GS1) se rechaza con un fallo en español: nunca se genera un código
//! que no se sepa si se leerá.
//!
//! Las matrices salen de las crates `qrcode` (nivel de corrección M, como el TS) y `datamatrix` (ECC200); el SVG lo
//! escribimos aquí: un `<path>` negro sobre el `viewBox` en módulos, sin zona de silencio (igual que bwip-js por
//! defecto: el margen lo pone la etiqueta).

use serde_json::Value;

use crate::error::{ErrorSpd, ResultadoSpd};

/// Máximo de caracteres (unidades UTF-16, como `length` en JS): un QR/DataMatrix legible en una etiqueta pequeña no
/// pasa de ahí.
pub const MAX_TEXTO_CODIGO: usize = 1000;

/// Simbologías admitidas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Simbologia {
    Qrcode,
    Datamatrix,
}

fn control_no_permitido(c: char) -> bool {
    matches!(c, '\u{00}'..='\u{1c}' | '\u{1e}'..='\u{1f}' | '\u{7f}')
}

/// `generarCodigoSvg(texto, simbologia)`: acepta cualquier JSON, como el `unknown` del TS.
pub fn generar_codigo_svg(texto: &Value, simbologia: &Value) -> ResultadoSpd<String> {
    let texto = match texto {
        Value::String(s) if !s.is_empty() => s,
        _ => return Err(ErrorSpd::new("No hay texto que codificar.", "CODIGO_VACIO")),
    };
    if texto.encode_utf16().count() > MAX_TEXTO_CODIGO {
        return Err(ErrorSpd::new(
            format!(
                "El texto es demasiado largo para un código (máximo {MAX_TEXTO_CODIGO} caracteres)."
            ),
            "CODIGO_LARGO",
        ));
    }
    if texto.chars().any(control_no_permitido) {
        return Err(ErrorSpd::new(
            "El texto contiene caracteres de control no permitidos.",
            "CODIGO_CONTROL",
        ));
    }
    let simb = match simbologia {
        Value::String(s) if s == "qrcode" => Simbologia::Qrcode,
        Value::String(s) if s == "datamatrix" => Simbologia::Datamatrix,
        _ => {
            return Err(ErrorSpd::new(
                "Simbología no admitida: sólo «qrcode» o «datamatrix».",
                "CODIGO_SIMBOLOGIA",
            ))
        }
    };
    let matriz = match simb {
        Simbologia::Qrcode => matriz_qr(texto),
        Simbologia::Datamatrix => matriz_datamatrix(texto),
    }
    .map_err(|e| ErrorSpd::new(format!("No se pudo generar el código: {e}"), "CODIGO_ERROR"))?;
    let svg = svg_de(&matriz);
    if !svg.starts_with("<svg") {
        return Err(ErrorSpd::new(
            "No se pudo generar el código.",
            "CODIGO_ERROR",
        ));
    }
    Ok(svg)
}

/// Matriz de módulos: `ancho × alto`, `true` = negro, por filas.
struct Matriz {
    ancho: usize,
    alto: usize,
    negro: Vec<bool>,
}

fn matriz_qr(texto: &str) -> Result<Matriz, String> {
    let c = qrcode::QrCode::with_error_correction_level(texto.as_bytes(), qrcode::EcLevel::M)
        .map_err(|e| e.to_string())?;
    let ancho = c.width();
    let negro = c
        .to_colors()
        .into_iter()
        .map(|x| x == qrcode::Color::Dark)
        .collect();
    Ok(Matriz {
        ancho,
        alto: ancho,
        negro,
    })
}

fn matriz_datamatrix(texto: &str) -> Result<Matriz, String> {
    let c = datamatrix::DataMatrix::encode(texto.as_bytes(), datamatrix::SymbolList::default())
        .map_err(|e| format!("{e:?}"))?;
    let b = c.bitmap();
    let (ancho, alto) = (b.width(), b.height());
    let mut negro = vec![false; ancho * alto];
    for (x, y) in b.pixels() {
        negro[y * ancho + x] = true;
    }
    Ok(Matriz { ancho, alto, negro })
}

/// SVG determinista: una tira horizontal por cada racha de módulos negros de una fila.
fn svg_de(m: &Matriz) -> String {
    let mut d = String::new();
    for y in 0..m.alto {
        let mut x = 0;
        while x < m.ancho {
            if m.negro[y * m.ancho + x] {
                let inicio = x;
                while x < m.ancho && m.negro[y * m.ancho + x] {
                    x += 1;
                }
                d.push_str(&format!("M{inicio} {y}h{}v1h-{}z", x - inicio, x - inicio));
            } else {
                x += 1;
            }
        }
    }
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" version=\"1.1\" viewBox=\"0 0 {} {}\" shape-rendering=\"crispEdges\"><path fill=\"#000000\" d=\"{d}\"/></svg>",
        m.ancho, m.alto
    )
}

#[cfg(test)]
mod pruebas {
    //! Traducción de `tests/codigos.test.ts`.
    use super::*;
    use serde_json::json;

    fn gen(t: Value, s: &str) -> ResultadoSpd<String> {
        generar_codigo_svg(&t, &json!(s))
    }

    #[test]
    fn qr_devuelve_un_svg() {
        let r = gen(json!("SPD-ABC123"), "qrcode").unwrap();
        assert!(r.starts_with("<svg"));
        assert!(r.contains("</svg>"));
    }

    #[test]
    fn datamatrix_devuelve_un_svg() {
        let r = gen(json!("01084700000000011721010110ABC"), "datamatrix").unwrap();
        assert!(r.starts_with("<svg"));
    }

    #[test]
    fn es_determinista_mismo_texto_mismo_svg() {
        assert_eq!(gen(json!("hola"), "qrcode"), gen(json!("hola"), "qrcode"));
    }

    #[test]
    fn textos_distintos_dan_svg_distintos() {
        assert_ne!(
            gen(json!("hola"), "qrcode").unwrap(),
            gen(json!("adios"), "qrcode").unwrap()
        );
    }

    #[test]
    fn texto_vacio_o_no_texto_fallo() {
        for t in [json!(""), Value::Null, json!(12), json!({})] {
            let e = gen(t, "qrcode").unwrap_err();
            assert_eq!(e.codigo, "CODIGO_VACIO");
        }
    }

    #[test]
    fn texto_demasiado_largo_fallo() {
        let e = gen(json!("a".repeat(MAX_TEXTO_CODIGO + 1)), "qrcode").unwrap_err();
        assert_eq!(e.codigo, "CODIGO_LARGO");
        assert!(gen(json!("a".repeat(MAX_TEXTO_CODIGO)), "qrcode").is_ok());
    }

    #[test]
    fn caracteres_de_control_fallo_salvo_gs() {
        assert!(gen(json!("a\u{0}b"), "qrcode").is_err());
        assert!(gen(json!("a\nb"), "datamatrix").is_err());
        assert!(gen(
            json!("01084700000000011721010110ABC\u{1d}2100123"),
            "datamatrix"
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
            let e = generar_codigo_svg(&json!("x"), &s).unwrap_err();
            assert_eq!(e.codigo, "CODIGO_SIMBOLOGIA");
        }
    }

    #[test]
    fn nunca_lanza_devuelve_resultado() {
        assert!(gen(json!("x"), "qrcode").is_ok());
    }

    /// Añadida: el QR sale con el tamaño del nivel M (versión 1 = 21 módulos para un texto corto).
    #[test]
    fn qr_texto_corto_version_1() {
        let r = gen(json!("hola"), "qrcode").unwrap();
        assert!(r.contains("viewBox=\"0 0 21 21\""));
    }
}
