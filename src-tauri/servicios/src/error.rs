//! `ErrorSpd` (port de `ErrorSpd` de `src/servicios/contexto.ts`): error esperado cuyo mensaje se enseña tal cual al
//! usuario, con un código que la interfaz puede reconocer.

use std::fmt;

/// Código por defecto (`new ErrorSpd(msg)` sin código en el TS).
pub const COD_ERROR: &str = "ERROR";
/// Contraseña de arranque errónea (o fichero de claves manipulado: no se puede distinguir sin la clave).
pub const COD_CONTRASENA: &str = "CONTRASENA_INCORRECTA";
/// Fichero dañado, modificado, con parámetros hostiles o que no corresponde a la clave.
pub const COD_FICHERO: &str = "FICHERO_CORRUPTO";
/// No hay (o no funciona) el almacén de claves del sistema operativo.
pub const COD_PROTECTOR: &str = "PROTECTOR_NO_DISPONIBLE";
/// Los datos están ligados a otro usuario de Windows u otro equipo: sólo se abren con la clave de recuperación.
pub const COD_CLAVE_SISTEMA: &str = "CLAVE_SISTEMA_ILEGIBLE";
/// Se pidió abrir con contraseña unos datos que no la tienen…
pub const COD_SIN_CONTRASENA: &str = "SIN_CONTRASENA";
/// …o con el sistema unos que sí la tienen.
pub const COD_CON_CONTRASENA: &str = "CON_CONTRASENA";
/// Contraseña vacía al crear o al cambiarla.
pub const COD_CONTRASENA_VACIA: &str = "CONTRASENA_VACIA";
/// Contraseña que no cumple la política (longitud o fortaleza).
pub const COD_CONTRASENA_DEBIL: &str = "CONTRASENA_DEBIL";
/// Clave de datos de longitud distinta de 32 bytes.
pub const COD_CLAVE_INVALIDA: &str = "CLAVE_INVALIDA";
/// Versión del fichero de claves que este programa no sabe leer.
pub const COD_VERSION_FICHERO: &str = "VERSION_FICHERO";
/// La base es de un esquema más nuevo que el programa.
pub const COD_VERSION_BASE: &str = "VERSION_BASE";
/// Ya hay datos (o una base abierta) al intentar crear.
pub const COD_YA_INICIALIZADO: &str = "YA_INICIALIZADO";
/// Aún no hay datos creados.
pub const COD_NO_INICIALIZADO: &str = "NO_INICIALIZADO";
/// `recuperar` con el programa ya desbloqueado.
pub const COD_YA_DESBLOQUEADO: &str = "YA_DESBLOQUEADO";
/// Quitar la contraseña a unos datos que ya no la tienen.
pub const COD_YA_SIN_CONTRASENA: &str = "YA_SIN_CONTRASENA";
/// Poner contraseña a unos datos que ya la tienen.
pub const COD_YA_CON_CONTRASENA: &str = "YA_CON_CONTRASENA";
/// Error al escribir en disco.
pub const COD_ERROR_GUARDADO: &str = "ERROR_GUARDADO";
/// Error inesperado (no de validación).
pub const COD_ERROR_INTERNO: &str = "ERROR_INTERNO";
/// Operación que necesita los datos abiertos con el programa bloqueado.
pub const COD_BLOQUEADO: &str = "BLOQUEADO";

/// Error esperado (validación, permisos, fichero…): su mensaje se enseña tal cual.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorSpd {
    pub mensaje: String,
    pub codigo: String,
}

impl ErrorSpd {
    pub fn new(mensaje: impl Into<String>, codigo: impl Into<String>) -> Self {
        ErrorSpd {
            mensaje: mensaje.into(),
            codigo: codigo.into(),
        }
    }

    /// `new ErrorSpd(msg)`: código `ERROR`.
    pub fn simple(mensaje: impl Into<String>) -> Self {
        Self::new(mensaje, COD_ERROR)
    }

    /// El programa está bloqueado (en el TS, `Error('bloqueado')`).
    pub fn bloqueado() -> Self {
        Self::new("bloqueado", COD_BLOQUEADO)
    }

    /// `El fichero de datos está dañado o ha sido modificado (detalle).`
    pub fn corrupto(detalle: &str) -> Self {
        Self::new(
            format!("El fichero de datos está dañado o ha sido modificado ({detalle})."),
            COD_FICHERO,
        )
    }
}

impl fmt::Display for ErrorSpd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.mensaje)
    }
}

impl std::error::Error for ErrorSpd {}

impl From<rusqlite::Error> for ErrorSpd {
    fn from(e: rusqlite::Error) -> Self {
        ErrorSpd::new(format!("Error de la base de datos: {e}"), COD_ERROR_INTERNO)
    }
}

impl From<std::io::Error> for ErrorSpd {
    fn from(e: std::io::Error) -> Self {
        ErrorSpd::new(
            format!("No se pudo guardar el fichero de datos: {e}"),
            COD_ERROR_GUARDADO,
        )
    }
}

pub type ResultadoSpd<T> = Result<T, ErrorSpd>;
