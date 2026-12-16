//! `ClienteHttp` simulado para las pruebas de CIMA y del actualizador: una función decide la respuesta de cada URL y
//! se anotan las peticiones (URL y cabeceras).

use std::collections::HashMap;
use std::io;
use std::sync::Mutex;
use std::time::Duration;

use crate::http::{ClienteHttp, ErrorHttp, RespuestaHttp};

/// Qué responde el simulador a una petición.
pub enum Simulada {
    /// Estado, cabeceras y cuerpo.
    Ok(u16, Vec<(String, String)>, Vec<u8>),
    /// El transporte falla (sin respuesta).
    Falla(ErrorHttp),
    /// Responde el estado pero el cuerpo se agota por tiempo.
    CuerpoColgado(u16),
}

pub fn resp(status: u16, cuerpo: impl Into<Vec<u8>>) -> Simulada {
    Simulada::Ok(status, Vec::new(), cuerpo.into())
}

pub fn redir(status: u16, location: &str) -> Simulada {
    Simulada::Ok(
        status,
        vec![("location".into(), location.into())],
        Vec::new(),
    )
}

/// Una petición anotada.
#[derive(Debug, Clone)]
pub struct Pedida {
    pub url: String,
    pub cabeceras: HashMap<String, String>,
}

type Rutas = Box<dyn Fn(&str, usize) -> Simulada + Send + Sync>;

pub struct ClienteSimulado {
    rutas: Rutas,
    pub pedidas: Mutex<Vec<Pedida>>,
}

impl ClienteSimulado {
    /// `rutas(url, n)`: `n` = cuántas peticiones a esa misma URL ha habido antes (0 la primera).
    pub fn new(rutas: impl Fn(&str, usize) -> Simulada + Send + Sync + 'static) -> Self {
        ClienteSimulado {
            rutas: Box::new(rutas),
            pedidas: Mutex::new(Vec::new()),
        }
    }

    pub fn urls(&self) -> Vec<String> {
        self.pedidas
            .lock()
            .unwrap()
            .iter()
            .map(|p| p.url.clone())
            .collect()
    }
}

struct RespuestaSimulada {
    status: u16,
    cabeceras: Vec<(String, String)>,
    cuerpo: Vec<u8>,
    pos: usize,
    colgado: bool,
}

impl RespuestaHttp for RespuestaSimulada {
    fn estado(&self) -> u16 {
        self.status
    }
    fn cabecera(&self, nombre: &str) -> Option<String> {
        self.cabeceras
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(nombre))
            .map(|(_, v)| v.clone())
    }
    fn leer(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.colgado {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "tiempo"));
        }
        let n = buf.len().min(self.cuerpo.len() - self.pos);
        buf[..n].copy_from_slice(&self.cuerpo[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

impl ClienteHttp for ClienteSimulado {
    fn get(
        &self,
        url: &str,
        cabeceras: &[(&str, &str)],
        _tiempo: Duration,
    ) -> Result<Box<dyn RespuestaHttp>, ErrorHttp> {
        let previas = {
            let mut p = self.pedidas.lock().unwrap();
            let n = p.iter().filter(|x| x.url == url).count();
            p.push(Pedida {
                url: url.to_string(),
                cabeceras: cabeceras
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            });
            n
        };
        match (self.rutas)(url, previas) {
            Simulada::Ok(status, cabeceras, cuerpo) => Ok(Box::new(RespuestaSimulada {
                status,
                cabeceras,
                cuerpo,
                pos: 0,
                colgado: false,
            })),
            Simulada::Falla(e) => Err(e),
            Simulada::CuerpoColgado(status) => Ok(Box::new(RespuestaSimulada {
                status,
                cabeceras: Vec::new(),
                cuerpo: Vec::new(),
                pos: 0,
                colgado: true,
            })),
        }
    }
}
