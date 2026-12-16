//! Seguridad de las ventanas (port de `src/principal/seguridad-ventana.ts`). La lógica es pura y se prueba sola;
//! `endurecer` la engancha al constructor de la ventana principal.
//!
//!  - CSP estricta (la de `tauri.conf.json`; ver `CSP_INTERFAZ` y sus diferencias con Electron abajo).
//!  - Navegación: la ventana sólo puede estar en la página de la interfaz. Nada de ir a otra URL ni abrir ventanas.
//!  - Enlaces: sólo https://…aemps.es / aemps.gob.es (fichas técnicas y prospectos de CIMA) y los del propio
//!    proyecto se abren en el navegador del sistema, desde Rust; cualquier otro se descarta.
//!  - Permisos (cámara, micrófono, ubicación, notificaciones, portapapeles de lectura…): todos denegados.
//!  - Descargas: denegadas.

use tauri::Url;

/// CSP de la interfaz en Electron (`CSP_INTERFAZ` del TS). La que se aplica en Tauri es la de `tauri.conf.json`;
/// una prueba compara las dos y fija sus diferencias.
pub const CSP_INTERFAZ_ELECTRON: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'; frame-src 'self'; frame-ancestors 'none'";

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

/// ¿Es `url` la propia página de la interfaz? `base` es la URL de la app (`http://tauri.localhost/` en Windows,
/// `tauri://localhost/` en el resto, o la de desarrollo). Mismo esquema, servidor y puerto, y la página de inicio
/// (`/` o `/index.html`); el #hash y la ?consulta se ignoran (la navegación interna usa hash).
pub fn es_url_interfaz(url: &str, base: &Url) -> bool {
    let Ok(u) = Url::parse(url) else { return false };
    if u.scheme() != base.scheme()
        || u.host_str() != base.host_str()
        || u.port_or_known_default() != base.port_or_known_default()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return false;
    }
    let p = u.path();
    p == base.path() || p == "/" || p == "/index.html"
}

/// Qué hacer cuando la página intenta abrir una ventana nueva (window.open, target=_blank) o salir de la app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecisionApertura {
    Denegar,
    AbrirEnNavegador(String),
}

pub fn decidir_apertura(url: &str) -> DecisionApertura {
    match url_aemps(url).or_else(|| url_proyecto(url)) {
        Some(u) => DecisionApertura::AbrirEnNavegador(u),
        None => DecisionApertura::Denegar,
    }
}

fn largo_js(s: &str) -> usize {
    s.encode_utf16().count()
}

fn analizar_https(v: &str) -> Option<Url> {
    if largo_js(v) > 600 {
        return None;
    }
    let u = Url::parse(spd_dominio::js::trim_js(v)).ok()?;
    (u.scheme() == "https" && u.username().is_empty() && u.password().is_none()).then_some(u)
}

/// `urlAemps` de `servicios/cima.ts`: https y servidor de la AEMPS. (Si el grupo `red` porta `cima.ts` con su
/// propia `url_aemps`, ésta debe pasar a usar aquélla: no puede haber dos copias.)
pub fn url_aemps(v: &str) -> Option<String> {
    let u = analizar_https(v)?;
    let h = u.host_str()?.to_ascii_lowercase();
    let ok = h == "aemps.es"
        || h.ends_with(".aemps.es")
        || h == "aemps.gob.es"
        || h.ends_with(".aemps.gob.es");
    ok.then(|| u.to_string())
}

/// Enlaces del propio proyecto: la web del autor y las releases de PharmaJava/SPD (https, sin credenciales).
pub fn url_proyecto(v: &str) -> Option<String> {
    let u = analizar_https(v)?;
    if u.port().is_some_and(|p| p != 443) {
        return None;
    }
    let h = u.host_str()?.to_ascii_lowercase();
    if h == "conveniodefarmacia.com" || h == "www.conveniodefarmacia.com" {
        return Some(u.to_string());
    }
    let p = u.path().to_ascii_lowercase();
    if h == "github.com"
        && (p == "/pharmajava/spd/releases" || p.starts_with("/pharmajava/spd/releases/"))
    {
        return Some(u.to_string());
    }
    None
}

/// Abre en el navegador del sistema lo que `decidir_apertura` permita (como `shell.openExternal`).
pub fn abrir_si_permitido(url: &str) {
    if let DecisionApertura::AbrirEnNavegador(u) = decidir_apertura(url) {
        if let Err(e) = open::that_detached(&u) {
            eprintln!("No se pudo abrir el enlace en el navegador: {e}");
        }
    }
}

/// URL base de la interfaz para esta compilación.
pub fn url_base<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Url {
    if tauri::is_dev() {
        if let Some(u) = app.config().build.dev_url.clone() {
            return u;
        }
    }
    let base = if cfg!(windows) {
        "http://tauri.localhost/"
    } else {
        "tauri://localhost/"
    };
    Url::parse(base).expect("URL base válida")
}

/// Engancha la política al constructor de la ventana principal.
pub fn endurecer<'a, R: tauri::Runtime, M: tauri::Manager<R>>(
    b: tauri::WebviewWindowBuilder<'a, R, M>,
    base: Url,
) -> tauri::WebviewWindowBuilder<'a, R, M> {
    use tauri::webview::{NewWindowResponse, PermissionResponse};
    // Como `will-navigate` de Electron: fuera de la interfaz, se cancela (sin abrir nada).
    b.on_navigation(move |u| es_url_interfaz(u.as_str(), &base))
        .on_new_window(|u, _| {
            abrir_si_permitido(u.as_str());
            NewWindowResponse::Deny
        })
        .on_permission_request(|_, _| PermissionResponse::Deny)
        .on_download(|_, _| false)
        .devtools(cfg!(debug_assertions))
        // Ctrl+P (imprimiría la interfaz), F5, Ctrl+F… del navegador: fuera en la versión instalada.
        .browser_accelerator_keys(cfg!(debug_assertions))
}

#[cfg(test)]
#[path = "pruebas_ventana.rs"]
mod pruebas;
