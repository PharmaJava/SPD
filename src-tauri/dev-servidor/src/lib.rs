//! Servidor de DESARROLLO del contrato (`src/servicios/api.ts`) por HTTP, sobre el backend de Rust.
//!
//! Port del antiguo `scripts/dev-servidor.mjs` con EXACTAMENTE el mismo protocolo, pero cada método llega a
//! [`spd_lib::comandos::invocar_en`], el mismo despacho que el comando `invocar` de Tauri: no hay una segunda lógica.
//! Lo usan las pantallas Svelte con `npm run dev:interfaz` (Vite proxifica `/api` → aquí) y los recorridos con Chromium.
//! En el programa instalado NO existe: es otro crate del workspace y nada de `spd` depende de él.
//!
//! Protocolo: `POST /api/<metodo>` con cuerpo JSON `{"args":[...]}` → el `Resultado` JSON del método.
//!  - Un método fuera del contrato → 404. Cuerpo mal formado → 400. Tipo de contenido que no sea JSON → 415.
//!    Otro verbo → 405. Cuerpo de más de 8 MiB → 413.
//!  - Sólo escucha en 127.0.0.1 y sólo acepta `Host`/`Origin` locales (protege del «DNS rebinding» y de páginas
//!    web ajenas). CORS únicamente para `http://127.0.0.1:5173` y `http://localhost:5173` (Vite).
//!  - `GET /salud` → `{ servidor, modulos, rutaDatos }`.
//!
//! Sin Tauri no hay ventana: el grupo de escritorio (impresoras, imprimir, PDF, diálogo de carpeta, portapapeles) y
//! el actualizador responden `NO_IMPLEMENTADO`, igual que el backend antes de que `lib.rs` les ponga su adaptador.
//! CIMA sí se consulta (sólo sale el código nacional), con el mismo cliente HTTP que el programa.
//!
//! ⚠️ Es una herramienta de desarrollo: sin autenticación propia más allá de la sesión del programa. NO exponer a la red.

use std::io::Read;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{json, Value};
use spd_lib::comandos::invocar_en;
use spd_lib::estado::EstadoApp;
use spd_lib::metodos::es_metodo;
use spd_servicios::contrato::{fallo, ok};

pub const PUERTO_POR_DEFECTO: u16 = 5174;
pub const ORIGENES_PERMITIDOS: [&str; 2] = ["http://127.0.0.1:5173", "http://localhost:5173"];
pub const MAX_CUERPO: usize = 8 * 1024 * 1024;

/// Lo que no funciona sin Tauri (va en `/salud` y se avisa al arrancar).
pub const SIN_TAURI_ESCRITORIO: &str =
    "Sin Tauri: listarImpresoras, imprimirHtml, exportarPdf, elegirCarpeta, copiarAlPortapapeles y guardarCsv responden NO_IMPLEMENTADO.";
pub const SIN_TAURI_ACTUALIZADOR: &str =
    "Sin Tauri: estadoActualizaciones, guardarPreferenciasActualizaciones, buscarActualizaciones y listarVersiones responden NO_IMPLEMENTADO.";

/// Versión del programa: la de `tauri.conf.json` (una sola fuente).
pub fn version_programa() -> String {
    let conf: Value =
        serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap_or(Value::Null);
    conf["version"].as_str().unwrap_or("0.0.0").to_string()
}

/// Cabeceras de la petición que importan al protocolo.
#[derive(Debug, Clone, Default)]
pub struct Peticion {
    /// Verbo HTTP (`POST`, `GET`, `OPTIONS`…).
    pub verbo: String,
    /// Destino tal como llega en la línea de petición (`/api/estado?x=1`).
    pub url: String,
    pub host: Option<String>,
    pub origen: Option<String>,
    pub tipo_contenido: Option<String>,
}

/// Respuesta a escribir. `cuerpo: None` = sin cuerpo (204).
#[derive(Debug, Clone, PartialEq)]
pub struct Respuesta {
    pub estado: u16,
    pub cabeceras: Vec<(String, String)>,
    pub cuerpo: Option<String>,
}

impl Respuesta {
    /// Valor de una cabecera (sin distinguir mayúsculas).
    pub fn cabecera(&self, nombre: &str) -> Option<&str> {
        self.cabeceras
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(nombre))
            .map(|(_, v)| v.as_str())
    }

    /// El cuerpo como JSON (`Null` si no hay).
    pub fn json(&self) -> Value {
        self.cuerpo
            .as_deref()
            .and_then(|c| serde_json::from_str(c).ok())
            .unwrap_or(Value::Null)
    }
}

/// `hostsOk`: `^(127\.0\.0\.1|localhost)(:\d+)?$`.
pub fn host_local(h: &str) -> bool {
    let (nombre, puerto) = match h.split_once(':') {
        Some((n, p)) => (n, Some(p)),
        None => (h, None),
    };
    matches!(nombre, "127.0.0.1" | "localhost")
        && puerto.is_none_or(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// `/^application\/json(\s*;|$)/i`.
pub fn es_json(tipo: Option<&str>) -> bool {
    let Some(t) = tipo else { return false };
    let Some(resto) = t
        .get(..16)
        .filter(|p| p.eq_ignore_ascii_case("application/json"))
        .map(|_| &t[16..])
    else {
        return false;
    };
    resto.is_empty() || resto.trim_start().starts_with(';')
}

/// El `pathname` de `new URL(url, 'http://127.0.0.1')`: sin consulta ni fragmento, `\` como `/` y con los
/// segmentos `.` y `..` resueltos (también escritos `%2e`). `None` si no es una ruta.
pub fn ruta_de(url: &str) -> Option<String> {
    let sin_fragmento = url.split('#').next().unwrap_or("");
    let mut ruta = sin_fragmento
        .split('?')
        .next()
        .unwrap_or("")
        .replace('\\', "/");
    if let Some(resto) = ruta
        .strip_prefix("http://")
        .or_else(|| ruta.strip_prefix("https://"))
    {
        ruta = resto
            .find('/')
            .map_or_else(|| "/".into(), |i| resto[i..].to_string());
    }
    if !ruta.starts_with('/') {
        return None;
    }
    let es = |s: &str, v: &[&str]| v.iter().any(|x| s.eq_ignore_ascii_case(x));
    let mut segmentos: Vec<&str> = Vec::new();
    let partes: Vec<&str> = ruta[1..].split('/').collect();
    let ultimo = partes.len() - 1;
    for (i, s) in partes.iter().enumerate() {
        if es(s, &["..", ".%2e", "%2e.", "%2e%2e"]) {
            segmentos.pop();
            if i == ultimo {
                segmentos.push("");
            }
        } else if es(s, &[".", "%2e"]) {
            if i == ultimo {
                segmentos.push("");
            }
        } else {
            segmentos.push(s);
        }
    }
    Some(format!("/{}", segmentos.join("/")))
}

/// `^/api/([A-Za-z0-9_]+)$`.
fn metodo_de_ruta(ruta: &str) -> Option<&str> {
    ruta.strip_prefix("/api/")
        .filter(|m| !m.is_empty() && m.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
}

/// El servidor: el estado del programa (el mismo `EstadoApp` que usa Tauri) y su carpeta de datos.
pub struct ServidorDev {
    pub estado: Arc<EstadoApp>,
    pub ruta_datos: PathBuf,
}

impl ServidorDev {
    /// Estado real del programa sobre `ruta_datos` (la crea si falta) y, si este equipo puede hacer HTTPS, el
    /// cliente de CIMA (como `lib.rs`). Escritorio y actualizador quedan sin adaptador: `NO_IMPLEMENTADO`.
    pub fn new(ruta_datos: &Path, con_red: bool) -> std::io::Result<Self> {
        std::fs::create_dir_all(ruta_datos)?;
        let estado = EstadoApp::new(ruta_datos.to_path_buf(), version_programa());
        if con_red {
            match spd_servicios::http::ClienteReqwest::new() {
                Ok(c) => estado.externa().red.http = Some(Arc::new(c)),
                Err(e) => eprintln!("[spd-dev] red: {e}"),
            }
        }
        Ok(ServidorDev {
            estado: Arc::new(estado),
            ruta_datos: ruta_datos.to_path_buf(),
        })
    }

    /// Lo que no funciona en este servidor (`errores` del `.mjs`): `null` = disponible.
    pub fn modulos(&self) -> Value {
        json!({
            "dominio": null,
            "sistema": null,
            "clinicaBase": null,
            "clinicaPrep": null,
            "escritorio": SIN_TAURI_ESCRITORIO,
            "actualizador": SIN_TAURI_ACTUALIZADOR,
        })
    }

    /// Atiende una petición. `cuerpo` se lee como mucho hasta [`MAX_CUERPO`] + 1 bytes.
    pub fn atender(&self, p: &Peticion, cuerpo: &mut dyn Read) -> Respuesta {
        let origen = p.origen.as_deref();
        let permitido = origen.filter(|o| ORIGENES_PERMITIDOS.contains(o));
        let cors: Vec<(String, String)> = match permitido {
            Some(o) => [
                ("Access-Control-Allow-Origin", o),
                ("Vary", "Origin"),
                ("Access-Control-Allow-Methods", "POST, GET, OPTIONS"),
                ("Access-Control-Allow-Headers", "Content-Type"),
                ("Access-Control-Max-Age", "600"),
            ]
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect(),
            None => Vec::new(),
        };
        let json_con = |estado: u16, v: Value, extra: &[(String, String)]| {
            let mut cabeceras = vec![
                (
                    "Content-Type".into(),
                    "application/json; charset=utf-8".into(),
                ),
                ("Cache-Control".into(), "no-store".into()),
                ("X-Content-Type-Options".into(), "nosniff".into()),
            ];
            cabeceras.extend_from_slice(extra);
            Respuesta {
                estado,
                cabeceras,
                cuerpo: Some(v.to_string()),
            }
        };
        let json = |estado: u16, v: Value| json_con(estado, v, &cors);

        if !p.host.as_deref().is_some_and(host_local) {
            return json_con(403, fallo("Host no permitido.", None), &[]);
        }
        if origen.is_some() && permitido.is_none() {
            return json_con(403, fallo("Origen no permitido.", None), &[]);
        }
        let Some(ruta) = ruta_de(&p.url) else {
            return json(400, fallo("URL mal formada.", None));
        };
        if p.verbo == "OPTIONS" {
            return Respuesta {
                estado: 204,
                cabeceras: cors,
                cuerpo: None,
            };
        }
        if p.verbo == "GET" && ruta == "/salud" {
            let datos = json!({
                "servidor": "spd-dev",
                "modulos": self.modulos(),
                "rutaDatos": self.ruta_datos.to_string_lossy(),
            });
            return json(200, ok(datos));
        }
        let Some(metodo) = metodo_de_ruta(&ruta) else {
            return json(404, fallo("Ruta no encontrada.", None));
        };
        if !es_metodo(metodo) {
            return json(
                404,
                fallo(
                    &format!("Método «{metodo}» fuera del contrato."),
                    Some("METODO_DESCONOCIDO"),
                ),
            );
        }
        if p.verbo != "POST" {
            let mut extra = cors.clone();
            extra.push(("Allow".into(), "POST".into()));
            return json_con(405, fallo("Usa POST.", None), &extra);
        }
        if !es_json(p.tipo_contenido.as_deref()) {
            return json(415, fallo("El cuerpo debe ser application/json.", None));
        }

        let mut bytes = Vec::new();
        if cuerpo
            .take(MAX_CUERPO as u64 + 1)
            .read_to_end(&mut bytes)
            .is_err()
        {
            return json(400, fallo("No se pudo leer el cuerpo.", None));
        }
        if bytes.len() > MAX_CUERPO {
            return json(413, fallo("Cuerpo demasiado grande.", None));
        }
        let texto = String::from_utf8_lossy(&bytes);
        let mut args = Value::Array(Vec::new());
        if !texto.trim().is_empty() {
            let Ok(v) = serde_json::from_str::<Value>(&texto) else {
                return json(400, fallo("JSON mal formado.", None));
            };
            let Value::Object(mut obj) = v else {
                return json(
                    400,
                    fallo("El cuerpo debe ser un objeto {\"args\":[…]}.", None),
                );
            };
            match obj.remove("args") {
                None => {}
                Some(a @ Value::Array(_)) => args = a,
                Some(_) => return json(400, fallo("«args» debe ser una lista.", None)),
            }
        }
        // El MISMO despacho que el comando `invocar` de Tauri (lista blanca, tope de argumentos, pánicos).
        let r = invocar_en(&self.estado, &Value::String(metodo.into()), Some(&args));
        json(200, r)
    }
}

/// Lee la petición de tiny_http y la contesta.
fn responder_tiny(dev: &ServidorDev, mut req: tiny_http::Request) {
    let cabecera = |n: &'static str| {
        req.headers()
            .iter()
            .find(|h| h.field.equiv(n))
            .map(|h| h.value.as_str().to_string())
    };
    let p = Peticion {
        verbo: req.method().as_str().to_ascii_uppercase(),
        url: req.url().to_string(),
        host: cabecera("Host"),
        origen: cabecera("Origin"),
        tipo_contenido: cabecera("Content-Type"),
    };
    let r = dev.atender(&p, req.as_reader());
    let cabeceras: Vec<tiny_http::Header> = r
        .cabeceras
        .iter()
        .filter_map(|(k, v)| tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()).ok())
        .collect();
    let datos = r.cuerpo.unwrap_or_default().into_bytes();
    let largo = datos.len();
    let respuesta = tiny_http::Response::new(
        tiny_http::StatusCode(r.estado),
        cabeceras,
        std::io::Cursor::new(datos),
        Some(largo),
        None,
    );
    let _ = req.respond(respuesta);
}

/// Escucha en `127.0.0.1:puerto` (0 = cualquiera libre). Devuelve el servidor de tiny_http y su dirección.
pub fn escuchar(puerto: u16) -> Result<(tiny_http::Server, SocketAddr), String> {
    let s = tiny_http::Server::http(("127.0.0.1", puerto)).map_err(|e| e.to_string())?;
    let dir = s
        .server_addr()
        .to_ip()
        .ok_or_else(|| "dirección no IP".to_string())?;
    Ok((s, dir))
}

/// Atiende peticiones hasta que el servidor se cierre (`unblock`). Una hebra por petición: una consulta a CIMA no
/// para a las demás (el núcleo tiene su propio cerrojo, como en Tauri).
pub fn servir(servidor: &tiny_http::Server, dev: Arc<ServidorDev>) {
    for req in servidor.incoming_requests() {
        let dev = Arc::clone(&dev);
        let _ = std::thread::Builder::new()
            .name("spd-dev-peticion".into())
            .spawn(move || responder_tiny(&dev, req));
    }
}

/// Carpeta de datos: `SPD_DATOS` o una temporal nueva (`<tmp>/SPD/sp/datos/spd-dev-XXXXXX`, se conserva).
pub fn carpeta_datos(spd_datos: Option<String>) -> std::io::Result<PathBuf> {
    if let Some(r) = spd_datos.filter(|r| !r.is_empty()) {
        return Ok(PathBuf::from(r));
    }
    let base = std::env::temp_dir().join("SPD").join("sp").join("datos");
    std::fs::create_dir_all(&base)?;
    Ok(tempfile::Builder::new()
        .prefix("spd-dev-")
        .tempdir_in(base)?
        .keep())
}

/// Puerto: `SPD_DEV_PUERTO` o [`PUERTO_POR_DEFECTO`].
pub fn puerto(spd_dev_puerto: Option<String>) -> Result<u16, String> {
    match spd_dev_puerto.filter(|p| !p.is_empty()) {
        None => Ok(PUERTO_POR_DEFECTO),
        Some(p) => p
            .trim()
            .parse()
            .map_err(|_| format!("SPD_DEV_PUERTO no es un puerto: «{p}»")),
    }
}

#[cfg(test)]
mod pruebas;
