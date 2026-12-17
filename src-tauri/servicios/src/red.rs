//! Peticiones HTTPS del programa (CIMA y actualizador). Sólo GET, sin cookies y **sin seguir redirecciones**: quien
//! llama decide qué hacer con un 3xx (CIMA lo descarta; el actualizador comprueba cada salto).
//!
//! Lo que pide la red entra por el rasgo [`ClienteHttp`]: así CIMA y el actualizador se prueban con dobles. La
//! implementación real es [`ClienteReal`] (reqwest bloqueante, TLS y proxy del sistema).

use std::io::{self, Read};
use std::time::Duration;

/// Tipo de fallo de red (`ErrorRed.tipo` del TS sin `http` ni `grande`, que decide quien lee la respuesta).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoErrorRed {
    /// Se agotó el tiempo (conectando, esperando la respuesta o leyendo el cuerpo).
    Tiempo,
    /// No se pudo conectar, se cortó la conexión, TLS…
    Red,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorRed {
    pub tipo: TipoErrorRed,
    pub mensaje: String,
}

impl ErrorRed {
    pub fn tiempo() -> ErrorRed {
        ErrorRed {
            tipo: TipoErrorRed::Tiempo,
            mensaje: "tiempo agotado".into(),
        }
    }
    pub fn red(mensaje: impl Into<String>) -> ErrorRed {
        ErrorRed {
            tipo: TipoErrorRed::Red,
            mensaje: mensaje.into(),
        }
    }
}

/// Una petición GET. Lo único que viaja es la URL y estas dos cabeceras.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Peticion {
    pub url: String,
    /// Cabecera `Accept`.
    pub aceptar: String,
    /// Cabecera `User-Agent` (genérica: nunca nada de la farmacia). `None` = no se manda.
    pub cliente: Option<String>,
    /// Tiempo máximo de TODA la petición, lectura del cuerpo incluida.
    pub tiempo: Duration,
}

/// Respuesta: estado, cabecera `Location` (para las redirecciones) y cuerpo por leer.
pub struct RespuestaHttp {
    pub estado: u16,
    pub ubicacion: Option<String>,
    pub cuerpo: Box<dyn Read + Send>,
}

impl RespuestaHttp {
    /// Respuesta con el cuerpo ya en memoria (para las pruebas).
    pub fn con_texto(estado: u16, cuerpo: impl Into<String>) -> RespuestaHttp {
        RespuestaHttp {
            estado,
            ubicacion: None,
            cuerpo: Box::new(io::Cursor::new(cuerpo.into().into_bytes())),
        }
    }
}

/// Lo que hace falta de la red.
pub trait ClienteHttp: Send + Sync {
    fn get(&self, p: &Peticion) -> Result<RespuestaHttp, ErrorRed>;
}

/// Fallo al leer el cuerpo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorLectura {
    Red(ErrorRed),
    /// Pasa de `max` bytes.
    Grande,
}

fn error_de_io(e: &io::Error) -> ErrorRed {
    let tiempo = e.kind() == io::ErrorKind::TimedOut
        || e.get_ref()
            .and_then(|i| i.downcast_ref::<reqwest::Error>())
            .is_some_and(reqwest::Error::is_timeout);
    if tiempo {
        ErrorRed::tiempo()
    } else {
        ErrorRed::red(e.to_string())
    }
}

/// Destino de cada trozo de una descarga.
pub type AlTrozo = dyn FnMut(&[u8]) -> io::Result<()>;

/// Lee el cuerpo entero sin pasar de `max` bytes (se deja de leer en cuanto se pasa). Con `al_trozo`, cada trozo
/// se entrega según llega y no se guarda (descargas grandes).
pub fn leer_cuerpo(
    r: &mut dyn Read,
    max: usize,
    mut al_trozo: Option<&mut AlTrozo>,
) -> Result<Vec<u8>, ErrorLectura> {
    let mut todo = Vec::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0usize;
    loop {
        let n = match r.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(ErrorLectura::Red(error_de_io(&e))),
        };
        total += n;
        if total > max {
            return Err(ErrorLectura::Grande);
        }
        match al_trozo.as_mut() {
            Some(f) => f(&buf[..n]).map_err(|e| ErrorLectura::Red(ErrorRed::red(e.to_string())))?,
            None => todo.extend_from_slice(&buf[..n]),
        }
    }
    Ok(todo)
}

/// Cliente real: reqwest bloqueante, sin redirecciones, sin cookies, TLS y proxy del sistema.
pub struct ClienteReal {
    cliente: reqwest::blocking::Client,
}

impl ClienteReal {
    pub fn new() -> Result<ClienteReal, ErrorRed> {
        let cliente = reqwest::blocking::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .https_only(false) // quien llama ya sólo pide https; las pruebas usan un servidor local http
            .build()
            .map_err(|e| ErrorRed::red(e.to_string()))?;
        Ok(ClienteReal { cliente })
    }
}

impl ClienteHttp for ClienteReal {
    fn get(&self, p: &Peticion) -> Result<RespuestaHttp, ErrorRed> {
        let mut rb = self
            .cliente
            .get(&p.url)
            .timeout(p.tiempo)
            .header(reqwest::header::ACCEPT, &p.aceptar);
        if let Some(c) = &p.cliente {
            rb = rb.header(reqwest::header::USER_AGENT, c);
        }
        let r = rb.send().map_err(|e| {
            if e.is_timeout() {
                ErrorRed::tiempo()
            } else {
                ErrorRed::red(e.to_string())
            }
        })?;
        let ubicacion = r
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        Ok(RespuestaHttp {
            estado: r.status().as_u16(),
            ubicacion,
            cuerpo: Box::new(r),
        })
    }
}
