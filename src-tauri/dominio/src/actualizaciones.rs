//! Port del antiguo `src/dominio/actualizaciones.ts`.
//!
//! Actualizaciones del programa: lógica PURA (sin red, disco ni interfaz). A partir del JSON de las releases de
//! GitHub decide qué versión es más nueva (semver), qué fichero es el instalador y cuál la lista de sumas SHA-256,
//! qué direcciones se aceptan para descargar (sólo github.com/PharmaJava/SPD/releases/download/…) y qué se enseña en
//! «Volver a una versión anterior». Nunca se descarga ni se instala nada sin que la persona lo acepte.
//!
//! ⚠️ El TS usa `new URL()` (WHATWG). Aquí no hay crate de URL: `UrlHttps::parsear` reproduce a mano la parte del
//! analizador WHATWG que decide el resultado (esquema, credenciales, puerto, host y ruta con `.`/`..`). Donde no se
//! puede reproducir (hosts con caracteres no ASCII o etiquetas punycode `xn--`, que exigirían IDNA/UTS 46) se
//! RECHAZA: más estricto que el TS, nunca más permisivo.

use std::collections::HashMap;
use std::sync::OnceLock;

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::js::{es_espacio_js, longitud_js, trim_js};

pub const REPO_ACTUALIZACIONES: &str = "PharmaJava/SPD";
pub const URL_API_ULTIMA: &str = "https://api.github.com/repos/PharmaJava/SPD/releases/latest";
pub const URL_API_LISTA: &str = "https://api.github.com/repos/PharmaJava/SPD/releases?per_page=20";
pub const MAX_NOTAS: usize = 4000;
pub const NOMBRES_SUMAS: [&str; 2] = ["SHA256SUMS.txt", "SHA256SUMS"];

// ───────────────────────────── Versiones (semver) ─────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionSemver {
    pub mayor: u64,
    pub menor: u64,
    pub parche: u64,
    pub pre: Vec<String>,
}

fn re_version() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"^v?([0-9]{1,9})\.([0-9]{1,9})\.([0-9]{1,9})(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?(?:\+[0-9A-Za-z.-]+)?$",
        )
        .expect("regex")
    })
}

/// `None` en la entrada = el valor no es texto.
pub fn parsear_version(v: Option<&str>) -> Option<VersionSemver> {
    let v = v?;
    if longitud_js(v) > 64 {
        return None;
    }
    let m = re_version().captures(trim_js(v))?;
    let n = |i: usize| m[i].parse::<u64>().expect("dígitos");
    Some(VersionSemver {
        mayor: n(1),
        menor: n(2),
        parche: n(3),
        pre: match m.get(4) {
            Some(p) if !p.as_str().is_empty() => {
                p.as_str().split('.').map(str::to_string).collect()
            }
            _ => Vec::new(),
        },
    })
}

/// «v1.2.3» → «1.2.3» (sin metadatos de compilación). `None` si no es una versión.
pub fn normalizar_version(v: Option<&str>) -> Option<String> {
    parsear_version(v).map(|p| {
        let pre = if p.pre.is_empty() {
            String::new()
        } else {
            format!("-{}", p.pre.join("."))
        };
        format!("{}.{}.{}{}", p.mayor, p.menor, p.parche, pre)
    })
}

fn todo_cifras(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn comparar_pre(a: &[String], b: &[String]) -> i32 {
    if a.is_empty() && b.is_empty() {
        return 0;
    }
    if a.is_empty() {
        return 1; // sin sufijo > con sufijo (1.0.0 > 1.0.0-rc.1)
    }
    if b.is_empty() {
        return -1;
    }
    for i in 0..a.len().max(b.len()) {
        let (Some(x), Some(y)) = (a.get(i), b.get(i)) else {
            return if a.get(i).is_none() { -1 } else { 1 };
        };
        let (nx, ny) = (todo_cifras(x), todo_cifras(y));
        if nx && ny {
            // `Number(x) - Number(y)`: f64, como en JS (los numéricos enormes pierden precisión igual).
            let d = x.parse::<f64>().unwrap_or(f64::NAN) - y.parse::<f64>().unwrap_or(f64::NAN);
            if d != 0.0 && !d.is_nan() {
                return if d < 0.0 { -1 } else { 1 };
            }
        } else if nx {
            return -1; // los numéricos van antes que los alfanuméricos
        } else if ny {
            return 1;
        } else if x != y {
            // `x < y` de JS: por unidades UTF-16 (aquí sólo hay ASCII).
            return if x.encode_utf16().lt(y.encode_utf16()) {
                -1
            } else {
                1
            };
        }
    }
    0
}

/// -1 si a < b, 0 si iguales, 1 si a > b. `None` si alguna no es una versión válida.
pub fn comparar_versiones(a: Option<&str>, b: Option<&str>) -> Option<i32> {
    let x = parsear_version(a)?;
    let y = parsear_version(b)?;
    for (p, q) in [(x.mayor, y.mayor), (x.menor, y.menor), (x.parche, y.parche)] {
        if p != q {
            return Some(if p < q { -1 } else { 1 });
        }
    }
    Some(comparar_pre(&x.pre, &y.pre))
}

// ───────────────────────────── Direcciones permitidas ─────────────────────────────

/// Lo que el TS lee de `new URL(v)` tras comprobar que es https sin credenciales ni puerto raro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UrlHttps {
    /// En minúsculas, ASCII.
    pub hostname: String,
    /// Con los segmentos `.` y `..` ya resueltos y los caracteres codificados como WHATWG.
    pub pathname: String,
}

fn es_c0_o_espacio(c: char) -> bool {
    c <= ' '
}

/// Conjunto de codificación de ruta de WHATWG (C0, espacio, `"`, `#`, `<`, `>`, `?`, `` ` ``, `{`, `}` y no ASCII).
fn codificar_ruta(c: char, out: &mut String) {
    let codificar = c < ' '
        || c as u32 > 0x7E
        || matches!(c, ' ' | '"' | '#' | '<' | '>' | '?' | '`' | '{' | '}');
    if codificar {
        let mut b = [0u8; 4];
        for byte in c.encode_utf8(&mut b).bytes() {
            out.push_str(&format!("%{byte:02X}"));
        }
    } else {
        out.push(c);
    }
}

fn es_punto(s: &str) -> bool {
    s == "." || s.eq_ignore_ascii_case("%2e")
}

fn es_doble_punto(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    matches!(l.as_str(), ".." | ".%2e" | "%2e." | "%2e%2e")
}

fn valor_hex(b: u8) -> Option<u8> {
    (b as char).to_digit(16).map(|d| d as u8)
}

/// Descodificación por porcentaje de WHATWG (una secuencia mala se queda tal cual).
fn descodificar_porcentaje(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (valor_hex(b[i + 1]), valor_hex(b[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

/// Host de WHATWG para un esquema especial. `None` = fallo de análisis O host que no se sabe reproducir (no ASCII,
/// punycode, IPv4, IPv6): en todos esos casos el host no puede ser `github.com` ni `*.githubusercontent.com`.
fn parsear_host(entrada: &str) -> Option<String> {
    if entrada.is_empty() || entrada.starts_with('[') {
        return None;
    }
    let bytes = descodificar_porcentaje(entrada);
    if !bytes.is_ascii() {
        return None; // exigiría IDNA (UTS 46): se rechaza
    }
    let host = String::from_utf8(bytes).ok()?.to_ascii_lowercase();
    let prohibido = |c: char| {
        c <= '\u{1F}'
            || c == '\u{7F}'
            || matches!(
                c,
                ' ' | '#' | '%' | '/' | ':' | '<' | '>' | '?' | '@' | '[' | '\\' | ']' | '^' | '|'
            )
    };
    if host.is_empty() || host.chars().any(prohibido) {
        return None;
    }
    if host.split('.').any(|l| l.starts_with("xn--")) {
        return None; // punycode: exigiría validarlo como UTS 46; se rechaza
    }
    // «Termina en número» → IPv4 (o fallo): nunca es un host de GitHub.
    let mut etiquetas: Vec<&str> = host.split('.').collect();
    if etiquetas.len() > 1 && etiquetas.last() == Some(&"") {
        etiquetas.pop();
    }
    let ultima = etiquetas.last().copied().unwrap_or("");
    let es_numero = todo_cifras(ultima)
        || ((ultima.starts_with("0x") || ultima.starts_with("0X"))
            && ultima[2..].bytes().all(|b| b.is_ascii_hexdigit()));
    if es_numero {
        return None;
    }
    Some(host)
}

impl UrlHttps {
    /// `new URL(v)` restringido a lo que comprueba `urlHttps` del TS: protocolo `https:`, sin usuario ni
    /// contraseña y con el puerto por defecto. `None` si no se cumple o si no se puede analizar.
    pub fn parsear(v: &str) -> Option<UrlHttps> {
        let recortado = v.trim_matches(es_c0_o_espacio);
        let s: String = recortado
            .chars()
            .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
            .collect();
        // Esquema
        let dos_puntos = s.find(':')?;
        let esquema = &s[..dos_puntos];
        let mut cs = esquema.chars();
        let primero_ok = cs.next().is_some_and(|c| c.is_ascii_alphabetic());
        if !primero_ok || !cs.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) {
            return None;
        }
        if !esquema.eq_ignore_ascii_case("https") {
            return None;
        }
        // Esquema especial: se ignoran todas las barras (/ y \) iniciales.
        let resto = s[dos_puntos + 1..].trim_start_matches(['/', '\\']);
        let fin_autoridad = resto.find(['/', '\\', '?', '#']).unwrap_or(resto.len());
        let autoridad = &resto[..fin_autoridad];
        let tras_autoridad = &resto[fin_autoridad..];
        // Credenciales: hasta la ÚLTIMA arroba.
        let (credenciales, host_puerto) = match autoridad.rfind('@') {
            Some(p) => (Some(&autoridad[..p]), &autoridad[p + 1..]),
            None => (None, autoridad),
        };
        if let Some(cred) = credenciales {
            if host_puerto.is_empty() {
                return None;
            }
            let (usuario, clave) = match cred.find(':') {
                Some(p) => (&cred[..p], &cred[p + 1..]),
                None => (cred, ""),
            };
            if !usuario.is_empty() || !clave.is_empty() {
                return None; // `u.username || u.password`
            }
        }
        // Host y puerto (los «:» dentro de [ ] no separan).
        let mut dentro_corchetes = false;
        let mut sep: Option<usize> = None;
        for (i, c) in host_puerto.char_indices() {
            match c {
                '[' => dentro_corchetes = true,
                ']' => dentro_corchetes = false,
                ':' if !dentro_corchetes => {
                    sep = Some(i);
                    break;
                }
                _ => {}
            }
        }
        let (host_txt, puerto_txt) = match sep {
            Some(p) => (&host_puerto[..p], Some(&host_puerto[p + 1..])),
            None => (host_puerto, None),
        };
        if host_txt.is_empty() {
            return None;
        }
        if let Some(pt) = puerto_txt {
            if !pt.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            if !pt.is_empty() {
                let num: u64 = pt.trim_start_matches('0').parse().unwrap_or(0);
                if pt.trim_start_matches('0').len() > 5 || num > 65535 {
                    return None;
                }
                // 443 es el puerto por defecto: `u.port` queda vacío. Cualquier otro se rechaza.
                if num != 443 {
                    return None;
                }
            }
        }
        let hostname = parsear_host(host_txt)?;
        // Ruta: hasta «?» o «#».
        let fin_ruta = tras_autoridad
            .find(['?', '#'])
            .unwrap_or(tras_autoridad.len());
        let mut ruta_cruda = &tras_autoridad[..fin_ruta];
        if ruta_cruda.starts_with(['/', '\\']) {
            ruta_cruda = &ruta_cruda[1..];
        }
        let mut segmentos: Vec<String> = Vec::new();
        let mut buffer = String::new();
        let mut it = ruta_cruda.chars().peekable();
        loop {
            let c = it.next();
            let es_barra = matches!(c, Some('/') | Some('\\'));
            if c.is_none() || es_barra {
                if es_doble_punto(&buffer) {
                    segmentos.pop();
                    if !es_barra {
                        segmentos.push(String::new());
                    }
                } else if es_punto(&buffer) {
                    if !es_barra {
                        segmentos.push(String::new());
                    }
                } else {
                    segmentos.push(std::mem::take(&mut buffer));
                }
                buffer.clear();
                if c.is_none() {
                    break;
                }
            } else if let Some(ch) = c {
                codificar_ruta(ch, &mut buffer);
            }
        }
        let pathname: String = segmentos.iter().map(|s| format!("/{s}")).collect();
        Some(UrlHttps { hostname, pathname })
    }
}

/// Longitud máxima de la dirección de un fichero de la release (es corta: etiqueta y nombre).
const MAX_URL_DESCARGA: usize = 600;

/// Longitud máxima de un salto. GitHub reenvía a `release-assets.githubusercontent.com` con la firma en la propia
/// dirección: medidas en diciembre de 2026, 908-914 caracteres. Con el tope de 600 se rechazaba el servidor bueno.
const MAX_URL_REDIRECCION: usize = 4096;

fn url_https(v: Option<&str>, max: usize) -> Option<UrlHttps> {
    let v = v?;
    if longitud_js(v) > max {
        return None;
    }
    UrlHttps::parsear(v)
}

/// Descarga de un fichero de la release: SÓLO https://github.com/PharmaJava/SPD/releases/download/<etiqueta>/<fichero>.
/// `None` en la entrada = el valor no es texto.
pub fn es_url_descarga_permitida(url: Option<&str>) -> bool {
    let Some(u) = url_https(url, MAX_URL_DESCARGA) else {
        return false;
    };
    if u.hostname != "github.com" {
        return false;
    }
    let partes: Vec<&str> = u.pathname.split('/').collect();
    if partes.len() != 7 {
        return false;
    }
    if format!("{}/{}", partes[1], partes[2]).to_lowercase() != REPO_ACTUALIZACIONES.to_lowercase()
        || partes[3] != "releases"
        || partes[4] != "download"
    {
        return false;
    }
    !partes[5].is_empty()
        && !partes[6].is_empty()
        && !partes.iter().any(|p| *p == ".." || *p == ".")
}

/// Saltos de redirección que se aceptan al descargar (GitHub reenvía a su almacén de ficheros). Siempre https.
pub fn es_url_redireccion_permitida(url: Option<&str>) -> bool {
    let Some(u) = url_https(url, MAX_URL_REDIRECCION) else {
        return false;
    };
    let h = u.hostname;
    h == "github.com" || h == "githubusercontent.com" || h.ends_with(".githubusercontent.com")
}

/// `encodeURIComponent` de JavaScript.
fn encode_uri_component(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric()
            || matches!(c, '-' | '_' | '.' | '!' | '~' | '*' | '\'' | '(' | ')')
        {
            out.push(c);
        } else {
            let mut b = [0u8; 4];
            for byte in c.encode_utf8(&mut b).bytes() {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    out
}

/// `decodeURIComponent` de JavaScript. `Err("URI malformed")` donde JS lanza `URIError`.
fn decode_uri_component(s: &str) -> Result<String, String> {
    const ERROR: &str = "URI malformed";
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    let leer = |i: usize| -> Result<u8, String> {
        if i + 2 >= b.len() {
            return Err(ERROR.to_string());
        }
        match (valor_hex(b[i + 1]), valor_hex(b[i + 2])) {
            (Some(h), Some(l)) => Ok(h * 16 + l),
            _ => Err(ERROR.to_string()),
        }
    };
    while i < b.len() {
        if b[i] != b'%' {
            out.push(b[i]);
            i += 1;
            continue;
        }
        let primero = leer(i)?;
        i += 3;
        if primero < 0x80 {
            out.push(primero);
            continue;
        }
        let n = primero.leading_ones() as usize;
        if n == 1 || n > 4 {
            return Err(ERROR.to_string());
        }
        let mut seq = vec![primero];
        for _ in 1..n {
            if i >= b.len() || b[i] != b'%' {
                return Err(ERROR.to_string());
            }
            let x = leer(i)?;
            if x & 0xC0 != 0x80 {
                return Err(ERROR.to_string());
            }
            seq.push(x);
            i += 3;
        }
        // Sin formas largas, sin sustitutos y ≤ U+10FFFF: lo mismo que exige la especificación.
        std::str::from_utf8(&seq).map_err(|_| ERROR.to_string())?;
        out.extend_from_slice(&seq);
    }
    String::from_utf8(out).map_err(|_| ERROR.to_string())
}

/// Página pública de la release (se construye con la etiqueta; no se fía del enlace que traiga el JSON).
pub fn url_pagina_release(etiqueta: &str) -> String {
    format!(
        "https://github.com/{REPO_ACTUALIZACIONES}/releases/tag/{}",
        encode_uri_component(etiqueta)
    )
}

// ───────────────────────────── Fechas (Date.parse / toISOString) ─────────────────────────────

/// `Date.parse(s)` → `toISOString()`, sólo para el formato ISO de ECMAScript (el que manda GitHub y el que se
/// guarda en las preferencias). `None` = NaN. Diferencias con V8, a propósito:
///  · una fecha-hora SIN zona se toma como UTC (V8 usa la hora local del equipo; el dominio no lee el reloj ni la
///    zona);
///  · los formatos no ISO que V8 acepta por heurística («October 1, 2026») dan `None`.
fn fecha_iso_js(s: &str) -> Option<String> {
    static R: OnceLock<Regex> = OnceLock::new();
    let re = R.get_or_init(|| {
        Regex::new(
            r"^([+-][0-9]{6}|[0-9]{4})(?:-([0-9]{2})(?:-([0-9]{2}))?)?(?:T([0-9]{2}):([0-9]{2})(?::([0-9]{2})(?:\.([0-9]+))?)?(Z|[+-][0-9]{2}:[0-9]{2})?)?$",
        )
        .expect("regex")
    });
    let m = re.captures(s)?;
    let anio_txt = &m[1];
    if anio_txt == "-000000" {
        return None;
    }
    let anio: i32 = anio_txt.parse().ok()?;
    let num = |i: usize, defecto: u32| {
        m.get(i)
            .map_or(Some(defecto), |x| x.as_str().parse::<u32>().ok())
    };
    let mes = num(2, 1)?;
    let dia = num(3, 1)?;
    if !(1..=12).contains(&mes) || !(1..=31).contains(&dia) {
        return None;
    }
    let hora = num(4, 0)?;
    let minuto = num(5, 0)?;
    let segundo = num(6, 0)?;
    let ms: i64 = match m.get(7) {
        Some(f) => {
            let tres: String = f.as_str().chars().chain("00".chars()).take(3).collect();
            tres.parse().ok()?
        }
        None => 0,
    };
    if minuto > 59
        || segundo > 59
        || hora > 24
        || (hora == 24 && (minuto != 0 || segundo != 0 || ms != 0))
    {
        return None;
    }
    let desfase_min: i64 = match m.get(8).map(|x| x.as_str()) {
        None | Some("Z") => 0,
        Some(z) => {
            let h: i64 = z[1..3].parse().ok()?;
            let mi: i64 = z[4..6].parse().ok()?;
            if h > 23 || mi > 59 {
                return None;
            }
            let signo = if z.starts_with('-') { -1 } else { 1 };
            signo * (h * 60 + mi)
        }
    };
    // El día se suma desde el 1 del mes: V8 admite «2026-02-30» y lo lleva al 2 de marzo.
    let base = NaiveDate::from_ymd_opt(anio, mes, 1)?;
    let fecha = base.checked_add_signed(Duration::days(i64::from(dia) - 1))?;
    let instante = NaiveDateTime::new(fecha, NaiveTime::MIN)
        .checked_add_signed(Duration::hours(i64::from(hora)))?
        .checked_add_signed(Duration::minutes(i64::from(minuto) - desfase_min))?
        .checked_add_signed(Duration::seconds(i64::from(segundo)))?
        .checked_add_signed(Duration::milliseconds(ms))?;
    let t = instante.and_utc();
    // Límite de Date: ±8.64e15 ms.
    if t.timestamp_millis().abs() > 8_640_000_000_000_000 {
        return None;
    }
    Some(to_iso_string(t))
}

fn to_iso_string(t: DateTime<Utc>) -> String {
    use chrono::{Datelike, Timelike};
    let y = t.year();
    let anio = if (0..=9999).contains(&y) {
        format!("{y:04}")
    } else if y < 0 {
        format!("-{:06}", -y)
    } else {
        format!("+{y:06}")
    };
    format!(
        "{anio}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        t.month(),
        t.day(),
        t.hour(),
        t.minute(),
        t.second(),
        t.timestamp_subsec_millis()
    )
}

// ───────────────────────────── Releases ─────────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetRelease {
    pub nombre: String,
    pub url: String,
    pub tamano: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleasePublicada {
    pub etiqueta: String,
    pub version: String,
    pub nombre: String,
    pub notas: String,
    pub publicada_en: Option<String>,
    pub prerelease: bool,
    pub url_pagina: String,
    pub assets: Vec<AssetRelease>,
}

fn re_nombre_asset() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^[A-Za-z0-9._()+-]{1,200}$").expect("regex"))
}

fn re_etiqueta() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^[A-Za-z0-9._+-]{1,64}$").expect("regex"))
}

/// Texto plano seguro: sin caracteres de control (salvo salto de línea y tabulador) y recortado a `max` unidades
/// UTF-16. Si el corte cae en medio de un par sustituto, la mitad suelta sale como U+FFFD (JS la conservaría).
fn texto_seguro(v: Option<&Value>, max: usize) -> String {
    let Some(Value::String(s)) = v else {
        return String::new();
    };
    let limpio: String = s
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .chars()
        .filter(|&c| !(c <= '\u{08}' || ('\u{0B}'..='\u{1F}').contains(&c) || c == '\u{7F}'))
        .collect();
    let u: Vec<u16> = limpio.encode_utf16().collect();
    if u.len() > max {
        let cortado = String::from_utf16_lossy(&u[..max - 1]);
        format!("{}…", cortado.trim_end_matches(es_espacio_js))
    } else {
        limpio
    }
}

/// JSON de una release de GitHub → datos validados, o `Ok(None)` (borrador, etiqueta rara, sin versión…).
/// `Err("URI malformed")` donde el TS lanza `URIError` (`decodeURIComponent` de una dirección con `%` mal formado).
pub fn interpretar_release(json: &Value) -> Result<Option<ReleasePublicada>, String> {
    let Value::Object(r) = json else {
        return Ok(None);
    };
    if r.get("draft") == Some(&Value::Bool(true)) {
        return Ok(None);
    }
    let etiqueta = match r.get("tag_name") {
        Some(Value::String(s)) => s.clone(),
        _ => String::new(),
    };
    if !re_etiqueta().is_match(&etiqueta) {
        return Ok(None);
    }
    let Some(version) = normalizar_version(Some(&etiqueta)) else {
        return Ok(None);
    };
    let mut assets = Vec::new();
    if let Some(Value::Array(lista)) = r.get("assets") {
        for a in lista {
            let Value::Object(x) = a else {
                continue;
            };
            let nombre = match x.get("name") {
                Some(Value::String(s)) => s.clone(),
                _ => String::new(),
            };
            let url = match x.get("browser_download_url") {
                Some(Value::String(s)) => s.clone(),
                _ => String::new(),
            };
            if !re_nombre_asset().is_match(&nombre) || !es_url_descarga_permitida(Some(&url)) {
                continue;
            }
            // La dirección tiene que ser la de ESTA etiqueta y ESTE fichero (no un fichero de otra release).
            let ruta = UrlHttps::parsear(&url)
                .map(|u| u.pathname)
                .unwrap_or_default();
            let partes: Vec<&str> = ruta.split('/').collect();
            if decode_uri_component(partes[5])? != etiqueta
                || decode_uri_component(partes[6])? != nombre
            {
                continue;
            }
            let tamano = match x.get("size") {
                Some(Value::Number(n)) => n
                    .as_f64()
                    .filter(|t| t.is_finite() && *t >= 0.0)
                    .unwrap_or(0.0),
                _ => 0.0,
            };
            assets.push(AssetRelease {
                nombre,
                url,
                tamano,
            });
        }
    }
    let fecha = match r.get("published_at") {
        Some(Value::String(s)) => fecha_iso_js(s),
        _ => None,
    };
    let nombre = {
        let n = texto_seguro(r.get("name"), 120);
        if n.is_empty() {
            format!("SPD {version}")
        } else {
            n
        }
    };
    Ok(Some(ReleasePublicada {
        url_pagina: url_pagina_release(&etiqueta),
        etiqueta,
        version,
        nombre,
        notas: texto_seguro(r.get("body"), MAX_NOTAS),
        publicada_en: fecha,
        prerelease: r.get("prerelease") == Some(&Value::Bool(true)),
        assets,
    }))
}

/// El instalador NSIS de ESA versión: `SPD-<versión>-x64-setup.exe` (no el portable), sin distinguir mayúsculas.
///
/// DIFERENCIA con la 1.x (Electron), que buscaba `SPD-<versión>-win-x64.exe` (`src/dominio/actualizaciones.ts`, que
/// NO se toca): la 2.0 (Tauri) no importa los datos de la 1.x (otro formato y otra carpeta). Si el instalador de la
/// 2.0 se llamara como los de la 1.x, una 1.x instalada se actualizaría sola a un programa que abriría VACÍO. Con el
/// nombre nuevo, una 1.x ve las releases 2.x como «sin instalador» y no instala nada; el paso a la 2.0 es manual.
pub fn elegir_instalador(rel: &ReleasePublicada) -> Option<&AssetRelease> {
    let esperado = format!("SPD-{}-x64-setup.exe", rel.version).to_lowercase();
    rel.assets
        .iter()
        .find(|a| a.nombre.to_lowercase() == esperado)
}

/// El fichero de sumas SHA-256 de la release.
pub fn elegir_sumas(rel: &ReleasePublicada) -> Option<&AssetRelease> {
    NOMBRES_SUMAS.iter().find_map(|n| {
        rel.assets
            .iter()
            .find(|x| x.nombre.to_lowercase() == n.to_lowercase())
    })
}

// ───────────────────────────── Sumas SHA-256 ─────────────────────────────

/// El `Map<string, string>` del TS: conserva el orden de inserción (lo usa `suma_de` al buscar sin mayúsculas).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MapaSumas(Vec<(String, String)>);

impl MapaSumas {
    pub fn get(&self, nombre: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(k, _)| k == nombre)
            .map(|(_, v)| v.as_str())
    }
    pub fn has(&self, nombre: &str) -> bool {
        self.get(nombre).is_some()
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }
    /// `Map.set`: si ya existe, cambia el valor y conserva su sitio.
    pub fn set(&mut self, nombre: &str, hash: &str) {
        match self.0.iter_mut().find(|(k, _)| k == nombre) {
            Some(e) => e.1 = hash.to_string(),
            None => self.0.push((nombre.to_string(), hash.to_string())),
        }
    }
    pub fn delete(&mut self, nombre: &str) {
        self.0.retain(|(k, _)| k != nombre);
    }
}

/// Una línea ya recortada de `SHA256SUMS`: `/^([0-9a-fA-F]{64})[ \t]+\*?(\S.*?)\s*$/` (sin retroceso).
fn linea_suma(linea: &str) -> Option<(String, String)> {
    let b = linea.as_bytes();
    if b.len() < 65 || !b[..64].iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let hash = &linea[..64];
    let resto = &linea[64..];
    let tras_espacios = resto.trim_start_matches([' ', '\t']);
    if tras_espacios.len() == resto.len() {
        return None; // falta el separador
    }
    // `(\S.*?)\s*$`: empieza por algo que no es espacio y `.` no cruza fines de línea; los espacios finales no
    // forman parte del nombre.
    let valido = |n: &str| -> Option<String> {
        let primero = n.chars().next()?;
        if es_espacio_js(primero) {
            return None;
        }
        let nombre = n.trim_end_matches(es_espacio_js);
        if nombre
            .chars()
            .any(|c| matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}'))
        {
            return None;
        }
        Some(nombre.to_string())
    };
    let nombre = tras_espacios
        .strip_prefix('*')
        .and_then(valido)
        .or_else(|| valido(tras_espacios))?;
    Some((hash.to_lowercase(), nombre))
}

/// `SHA256SUMS.txt` → mapa nombre → hash (minúsculas). Acepta «hash  nombre» y «hash *nombre», BOM y CRLF.
/// Si un mismo nombre aparece con dos hashes distintos, se descarta (ambiguo: mejor no instalar que adivinar).
pub fn parsear_sumas(texto: &str) -> MapaSumas {
    let mut r = MapaSumas::default();
    let mut ambiguos: Vec<String> = Vec::new();
    let sin_bom = texto.strip_prefix('\u{FEFF}').unwrap_or(texto);
    for linea in sin_bom.split('\n') {
        let linea = linea.strip_suffix('\r').unwrap_or(linea);
        let Some((hash, nombre)) = linea_suma(trim_js(linea)) else {
            continue;
        };
        if let Some(previo) = r.get(&nombre) {
            if previo != hash && !ambiguos.contains(&nombre) {
                ambiguos.push(nombre.clone());
            }
        }
        r.set(&nombre, &hash);
    }
    for n in &ambiguos {
        r.delete(n);
    }
    r
}

pub fn suma_de(sumas: &MapaSumas, nombre: &str) -> Option<String> {
    if let Some(d) = sumas.get(nombre) {
        if !d.is_empty() {
            return Some(d.to_string());
        }
    }
    let n = nombre.to_lowercase();
    sumas
        .iter()
        .find(|(k, _)| k.to_lowercase() == n)
        .map(|(_, v)| v.to_string())
}

pub fn coincide_suma(esperada: Option<&str>, calculada: &str) -> bool {
    match esperada {
        Some(e) if !e.is_empty() => {
            e.len() == 64
                && e.bytes().all(|b| b.is_ascii_hexdigit())
                && e.to_lowercase() == calculada.to_lowercase()
        }
        _ => false,
    }
}

// ───────────────────────────── Decisión ─────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EstadoBusqueda {
    AlDia,
    Disponible,
    Ignorada,
    SinInstalador,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionActualizacion {
    pub estado: EstadoBusqueda,
    pub version: Option<String>,
    pub release: Option<ReleasePublicada>,
    pub instalador: Option<AssetRelease>,
    pub sumas: Option<AssetRelease>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpcionesDecision {
    pub actual: String,
    pub release: Option<ReleasePublicada>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_ignorada: Option<String>,
    pub manual: bool,
}

/// ¿Hay una versión nueva que ofrecer?
///  - Las pre-versiones nunca se ofrecen.
///  - «No volver a avisar de esta versión» sólo calla el aviso AUTOMÁTICO (`manual` = la persona pulsó «Buscar»).
///  - Si la release aún no tiene instalador o sumas, no se ofrece: sin sumas no se instala.
pub fn decidir_actualizacion(op: &OpcionesDecision) -> DecisionActualizacion {
    let nada = DecisionActualizacion {
        estado: EstadoBusqueda::AlDia,
        version: None,
        release: None,
        instalador: None,
        sumas: None,
    };
    let Some(rel) = &op.release else {
        return nada;
    };
    if rel.prerelease {
        return nada;
    }
    match comparar_versiones(Some(&rel.version), Some(&op.actual)) {
        Some(c) if c > 0 => {}
        _ => return nada,
    }
    let instalador = elegir_instalador(rel).cloned();
    let sumas = elegir_sumas(rel).cloned();
    let estado = if instalador.is_none() || sumas.is_none() {
        EstadoBusqueda::SinInstalador
    } else if !op.manual
        && op
            .version_ignorada
            .as_deref()
            .is_some_and(|v| !v.is_empty())
        && comparar_versiones(op.version_ignorada.as_deref(), Some(&rel.version)) == Some(0)
    {
        EstadoBusqueda::Ignorada
    } else {
        EstadoBusqueda::Disponible
    };
    DecisionActualizacion {
        estado,
        version: Some(rel.version.clone()),
        release: Some(rel.clone()),
        instalador,
        sumas,
    }
}

// ───────────────────────────── Preferencias ─────────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreferenciasActualizacion {
    pub comprobar_al_arrancar: bool,
    pub version_ignorada: Option<String>,
    pub ultima_comprobacion: Option<String>,
}

pub const PREFERENCIAS_POR_DEFECTO: PreferenciasActualizacion = PreferenciasActualizacion {
    comprobar_al_arrancar: true,
    version_ignorada: None,
    ultima_comprobacion: None,
};

/// Lo que haya en el fichero de preferencias → preferencias válidas (lo que no cuadre, al valor por defecto).
pub fn normalizar_preferencias(raw: &Value) -> PreferenciasActualizacion {
    let vacio = serde_json::Map::new();
    let r = match raw {
        Value::Object(o) => o,
        _ => &vacio,
    };
    PreferenciasActualizacion {
        comprobar_al_arrancar: match r.get("comprobarAlArrancar") {
            Some(Value::Bool(b)) => *b,
            _ => true,
        },
        version_ignorada: normalizar_version(r.get("versionIgnorada").and_then(Value::as_str)),
        ultima_comprobacion: r
            .get("ultimaComprobacion")
            .and_then(Value::as_str)
            .and_then(fecha_iso_js),
    }
}

// ───────────────────────────── Volver a una versión anterior ─────────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstaladorPublicado {
    pub nombre: String,
    pub url: String,
    pub tamano: f64,
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionPublicada {
    pub version: String,
    pub etiqueta: String,
    pub fecha: Option<String>,
    pub url_pagina: String,
    pub es_actual: bool,
    pub es_anterior: bool,
    pub instalador: Option<InstaladorPublicado>,
}

/// Lista de versiones publicadas (más nueva primero), sin pre-versiones ni repetidas, con el instalador y su suma
/// SHA-256 si se pudo leer (sin ella, `sha256` queda en `None`: «no disponible»).
pub fn listar_versiones_publicadas(
    releases: &[ReleasePublicada],
    actual: &str,
    sumas_por_etiqueta: &HashMap<String, MapaSumas>,
) -> Vec<VersionPublicada> {
    let vacio = MapaSumas::default();
    let mut vistas: Vec<&str> = Vec::new();
    let mut salida: Vec<VersionPublicada> = Vec::new();
    for rel in releases {
        if rel.prerelease || vistas.contains(&rel.version.as_str()) {
            continue;
        }
        vistas.push(&rel.version);
        let cmp = comparar_versiones(Some(&rel.version), Some(actual));
        salida.push(VersionPublicada {
            version: rel.version.clone(),
            etiqueta: rel.etiqueta.clone(),
            fecha: rel.publicada_en.clone(),
            url_pagina: rel.url_pagina.clone(),
            es_actual: cmp == Some(0),
            es_anterior: cmp == Some(-1),
            instalador: elegir_instalador(rel).map(|i| InstaladorPublicado {
                nombre: i.nombre.clone(),
                url: i.url.clone(),
                tamano: i.tamano,
                sha256: suma_de(
                    sumas_por_etiqueta.get(&rel.etiqueta).unwrap_or(&vacio),
                    &i.nombre,
                ),
            }),
        });
    }
    salida.sort_by(|a, b| {
        let c = comparar_versiones(Some(&b.version), Some(&a.version)).unwrap_or(0);
        c.cmp(&0)
    });
    salida
}
