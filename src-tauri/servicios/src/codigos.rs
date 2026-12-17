//! QR y DataMatrix en SVG, sin red (port de `src/servicios/codigos.ts`, que usaba bwip-js).
//!
//! Se usa para el QR de la clave de recuperación (URI `otpauth://`) y para códigos de custodia. El texto se
//! codifica TAL CUAL: este módulo no interpreta nada. Un texto vacío, demasiado largo o con caracteres de control
//! (salvo GS, 0x1D, que usa GS1) se rechaza con un fallo en español: nunca se genera un código que no se sepa si se
//! leerá.
//!
//! Las crates (`qrcode`, `datamatrix`) sólo calculan la matriz de módulos; el SVG lo escribe [`svg_de_matriz`]:
//! un único `<path>` sin texto ni scripts, sin margen (como bwip-js) y escalable con `viewBox`.

use serde_json::Value;

use crate::error::{ErrorSpd, ResultadoSpd};

/// Máximo de caracteres (unidades UTF-16, como `length` en JS): un código legible en una etiqueta pequeña no pasa de ahí.
pub const MAX_TEXTO_CODIGO: usize = 1000;

/// Simbologías admitidas (`'qrcode' | 'datamatrix'`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Simbologia {
    Qrcode,
    Datamatrix,
}

impl Simbologia {
    pub fn desde_str(s: &str) -> Option<Simbologia> {
        match s {
            "qrcode" => Some(Simbologia::Qrcode),
            "datamatrix" => Some(Simbologia::Datamatrix),
            _ => None,
        }
    }
}

/// `[\u0000-\u001c\u001e-\u001f\u007f]`: control no permitido (GS, 0x1D, sí).
fn control_no_permitido(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{1c}' | '\u{1e}'..='\u{1f}' | '\u{7f}')
}

/// Matriz de módulos: `oscuro[y * ancho + x]`.
pub struct Matriz {
    pub ancho: usize,
    pub alto: usize,
    pub oscuro: Vec<bool>,
}

fn error_codigo(detalle: impl std::fmt::Display) -> ErrorSpd {
    ErrorSpd::new(
        format!("No se pudo generar el código: {detalle}"),
        "CODIGO_ERROR",
    )
}

/// Comprueba el texto y la simbología con los mismos mensajes y códigos que el TS.
fn validar(
    texto: Option<&Value>,
    simbologia: Option<&Value>,
) -> ResultadoSpd<(String, Simbologia)> {
    let texto = match texto {
        Some(Value::String(t)) if !t.is_empty() => t.clone(),
        _ => return Err(ErrorSpd::new("No hay texto que codificar.", "CODIGO_VACIO")),
    };
    if texto.encode_utf16().count() > MAX_TEXTO_CODIGO {
        return Err(ErrorSpd::new(
            format!("El texto es demasiado largo para un código (máximo {MAX_TEXTO_CODIGO} caracteres)."),
            "CODIGO_LARGO",
        ));
    }
    if texto.chars().any(control_no_permitido) {
        return Err(ErrorSpd::new(
            "El texto contiene caracteres de control no permitidos.",
            "CODIGO_CONTROL",
        ));
    }
    let Some(s) = simbologia
        .and_then(Value::as_str)
        .and_then(Simbologia::desde_str)
    else {
        return Err(ErrorSpd::new(
            "Simbología no admitida: sólo «qrcode» o «datamatrix».",
            "CODIGO_SIMBOLOGIA",
        ));
    };
    Ok((texto, s))
}

/// Matriz del código, con los bytes UTF-8 del texto tal cual y sin ECI (como bwip-js; en ASCII son idénticos).
/// QR: corrección de errores M (como el TS). DataMatrix ECC200 sólo con símbolos cuadrados (el `format: 'square'`
/// por defecto de bwip-js). `encode_str` de la crate NO sirve: añade un ECI incluso a un texto ASCII.
pub fn matriz(texto: &str, s: Simbologia) -> ResultadoSpd<Matriz> {
    match s {
        Simbologia::Qrcode => {
            let q =
                qrcode::QrCode::with_error_correction_level(texto.as_bytes(), qrcode::EcLevel::M)
                    .map_err(error_codigo)?;
            let ancho = q.width();
            let oscuro = q
                .to_colors()
                .into_iter()
                .map(|c| c == qrcode::Color::Dark)
                .collect();
            Ok(Matriz {
                ancho,
                alto: ancho,
                oscuro,
            })
        }
        Simbologia::Datamatrix => {
            let d = datamatrix::DataMatrix::encode(
                texto.as_bytes(),
                datamatrix::SymbolList::default().enforce_square(),
            )
            .map_err(|e| error_codigo(format!("{e:?}")))?;
            let b = d.bitmap();
            let (ancho, alto) = (b.width(), b.height());
            let mut oscuro = vec![false; ancho * alto];
            for (x, y) in b.pixels() {
                oscuro[y * ancho + x] = true;
            }
            Ok(Matriz {
                ancho,
                alto,
                oscuro,
            })
        }
    }
}

/// SVG de la matriz: un módulo = una unidad del `viewBox`; las filas se escriben como tramos horizontales.
pub fn svg_de_matriz(m: &Matriz) -> String {
    let mut d = String::new();
    for y in 0..m.alto {
        let mut x = 0;
        while x < m.ancho {
            if m.oscuro[y * m.ancho + x] {
                let inicio = x;
                while x < m.ancho && m.oscuro[y * m.ancho + x] {
                    x += 1;
                }
                d.push_str(&format!("M{inicio} {y}h{}v1h-{}z", x - inicio, x - inicio));
            } else {
                x += 1;
            }
        }
    }
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" width=\"{w}\" height=\"{h}\" shape-rendering=\"crispEdges\"><path fill=\"#000000\" d=\"{d}\"/></svg>",
        w = m.ancho,
        h = m.alto
    )
}

/// `generarCodigoSvg(texto, simbologia)`: recibe los argumentos tal como llegan (`unknown` en el TS).
pub fn generar_codigo_svg(
    texto: Option<&Value>,
    simbologia: Option<&Value>,
) -> ResultadoSpd<String> {
    let (texto, s) = validar(texto, simbologia)?;
    let svg = svg_de_matriz(&matriz(&texto, s)?);
    if !svg.starts_with("<svg") {
        return Err(ErrorSpd::new(
            "No se pudo generar el código.",
            "CODIGO_ERROR",
        ));
    }
    Ok(svg)
}
