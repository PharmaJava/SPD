//! Transporte HTTP de las consultas externas (CIMA y actualizador), separado de la lógica que interpreta las
//! respuestas: la lógica recibe un `&dyn ClienteHttp` y se prueba con respuestas simuladas.
//!
//! El cliente real ([`ClienteReqwest`]) es bloqueante (se llama desde `spawn_blocking`), NUNCA sigue redirecciones
//! (quien las siga lo hace a mano, comprobando cada salto), no manda más cabeceras que las que se le dan y aplica el
//! tiempo límite a la petición ENTERA, lectura del cuerpo incluida. TLS con rustls (proveedor `ring`) y los
//! certificados del sistema: sin OpenSSL del sistema.

use std::io::{self, Read};
use std::sync::OnceLock;
use std::time::Duration;

/// Fallo de transporte (no hay respuesta HTTP).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorHttp {
    /// Se agotó el tiempo límite.
    Tiempo,
    /// Cualquier otro fallo de red (DNS, conexión, TLS…), con su detalle técnico.
    Red(String),
}

/// Una respuesta: estado, cabeceras y el cuerpo como flujo de bytes.
pub trait RespuestaHttp: Send {
    fn estado(&self) -> u16;
    /// Cabecera por nombre (sin distinguir mayúsculas).
    fn cabecera(&self, nombre: &str) -> Option<String>;
    /// Lee del cuerpo (como `Read::read`). Un tiempo agotado se devuelve con `ErrorKind::TimedOut`.
    fn leer(&mut self, buf: &mut [u8]) -> io::Result<usize>;
}

/// GET con las cabeceras dadas y un tiempo límite para toda la petición.
pub trait ClienteHttp: Send + Sync {
    fn get(
        &self,
        url: &str,
        cabeceras: &[(&str, &str)],
        tiempo: Duration,
    ) -> Result<Box<dyn RespuestaHttp>, ErrorHttp>;
}

/// Fallo al leer un cuerpo con tope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorLectura {
    Tiempo,
    Red(String),
    /// El cuerpo pasa del tope (se deja de leer en cuanto lo supera).
    Grande,
    /// Falló quien recibía los trozos (escritura en disco…).
    Destino(String),
}

fn de_io(e: io::Error) -> ErrorLectura {
    if e.kind() == io::ErrorKind::TimedOut {
        ErrorLectura::Tiempo
    } else {
        ErrorLectura::Red(e.to_string())
    }
}

/// Lee el cuerpo entero sin pasar de `max` bytes.
pub fn leer_todo(r: &mut dyn RespuestaHttp, max: usize) -> Result<Vec<u8>, ErrorLectura> {
    let mut v = Vec::new();
    leer_por_trozos(r, max, &mut |t| {
        v.extend_from_slice(t);
        Ok(())
    })?;
    Ok(v)
}

/// Lee el cuerpo pasando cada trozo a `al_trozo`, sin pasar de `max` bytes en total.
pub fn leer_por_trozos(
    r: &mut dyn RespuestaHttp,
    max: usize,
    al_trozo: &mut dyn FnMut(&[u8]) -> Result<(), String>,
) -> Result<(), ErrorLectura> {
    let mut buf = vec![0u8; 64 * 1024];
    let mut total: usize = 0;
    loop {
        let n = match r.leer(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(de_io(e)),
        };
        total = total.saturating_add(n);
        if total > max {
            return Err(ErrorLectura::Grande);
        }
        al_trozo(&buf[..n]).map_err(ErrorLectura::Destino)?;
    }
}

// ───────────────────────── Cliente real ─────────────────────────

/// Cliente de verdad (reqwest bloqueante + rustls).
pub struct ClienteReqwest {
    cliente: reqwest::blocking::Client,
}

impl ClienteReqwest {
    /// Construye el cliente. `Err` si este equipo no puede hacer peticiones HTTPS (sin proveedor TLS…).
    pub fn new() -> Result<Self, String> {
        // rustls necesita un proveedor criptográfico; si ya hay uno instalado, `install_default` falla y da igual.
        // `ring` (no aws-lc): se compila con el compilador de C de MSVC, sin cmake ni nasm.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let cliente = reqwest::blocking::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .https_only(false)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(ClienteReqwest { cliente })
    }

    /// Un cliente por proceso (construirlo carga los certificados del sistema).
    pub fn compartido() -> Result<&'static ClienteReqwest, String> {
        static C: OnceLock<Result<ClienteReqwest, String>> = OnceLock::new();
        C.get_or_init(ClienteReqwest::new)
            .as_ref()
            .map_err(Clone::clone)
    }
}

struct RespuestaReqwest(reqwest::blocking::Response);

impl RespuestaHttp for RespuestaReqwest {
    fn estado(&self) -> u16 {
        self.0.status().as_u16()
    }
    fn cabecera(&self, nombre: &str) -> Option<String> {
        self.0
            .headers()
            .get(nombre)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    }
    fn leer(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf).map_err(|e| {
            // reqwest envuelve su tiempo agotado en un io::Error de tipo Other: se reconoce por la fuente.
            let es_tiempo = e.kind() == io::ErrorKind::TimedOut
                || e.get_ref()
                    .and_then(|x| x.downcast_ref::<reqwest::Error>())
                    .is_some_and(reqwest::Error::is_timeout);
            if es_tiempo {
                io::Error::new(io::ErrorKind::TimedOut, "tiempo agotado")
            } else {
                e
            }
        })
    }
}

impl ClienteHttp for ClienteReqwest {
    fn get(
        &self,
        url: &str,
        cabeceras: &[(&str, &str)],
        tiempo: Duration,
    ) -> Result<Box<dyn RespuestaHttp>, ErrorHttp> {
        let mut p = self.cliente.get(url).timeout(tiempo);
        for (k, v) in cabeceras {
            p = p.header(*k, *v);
        }
        match p.send() {
            Ok(r) => Ok(Box::new(RespuestaReqwest(r))),
            Err(e) if e.is_timeout() => Err(ErrorHttp::Tiempo),
            Err(e) => Err(ErrorHttp::Red(detalle_error(&e))),
        }
    }
}

/// Texto del error con sus causas («error sending request…: dns error: …»).
fn detalle_error(e: &(dyn std::error::Error + 'static)) -> String {
    let mut t = e.to_string();
    let mut f = e.source();
    while let Some(x) = f {
        t.push_str(": ");
        t.push_str(&x.to_string());
        f = x.source();
    }
    t
}
