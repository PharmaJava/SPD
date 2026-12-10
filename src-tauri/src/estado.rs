//! Estado de la aplicación (`tauri::State<EstadoApp>`): lo que vive entre llamadas a `invocar`.
//!
//! Dos cerrojos, a propósito: `nucleo` (base cifrada, sesión; lo usan sistema, clínica y preparación) y `externa`
//! (red, impresión, diálogos), para que una consulta a CIMA o un diálogo abierto no dejen bloqueada la base.
//! Cada grupo engancha lo suyo en su `EstadoGrupo` (en su propio fichero de `metodos/`).

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use chrono::{DateTime, Utc};
use spd_servicios::almacen::{Almacen, OpcionesAlmacen};
use spd_servicios::contexto::sello_auditoria;
use spd_servicios::contrato::UsuarioPublico;
use spd_servicios::error::ErrorSpd;
use spd_servicios::protector::protector_del_sistema;

use crate::metodos::{clinica, externa, preparacion, sistema};

/// Reloj del programa (inyectable en pruebas, como `opciones.ahora` de sistema.ts).
pub type Reloj = Box<dyn Fn() -> DateTime<Utc> + Send>;

/// Lo que comparten sistema, clínica y preparación, bajo un mismo cerrojo.
pub struct Nucleo {
    /// Datos cifrados (`spd.db`, `spd.llave`, `spd.estado`).
    pub almacen: Almacen,
    /// Usuario con sesión iniciada.
    pub sesion: Option<UsuarioPublico>,
    /// Aviso de seguridad al desbloquear (posible copia antigua…). Se borra al bloquear.
    pub aviso_seguridad: Option<String>,
    /// Ahora según el programa.
    pub reloj: Reloj,
    /// Último error al anotar el estado tras un cambio (`persistir`): el cambio ya está en la base, así que no hace
    /// fallar la llamada; lo enseña quien corresponda (en el TS, `alError`). TODO sistema: decidir dónde se avisa.
    pub error_persistir: Option<ErrorSpd>,
    pub sistema: sistema::EstadoGrupo,
    pub clinica: clinica::EstadoGrupo,
    pub preparacion: preparacion::EstadoGrupo,
}

impl Nucleo {
    pub fn ahora(&self) -> DateTime<Utc> {
        (self.reloj)()
    }
}

pub struct EstadoApp {
    /// Versión del programa (la de `tauri.conf.json`).
    pub version: String,
    /// Carpeta de los datos cifrados.
    pub ruta_datos: PathBuf,
    pub nucleo: Mutex<Nucleo>,
    pub externa: Mutex<externa::EstadoGrupo>,
}

/// Toma el cerrojo aunque una llamada anterior haya entrado en pánico con él cogido: la transacción ya se deshizo
/// (la guarda de `Bd::transaccion` hace ROLLBACK) y el programa debe seguir respondiendo.
pub fn tomar<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl EstadoApp {
    /// Estado con el almacén real: protector del sistema (DPAPI en Windows) y sello de la auditoría.
    pub fn new(ruta_datos: impl Into<PathBuf>, version: impl Into<String>) -> Self {
        let ruta_datos = ruta_datos.into();
        let mut op = OpcionesAlmacen::new(ruta_datos.clone());
        op.protector = Some(Arc::from(protector_del_sistema()));
        op.sello = Some(Box::new(sello_auditoria));
        Self::con(op, version, Box::new(Utc::now))
    }

    /// Estado con opciones de almacén y reloj dados (pruebas).
    pub fn con(op: OpcionesAlmacen, version: impl Into<String>, reloj: Reloj) -> Self {
        let ruta_datos = op.ruta_datos.clone();
        EstadoApp {
            version: version.into(),
            ruta_datos,
            nucleo: Mutex::new(Nucleo {
                almacen: Almacen::new(op),
                sesion: None,
                aviso_seguridad: None,
                reloj,
                error_persistir: None,
                sistema: sistema::EstadoGrupo::default(),
                clinica: clinica::EstadoGrupo::default(),
                preparacion: preparacion::EstadoGrupo::default(),
            }),
            externa: Mutex::new(externa::EstadoGrupo::default()),
        }
    }

    /// Cerrojo del núcleo (ver [`tomar`]).
    pub fn nucleo(&self) -> MutexGuard<'_, Nucleo> {
        tomar(&self.nucleo)
    }

    /// Cerrojo del grupo externo.
    pub fn externa(&self) -> MutexGuard<'_, externa::EstadoGrupo> {
        tomar(&self.externa)
    }
}
