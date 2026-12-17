//! Ayudas PURAS de impresión (port del antiguo `src/principal/impresion.ts`): conversiones y validación de lo que llega de la
//! interfaz. Sin Tauri ni WebView2: se prueban en cualquier sistema.
//!
//! Diferencia con Electron: `webContents.print` pedía el papel en micras; `ICoreWebView2PrintSettings` lo pide en
//! pulgadas, igual que `printToPDF`. `mm_a_micras` se conserva (y su prueba) por si otra pieza lo necesita.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use spd_dominio::js::trim_js;

/// Tope del HTML a imprimir (bytes UTF-8).
pub const MAX_HTML_BYTES: usize = 8 * 1024 * 1024;
const MIN_MM: f64 = 10.0;
const MAX_MM: f64 = 1000.0;

/// Opciones ya validadas (`OpcionesImpresion` del TS).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OpcionesImpresion {
    pub impresora: Option<String>,
    pub ancho_mm: Option<f64>,
    pub alto_mm: Option<f64>,
    pub silenciosa: Option<bool>,
}

/// Milímetros → micras (lo que pedía `webContents.print({ pageSize })` en Electron).
pub fn mm_a_micras(mm: f64) -> f64 {
    // `Math.round`: las mitades suben hacia +∞.
    (mm * 1000.0 + 0.5).floor()
}

/// Milímetros → pulgadas (lo que piden `ICoreWebView2PrintSettings::PageWidth/PageHeight`).
pub fn mm_a_pulgadas(mm: f64) -> f64 {
    mm / 25.4
}

fn medida_valida(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64)
        .filter(|n| n.is_finite() && (MIN_MM..=MAX_MM).contains(n))
}

/// Longitud de un texto en unidades UTF-16 (`String.length` de JS).
pub fn largo_js(s: &str) -> usize {
    s.encode_utf16().count()
}

/// `s.slice(0, n)` de JS, sin partir un carácter (si el corte cae en medio de un par sustituto, se queda antes).
pub fn recortar_js(s: &str, n: usize) -> &str {
    let mut unidades = 0;
    for (i, c) in s.char_indices() {
        unidades += c.len_utf16();
        if unidades > n {
            return &s[..i];
        }
    }
    s
}

/// Valida el HTML que llega de la interfaz: texto, no vacío y de tamaño razonable. Devuelve el motivo o `None`.
pub fn motivo_html_invalido(html: Option<&Value>) -> Option<&'static str> {
    let Some(Value::String(h)) = html else {
        return Some("El documento a imprimir no es texto.");
    };
    if trim_js(h).is_empty() {
        return Some("El documento a imprimir está vacío.");
    }
    if h.len() > MAX_HTML_BYTES {
        return Some("El documento a imprimir es demasiado grande.");
    }
    None
}

/// Normaliza y valida las opciones. Un tamaño sólo vale si vienen ancho Y alto, ambos en un rango sensato.
pub fn normalizar_opciones(o: Option<&Value>) -> Result<OpcionesImpresion, String> {
    let r = match o {
        None | Some(Value::Null) => return Ok(OpcionesImpresion::default()),
        Some(Value::Object(r)) => r,
        Some(_) => return Err("Las opciones de impresión no son válidas.".into()),
    };
    let mut salida = OpcionesImpresion::default();
    match r.get("impresora") {
        None | Some(Value::Null) => {}
        Some(Value::String(s)) if s.is_empty() => {}
        Some(Value::String(s)) if largo_js(s) <= 256 => salida.impresora = Some(s.clone()),
        Some(_) => return Err("El nombre de la impresora no es válido.".into()),
    }
    let presente = |k: &str| !matches!(r.get(k), None | Some(Value::Null));
    let (hay_ancho, hay_alto) = (presente("anchoMm"), presente("altoMm"));
    if hay_ancho != hay_alto {
        return Err("Hay que indicar el ancho y el alto del papel, o ninguno.".into());
    }
    if hay_ancho {
        match (
            medida_valida(r.get("anchoMm")),
            medida_valida(r.get("altoMm")),
        ) {
            (Some(a), Some(h)) => {
                salida.ancho_mm = Some(a);
                salida.alto_mm = Some(h);
            }
            _ => {
                return Err(format!(
                    "El tamaño del papel debe estar entre {MIN_MM} y {MAX_MM} mm."
                ))
            }
        }
    }
    // En el TS `silenciosa: null` también se rechazaba (no es `undefined` ni booleano).
    if let Some(v) = r.get("silenciosa") {
        match v {
            Value::Bool(b) => salida.silenciosa = Some(*b),
            _ => return Err("La opción «silenciosa» no es válida.".into()),
        }
    }
    Ok(salida)
}

/// Página en pulgadas (ancho, alto).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pagina {
    pub ancho: f64,
    pub alto: f64,
}

/// A4 en pulgadas (lo que Electron llamaba `pageSize: 'A4'`).
pub const A4: Pagina = Pagina {
    ancho: 210.0 / 25.4,
    alto: 297.0 / 25.4,
};

/// Argumentos de `ICoreWebView2_16::Print` (equivale a `argumentosPrint` del TS).
#[derive(Debug, Clone, PartialEq)]
pub struct ArgumentosImpresion {
    /// Sin diálogo: va directa a `impresora` (o a la predeterminada).
    pub silenciosa: bool,
    /// Imprimir los fondos (`printBackground`).
    pub fondos: bool,
    /// Márgenes a 0 (`marginType: 'none'`).
    pub sin_margenes: bool,
    /// `deviceName`: sin ella, la predeterminada del sistema.
    pub impresora: Option<String>,
    /// `pageSize`: sin tamaño, el de la impresora.
    pub pagina: Option<Pagina>,
}

pub fn argumentos_print(o: &OpcionesImpresion) -> ArgumentosImpresion {
    let pagina = match (o.ancho_mm, o.alto_mm) {
        (Some(a), Some(h)) if a != 0.0 && h != 0.0 => Some(Pagina {
            ancho: mm_a_pulgadas(a),
            alto: mm_a_pulgadas(h),
        }),
        _ => None,
    };
    ArgumentosImpresion {
        silenciosa: o.silenciosa == Some(true),
        fondos: true,
        sin_margenes: true,
        impresora: o.impresora.clone().filter(|s| !s.is_empty()),
        pagina,
    }
}

/// Argumentos de `ICoreWebView2_7::PrintToPdf` (equivale a `argumentosPdf` del TS).
#[derive(Debug, Clone, PartialEq)]
pub struct ArgumentosPdf {
    pub fondos: bool,
    /// `preferCSSPageSize`: la página que declara su `@page` manda. WebView2 no tiene este ajuste: se conserva para
    /// documentar la intención (y comprobarla en Windows).
    pub preferir_tamano_css: bool,
    pub sin_margenes: bool,
    /// Tamaño pedido, o A4.
    pub pagina: Pagina,
    /// `true` si es el A4 por defecto (no se pidió tamaño).
    pub es_a4: bool,
}

pub fn argumentos_pdf(ancho_mm: Option<f64>, alto_mm: Option<f64>) -> ArgumentosPdf {
    let valida = |v: Option<f64>| v.filter(|n| n.is_finite() && (MIN_MM..=MAX_MM).contains(n));
    let t = match (valida(ancho_mm), valida(alto_mm)) {
        (Some(a), Some(h)) => Some(Pagina {
            ancho: mm_a_pulgadas(a),
            alto: mm_a_pulgadas(h),
        }),
        _ => None,
    };
    ArgumentosPdf {
        fondos: true,
        preferir_tamano_css: true,
        sin_margenes: true,
        pagina: t.unwrap_or(A4),
        es_a4: t.is_none(),
    }
}

static RE_BARRAS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\\/]+").expect("regex"));
static RE_RAROS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}._ -]+").expect("regex"));
static RE_PUNTOS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\.{2,}").expect("regex"));
static RE_INICIO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[. ]+").expect("regex"));

/// Nombre de fichero seguro (sin rutas ni caracteres raros), con extensión. `sugerido` llega de la interfaz.
pub fn nombre_fichero_seguro(sugerido: Option<&Value>, extension: &str) -> String {
    let n = match sugerido {
        Some(Value::String(s)) => s.as_str(),
        _ => "documento",
    };
    let n = RE_BARRAS.replace_all(n, "_");
    let n = RE_RAROS.replace_all(&n, "_");
    let n = RE_PUNTOS.replace_all(&n, ".");
    let n = RE_INICIO.replace(&n, "");
    let n = recortar_js(trim_js(&n), 100).to_string();
    let fin = format!(".{extension}");
    let corte = n.len().wrapping_sub(fin.len());
    let n = if n.len() >= fin.len()
        && n.is_char_boundary(corte)
        && n[corte..].eq_ignore_ascii_case(&fin)
    {
        n[..corte].to_string()
    } else {
        n
    };
    let n = if n.is_empty() { "documento".into() } else { n };
    format!("{n}.{extension}")
}

/// ¿Está la impresora pedida entre las instaladas? (comparación exacta: no se adivina otra).
pub fn impresora_instalada<'a>(nombre: &str, lista: impl IntoIterator<Item = &'a str>) -> bool {
    lista.into_iter().any(|i| i == nombre)
}

/// Para la página oculta de impresión: sin scripts, sin red; sólo estilos propios e imágenes incrustadas.
pub const CSP_IMPRESION: &str =
    "default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:";

/// Documento que se escribe para imprimir: la CSP de impresión como `<meta>` delante de todo (en Electron iba como
/// cabecera de la sesión de impresión; un `file://` no tiene cabeceras). Si el documento empieza por `<!doctype>`,
/// la meta va detrás, para no sacar la página del modo estándar.
pub fn documento_con_csp(html: &str) -> String {
    let meta = format!("<meta http-equiv=\"Content-Security-Policy\" content=\"{CSP_IMPRESION}\">");
    let sin_espacio = html.trim_start();
    let inicio = html.len() - sin_espacio.len();
    if sin_espacio.len() >= 9 && sin_espacio.as_bytes()[..9].eq_ignore_ascii_case(b"<!doctype") {
        if let Some(fin) = sin_espacio.find('>') {
            let corte = inicio + fin + 1;
            return format!("{}{meta}{}", &html[..corte], &html[corte..]);
        }
    }
    format!("{meta}{html}")
}

#[cfg(test)]
#[path = "pruebas_impresion.rs"]
mod pruebas;
