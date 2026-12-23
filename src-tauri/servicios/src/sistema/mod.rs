//! Grupo «sistema» (port del antiguo `src/servicios/sistema.ts`): acceso a los datos cifrados, sesión, usuarios, farmacia,
//! ajustes, momentos, auditoría y copias.
//!
//! Reglas de acceso (doc 10.2): titular → todo; farmacéutico → ajustes, momentos, auditoría, copias; técnico y
//! administrativo → sólo ver. Cambiar la validez extendida, crear y gestionar usuarios, cambiar la contraseña y editar los datos de la
//! farmacia es sólo del titular.
//!
//! Lo que en el TS era el cierre de `crearSistema` (almacén, sesión, aviso, limitadores) aquí es [`Sistema`]: una vista
//! con préstamos de lo que vive en el estado de la aplicación, construida en cada llamada.

pub mod acceso;
pub mod ajustes;
pub mod auditoria;
pub mod copias;
pub mod gestion_usuarios;
pub mod usuarios;

#[cfg(test)]
mod pruebas;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use spd_dominio::js::trim_js;

use crate::almacen::Almacen;
use crate::bd::Bd;
use crate::contexto::{auditar_en, iso_js, DatosAuditoria};
use crate::contrasena::{limitador_contrasena, limitador_pin, LimitadorFallos};
use crate::contrato::{EstadoSistema, ModoAcceso, RolUsuario, UsuarioPublico};
use crate::error::{ErrorSpd, ResultadoSpd};
use crate::llave::{Modo, ParametrosKdf};

/// Parámetros de Argon2id del PIN (en el TS, scrypt N=2^15). Las pruebas los abaratan.
pub const KDF_PIN_POR_DEFECTO: ParametrosKdf = ParametrosKdf {
    m: 19_456,
    t: 2,
    p: 1,
};

/// Lo que el grupo guarda entre llamadas: limitadores de intentos (contraseña y PIN por usuario) y el coste del PIN.
pub struct EstadoAcceso {
    reloj_ms: Arc<AtomicI64>,
    pub lim_contrasena: LimitadorFallos,
    pub lim_pines: HashMap<i64, LimitadorFallos>,
    pub kdf_pin: ParametrosKdf,
}

impl Default for EstadoAcceso {
    fn default() -> Self {
        let reloj_ms = Arc::new(AtomicI64::new(0));
        let r = reloj_ms.clone();
        EstadoAcceso {
            lim_contrasena: limitador_contrasena(move || r.load(Ordering::SeqCst)),
            reloj_ms,
            lim_pines: HashMap::new(),
            kdf_pin: KDF_PIN_POR_DEFECTO,
        }
    }
}

impl EstadoAcceso {
    /// Limitador del PIN de un usuario (se crea al primer uso).
    pub fn lim_pin(&mut self, id: i64) -> &mut LimitadorFallos {
        let r = self.reloj_ms.clone();
        self.lim_pines
            .entry(id)
            .or_insert_with(|| limitador_pin(move || r.load(Ordering::SeqCst)))
    }
}

/// Vista del sistema para una llamada.
pub struct Sistema<'a> {
    pub almacen: &'a mut Almacen,
    pub sesion: &'a mut Option<UsuarioPublico>,
    pub aviso_seguridad: &'a mut Option<String>,
    /// Último error al anotar `spd.estado` tras un cambio (el cambio ya está en la base: no hace fallar la llamada).
    pub error_persistir: &'a mut Option<ErrorSpd>,
    pub acceso: &'a mut EstadoAcceso,
    pub ahora: DateTime<Utc>,
    pub version: &'a str,
    pub ruta_datos: &'a Path,
    /// Carpeta para las copias «antes de actualizar / restaurar / cambiar el acceso» si no hay ninguna configurada.
    pub carpeta_copias_por_defecto: Option<PathBuf>,
}

pub(crate) fn err(m: impl Into<String>, c: &str) -> ErrorSpd {
    ErrorSpd::new(m, c)
}

/// `texto` del TS: recorta y devuelve `None` si queda vacío.
pub(crate) fn texto(v: Option<&str>) -> Option<String> {
    v.map(trim_js).filter(|s| !s.is_empty()).map(str::to_string)
}

/// Longitud en unidades UTF-16 (`.length` de JS).
pub(crate) fn largo(s: &str) -> usize {
    s.encode_utf16().count()
}

pub const MSG_BLOQUEADO: &str =
    "El programa está bloqueado: introduce la contraseña de la farmacia.";

pub(crate) fn a_publico(f: &rusqlite::Row) -> rusqlite::Result<UsuarioPublico> {
    let rol: String = f.get("rol")?;
    Ok(UsuarioPublico {
        id: f.get("id")?,
        nombre: f.get("nombre")?,
        iniciales: f.get("iniciales")?,
        rol: RolUsuario::desde_str(&rol).unwrap_or(RolUsuario::Administrativo),
    })
}

impl<'a> Sistema<'a> {
    /// Construye la vista y pone en hora los limitadores.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        almacen: &'a mut Almacen,
        sesion: &'a mut Option<UsuarioPublico>,
        aviso_seguridad: &'a mut Option<String>,
        error_persistir: &'a mut Option<ErrorSpd>,
        acceso: &'a mut EstadoAcceso,
        ahora: DateTime<Utc>,
        version: &'a str,
        ruta_datos: &'a Path,
    ) -> Self {
        acceso
            .reloj_ms
            .store(ahora.timestamp_millis(), Ordering::SeqCst);
        Sistema {
            almacen,
            sesion,
            aviso_seguridad,
            error_persistir,
            acceso,
            ahora,
            version,
            ruta_datos,
            carpeta_copias_por_defecto: Some(ruta_datos.join("copias")),
        }
    }

    /// Base abierta o `BLOQUEADO` con el texto del sistema.
    pub fn bd(&self) -> ResultadoSpd<&Bd> {
        if !self.almacen.esta_desbloqueado() {
            return Err(err(MSG_BLOQUEADO, "BLOQUEADO"));
        }
        self.almacen.bd()
    }

    pub fn exigir_sesion(&self, roles: &[RolUsuario]) -> ResultadoSpd<UsuarioPublico> {
        let Some(s) = self.sesion.as_ref() else {
            return Err(err(
                "Inicia sesión con tu PIN para hacer esto.",
                "SIN_SESION",
            ));
        };
        if !roles.is_empty() && !roles.contains(&s.rol) {
            return Err(err("Tu rol no permite hacer esto.", "SIN_PERMISO"));
        }
        Ok(s.clone())
    }

    /// `estadoSync` del TS. Nunca falla.
    pub fn estado(&self) -> EstadoSistema {
        let inicializado = self.almacen.existe();
        let modo = if inicializado {
            self.almacen.modo_acceso()
        } else {
            None
        };
        let sistema_ok = self.almacen.acceso_sistema_disponible();
        let desbloqueado = self.almacen.esta_desbloqueado();
        EstadoSistema {
            inicializado,
            desbloqueado,
            sesion: self.sesion.clone(),
            version: self.version.to_string(),
            aviso_seguridad: if desbloqueado {
                self.aviso_seguridad.clone()
            } else {
                None
            },
            ruta_datos: self.ruta_datos.display().to_string(),
            espera_intento: if modo == Some(Modo::Sistema) {
                0.0
            } else {
                self.acceso.lim_contrasena.espera() as f64
            },
            modo_acceso: modo.map(|m| match m {
                Modo::Contrasena => ModoAcceso::Contrasena,
                Modo::Sistema => ModoAcceso::Sistema,
            }),
            acceso_sistema_disponible: sistema_ok,
            motivo_sistema_no_disponible: (!sistema_ok)
                .then(|| self.almacen.motivo_sistema_no_disponible()),
        }
    }

    /// `escribirAuditoria(d, usuarioId)`.
    pub fn auditar(&self, d: DatosAuditoria, usuario: Option<i64>) -> ResultadoSpd<()> {
        auditar_en(self.almacen.bd()?, &d, usuario, &iso_js(self.ahora)).map(|_| ())
    }

    /// `almacen.persistir()`: anota el sello en `spd.estado`. Un fallo queda en `error_persistir`.
    pub fn persistir(&mut self) {
        if self.almacen.esta_desbloqueado() {
            *self.error_persistir = self.almacen.persistir().err();
        }
    }

    /// `auditarYGuardar(d, usuarioId?)`: `None` = el de la sesión.
    pub fn auditar_y_guardar(
        &mut self,
        d: DatosAuditoria,
        usuario: Option<Option<i64>>,
    ) -> ResultadoSpd<()> {
        let u = match usuario {
            Some(u) => u,
            None => self.sesion.as_ref().map(|s| s.id),
        };
        self.auditar(d, u)?;
        self.persistir();
        Ok(())
    }
}
