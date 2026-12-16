//! Almacén: la base cifrada `spd.db` (SQLCipher) + su fichero de claves `spd.llave` en la carpeta de datos
//! (equivalente de `src/servicios/almacen.ts` para el diseño nuevo).
//!
//! Lo que cambia frente al TS, y por qué:
//! - La base se escribe en disco transacción a transacción: ya no hay guardado diferido (`persistir`/`flush` con
//!   debounce), ni `spd.datos.bak` rehecho en cada guardado, ni oferta de «usar la copia» al abrir. Un corte deja la base
//!   como la última transacción confirmada (diario de SQLite). Las copias de seguridad son otro servicio.
//! - Rotar la clave (cambiar o poner contraseña) son dos ficheros: se escribe ANTES `spd.llave.nueva` (envoltura de la
//!   clave nueva), después `PRAGMA rekey`, y al final `spd.llave.nueva` → `spd.llave`. Si el programa se corta en medio,
//!   al abrir se prueba la credencial contra los dos y se queda el que abre la base: nunca queda una base sin llave.
//! - Crear: la base se monta en `spd.db.nuevo`; se escribe `spd.llave` y sólo entonces se renombra a `spd.db`. Si
//!   «poblar» falla, o el protector no funciona, no queda nada en la carpeta.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use spd_dominio::clave_recuperacion::{clave_desde_texto, texto_recuperacion, uri_autenticador};
use zeroize::Zeroizing;

use crate::bd::Bd;
use crate::copias::ContenidoCopia;
use crate::error::*;
use crate::estado_local::*;
use crate::fs_atomico::{escribir_atomico, ruta_temporal, sincronizar_carpeta};
use crate::llave::*;
use crate::protector::ProtectorClave;

pub const NOMBRE_BD: &str = "spd.db";
/// Base a medio crear (primer uso interrumpido).
pub const NOMBRE_BD_NUEVA: &str = "spd.db.nuevo";
/// Envoltura de la clave nueva durante una rotación.
pub const NOMBRE_LLAVE_NUEVA: &str = "spd.llave.nueva";
/// Base de una copia abierta para restaurarla (fase 1).
pub const NOMBRE_BD_RESTAURAR: &str = "spd.db.restaurar";

/// Copia abierta y comprobada, lista para sustituir a los datos actuales (`prepararRestauracion` del TS). Al soltarla sin
/// aplicar se cierra y se borra.
pub struct Restauracion {
    ruta: PathBuf,
    bd: Option<Bd>,
    /// La copia tenía otra clave de datos (anterior a un cambio de contraseña): se recifrará con la actual.
    pub clave_distinta: bool,
}

impl Restauracion {
    pub fn bd(&self) -> ResultadoSpd<&Bd> {
        self.bd.as_ref().ok_or_else(ErrorSpd::bloqueado)
    }
}

impl Drop for Restauracion {
    fn drop(&mut self) {
        if let Some(bd) = self.bd.take() {
            let _ = bd.cerrar();
            borrar_bd(&self.ruta);
        }
    }
}

/// Sello de auditoría de la base abierta (lo pone quien conoce la auditoría). `None` = la base aún no tiene auditoría.
pub type FuncionSello = Box<dyn Fn(&Bd) -> ResultadoSpd<Option<Sello>> + Send + Sync>;

pub struct OpcionesAlmacen {
    pub ruta_datos: PathBuf,
    /// Parámetros de Argon2id al CREAR o reenvolver (las pruebas los abaratan). Al leer manda lo que diga el fichero.
    pub kdf: ParametrosKdf,
    /// Almacén de claves del sistema. Sin él, el modo «sin contraseña de arranque» ni se activa ni abre.
    pub protector: Option<Arc<dyn ProtectorClave>>,
    /// Si se da, el almacén mantiene `spd.estado` y detecta una marcha atrás.
    pub sello: Option<FuncionSello>,
}

impl OpcionesAlmacen {
    pub fn new(ruta_datos: impl Into<PathBuf>) -> Self {
        OpcionesAlmacen {
            ruta_datos: ruta_datos.into(),
            kdf: KDF_POR_DEFECTO,
            protector: None,
            sello: None,
        }
    }
}

/// Clave de recuperación recién creada (primer uso, cambio o puesta de contraseña): a enseñar UNA vez y confirmar.
pub struct ClaveRecuperacion {
    pub clave: ClaveDatos,
    /// Texto en grupos «XXXX-XXXX-…».
    pub texto: Zeroizing<String>,
    /// URI `otpauth://` para una app de autenticación.
    pub uri: Zeroizing<String>,
}

impl std::fmt::Debug for ClaveRecuperacion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ClaveRecuperacion(…)")
    }
}

/// Con qué se intenta abrir.
#[derive(Clone, Copy)]
pub enum Credencial<'a> {
    Contrasena(&'a str),
    Sistema,
    Clave(&'a [u8; 32]),
}

pub struct Almacen {
    op: OpcionesAlmacen,
    bd: Option<Bd>,
    clave: Option<ClaveDatos>,
    ultimo_sello: Option<Sello>,
}

fn leer_opcional(ruta: &Path) -> ResultadoSpd<Option<Vec<u8>>> {
    match fs::read(ruta) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(ErrorSpd::new(
            format!("No se pudo leer {}: {e}", ruta.display()),
            COD_FICHERO,
        )),
    }
}

fn borrar(ruta: &Path) {
    let _ = fs::remove_file(ruta);
}

/// Borra la base y sus ficheros de diario.
fn borrar_bd(ruta: &Path) {
    borrar(ruta);
    for sufijo in ["-journal", "-wal", "-shm"] {
        let mut s = ruta.as_os_str().to_owned();
        s.push(sufijo);
        borrar(Path::new(&s));
    }
}

fn nombre_farmacia(bd: &Bd) -> String {
    bd.query_row("SELECT nombre FROM farmacia WHERE id = 1", [], |r| {
        r.get::<_, String>(0)
    })
    .unwrap_or_default()
}

fn recuperacion(clave: &[u8; 32], farmacia: &str) -> ClaveRecuperacion {
    let mut k = Zeroizing::new([0u8; 32]);
    k.copy_from_slice(clave);
    ClaveRecuperacion {
        texto: Zeroizing::new(texto_recuperacion(clave).expect("32 B")),
        uri: Zeroizing::new(uri_autenticador(clave, farmacia)),
        clave: k,
    }
}

fn mismo(a: &[u8; 32], b: &[u8; 32]) -> bool {
    a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

impl Almacen {
    pub fn new(op: OpcionesAlmacen) -> Self {
        Almacen {
            op,
            bd: None,
            clave: None,
            ultimo_sello: None,
        }
    }

    pub fn ruta(&self, nombre: &str) -> PathBuf {
        self.op.ruta_datos.join(nombre)
    }
    pub fn ruta_bd(&self) -> PathBuf {
        self.ruta(NOMBRE_BD)
    }
    pub fn ruta_llave(&self) -> PathBuf {
        self.ruta(NOMBRE_LLAVE)
    }

    /// ¿Hay datos creados? (existe `spd.db`).
    pub fn existe(&self) -> bool {
        self.ruta_bd().is_file()
    }

    pub fn esta_desbloqueado(&self) -> bool {
        self.bd.is_some()
    }

    /// Base abierta; `BLOQUEADO` si no lo está.
    pub fn bd(&self) -> ResultadoSpd<&Bd> {
        self.bd.as_ref().ok_or_else(ErrorSpd::bloqueado)
    }

    fn protector(&self) -> Option<&dyn ProtectorClave> {
        self.op.protector.as_deref()
    }

    fn instalar(&mut self, bd: Bd, clave: ClaveDatos) {
        self.bd = Some(bd);
        self.clave = Some(clave);
        self.ultimo_sello = None;
    }

    // ───────────────────────────── crear ─────────────────────────────

    /// Primer uso. `contrasena = None` = SIN contraseña de arranque (la clave se envuelve con el sistema). `poblar` rellena
    /// la base ANTES de que exista `spd.db`: si falla, no queda nada escrito. Devuelve la clave de recuperación.
    pub fn crear(
        &mut self,
        contrasena: Option<&str>,
        poblar: impl FnOnce(&Bd) -> ResultadoSpd<()>,
    ) -> ResultadoSpd<ClaveRecuperacion> {
        if self.bd.is_some() {
            return Err(ErrorSpd::new(
                "Ya hay una base abierta.",
                COD_YA_INICIALIZADO,
            ));
        }
        if self.existe() {
            return Err(ErrorSpd::new(
                "Ya existen datos en esta carpeta.",
                COD_YA_INICIALIZADO,
            ));
        }
        let clave = nueva_clave_datos();
        // La envoltura, lo primero: un protector que no funciona no deja nada en disco.
        let llave = match contrasena {
            None => envolver_con_protector(&clave, self.protector())?,
            Some(c) => envolver_con_contrasena(&clave, c, &self.op.kdf)?,
        };
        fs::create_dir_all(&self.op.ruta_datos)?;
        let nueva = self.ruta(NOMBRE_BD_NUEVA);
        borrar_bd(&nueva);
        let montar = || -> ResultadoSpd<String> {
            let bd = Bd::crear(&nueva, &clave)?;
            let r = bd
                .transaccion(|bd| poblar(bd))
                .map(|_| nombre_farmacia(&bd));
            bd.cerrar()?;
            r
        };
        let farmacia = match montar() {
            Ok(f) => f,
            Err(e) => {
                borrar_bd(&nueva);
                return Err(e);
            }
        };
        // Primero la llave, después la base: nunca una base sin su llave.
        if let Err(e) = escribir_atomico(&self.ruta_llave(), &llave.a_bytes()) {
            borrar_bd(&nueva);
            return Err(e.into());
        }
        borrar(&self.ruta(NOMBRE_LLAVE_NUEVA));
        if let Err(e) = fs::rename(&nueva, self.ruta_bd()) {
            borrar_bd(&nueva);
            borrar(&self.ruta_llave());
            return Err(e.into());
        }
        sincronizar_carpeta(&self.ruta_bd());
        let bd = Bd::abrir(&self.ruta_bd(), &clave)?;
        let r = recuperacion(&clave, &farmacia);
        self.instalar(bd, clave);
        let _ = self.actualizar_estado(false);
        Ok(r)
    }

    // ───────────────────────────── abrir ─────────────────────────────

    fn limpiar_restos(&self) {
        borrar(&ruta_temporal(&self.ruta_llave()));
        borrar(&ruta_temporal(&self.ruta(NOMBRE_LLAVE_NUEVA)));
        if self.existe() {
            borrar_bd(&self.ruta(NOMBRE_BD_NUEVA));
        }
        borrar_bd(&self.ruta(NOMBRE_BD_RESTAURAR));
    }

    fn desenvolver(&self, llave: &Llave, cred: Credencial) -> ResultadoSpd<ClaveDatos> {
        match cred {
            Credencial::Contrasena(c) => abrir_con_contrasena(llave, c),
            Credencial::Sistema => abrir_con_protector(llave, self.protector()),
            Credencial::Clave(k) => clave_desde_bytes(k),
        }
    }

    /// Abre `spd.db` con la credencial, resolviendo una rotación interrumpida (`spd.llave.nueva`).
    fn abrir_con(&self, cred: Credencial) -> ResultadoSpd<(Bd, ClaveDatos)> {
        if !self.existe() {
            return Err(ErrorSpd::new(
                "No hay datos creados todavía.",
                COD_NO_INICIALIZADO,
            ));
        }
        self.limpiar_restos();
        let ruta_nueva = self.ruta(NOMBRE_LLAVE_NUEVA);
        if let Credencial::Clave(k) = cred {
            let k = clave_desde_bytes(k)?;
            return match Bd::abrir(&self.ruta_bd(), &k) {
                Ok(bd) => Ok((bd, k)),
                Err(e) if e.codigo == COD_FICHERO => Err(ErrorSpd::new(
                    "La clave de recuperación no abre estos datos (no es la suya, o el fichero de datos está dañado).",
                    COD_FICHERO,
                )),
                Err(e) => Err(e),
            };
        }
        let principal = match leer_opcional(&self.ruta_llave())? {
            Some(b) => Llave::leer(&b),
            None => Err(ErrorSpd::new(
                "Falta el fichero de claves (spd.llave). Abre los datos con la clave de recuperación.",
                COD_FICHERO,
            )),
        };
        let pendiente = leer_opcional(&ruta_nueva)?.map(|b| Llave::leer(&b));
        let primero = principal.and_then(|l| self.desenvolver(&l, cred));
        let mut error = match primero {
            Ok(k) => match Bd::abrir(&self.ruta_bd(), &k) {
                Ok(bd) => {
                    borrar(&ruta_nueva); // la rotación no llegó a hacer rekey
                    return Ok((bd, k));
                }
                Err(e) => e,
            },
            Err(e) => e,
        };
        if let Some(Ok(l)) = pendiente {
            if let Ok(k) = self.desenvolver(&l, cred) {
                if let Ok(bd) = Bd::abrir(&self.ruta_bd(), &k) {
                    // La rotación hizo rekey pero no llegó a renombrar: se completa.
                    if fs::rename(&ruta_nueva, self.ruta_llave()).is_ok() {
                        sincronizar_carpeta(&self.ruta_llave());
                    }
                    return Ok((bd, k));
                }
            }
        }
        if error.codigo == COD_FICHERO
            && error
                .mensaje
                .starts_with("El fichero de datos está dañado, ha sido")
        {
            error.mensaje = "El fichero de datos está dañado, ha sido modificado o no corresponde al fichero de claves (spd.llave). Prueba con la clave de recuperación.".into();
        }
        Err(error)
    }

    /// Abre con la contraseña de arranque. Errónea → `CONTRASENA_INCORRECTA`; sin contraseña → `SIN_CONTRASENA`.
    /// Si la envoltura usa Argon2id más flojo que el de hoy, se rehace con la contraseña que acaba de abrirla (sin
    /// cambiar la clave de datos; si falla, todo sigue abriéndose como antes).
    pub fn desbloquear(&mut self, contrasena: &str) -> ResultadoSpd<()> {
        if self.bd.is_some() {
            return Ok(());
        }
        let (bd, clave) = self.abrir_con(Credencial::Contrasena(contrasena))?;
        let por_migrar = fs::read(self.ruta_llave())
            .ok()
            .and_then(|b| Llave::leer(&b).ok())
            .is_some_and(|l| l.kdf_por_migrar(&self.op.kdf));
        if por_migrar {
            if let Ok(l) = envolver_con_contrasena(&clave, contrasena, &self.op.kdf) {
                let _ = escribir_atomico(&self.ruta_llave(), &l.a_bytes());
            }
        }
        self.instalar(bd, clave);
        Ok(())
    }

    /// Abre unos datos «sin contraseña de arranque» con el almacén de claves del sistema.
    pub fn desbloquear_con_sistema(&mut self) -> ResultadoSpd<()> {
        if self.bd.is_some() {
            return Ok(());
        }
        let (bd, clave) = self.abrir_con(Credencial::Sistema)?;
        self.instalar(bd, clave);
        Ok(())
    }

    /// Abre con la clave de datos (la de recuperación) y rehace la envoltura, SIN cambiar la clave. Con contraseña nueva
    /// pasa a (o sigue en) modo contraseña; con `None` sólo vale si los datos ya eran «sin contraseña» y se vuelven a
    /// ligar al usuario de Windows de ahora. Funciona aunque `spd.llave` falte o esté dañado.
    pub fn recuperar(&mut self, clave: &[u8], nueva_contrasena: Option<&str>) -> ResultadoSpd<()> {
        if self.bd.is_some() {
            return Err(ErrorSpd::new(
                "El programa ya está desbloqueado.",
                COD_YA_DESBLOQUEADO,
            ));
        }
        let k = clave_desde_bytes(clave)?;
        let (bd, k) = self.abrir_con(Credencial::Clave(&k))?;
        let llave = match nueva_contrasena {
            None => {
                if self.modo_acceso() != Some(Modo::Sistema) {
                    let _ = bd.cerrar();
                    return Err(ErrorSpd::new(
                        "Estos datos tienen contraseña: para recuperarlos hay que poner una contraseña nueva.",
                        COD_SIN_CONTRASENA,
                    ));
                }
                envolver_con_protector(&k, self.protector())
            }
            Some(c) => envolver_con_contrasena(&k, c, &self.op.kdf),
        };
        let escrito = llave.and_then(|l| {
            escribir_atomico(&self.ruta_llave(), &l.a_bytes()).map_err(ErrorSpd::from)
        });
        if let Err(e) = escrito {
            let _ = bd.cerrar();
            return Err(e);
        }
        borrar(&self.ruta(NOMBRE_LLAVE_NUEVA));
        self.instalar(bd, k);
        Ok(())
    }

    /// `recuperar` con el texto «XXXX-XXXX-…» de la clave de recuperación.
    pub fn recuperar_con_texto(
        &mut self,
        texto: &str,
        nueva_contrasena: Option<&str>,
    ) -> ResultadoSpd<()> {
        let clave = Zeroizing::new(
            clave_desde_texto(texto).map_err(|m| ErrorSpd::new(m, COD_CLAVE_INVALIDA))?,
        );
        self.recuperar(&clave, nueva_contrasena)
    }

    // ───────────────────────────── modo de acceso ─────────────────────────────

    /// Cómo se protege la clave de datos (`None` si aún no hay datos). Sólo lee `spd.llave`, sin descifrar nada. Datos
    /// cuya llave no se entiende: se tratan como «contraseña» (al abrir se dirá qué pasa).
    pub fn modo_acceso(&self) -> Option<Modo> {
        for nombre in [NOMBRE_LLAVE, NOMBRE_LLAVE_NUEVA] {
            if let Ok(b) = fs::read(self.ruta(nombre)) {
                if let Ok(l) = Llave::leer(&b) {
                    return Some(l.modo());
                }
            }
        }
        self.existe().then_some(Modo::Contrasena)
    }

    /// ¿Hay almacén de claves del sistema que funcione?
    pub fn acceso_sistema_disponible(&self) -> bool {
        self.protector().is_some_and(|p| p.disponible())
    }

    pub fn motivo_sistema_no_disponible(&self) -> String {
        match self.protector() {
            None => "este programa no tiene acceso al almacén de claves de Windows (sólo lo hay en la aplicación instalada)".into(),
            Some(p) if p.disponible() => String::new(),
            Some(p) => p.motivo_no_disponible(),
        }
    }

    // ───────────────────────────── contraseña ─────────────────────────────

    /// ¿Es esta la contraseña actual? (no cambia nada). Sin contraseña de arranque → `SIN_CONTRASENA`.
    pub fn verificar_contrasena(&self, contrasena: &str) -> ResultadoSpd<bool> {
        let Some(actual) = self.clave.as_ref() else {
            return Ok(false);
        };
        let llave = Llave::leer(&fs::read(self.ruta_llave())?)?;
        match abrir_con_contrasena(&llave, contrasena) {
            Ok(k) => Ok(mismo(&k, actual)),
            Err(e) if e.codigo == COD_CONTRASENA => Ok(false),
            Err(e) => Err(e),
        }
    }

    fn exigir_contrasena_actual(&self, actual: &str) -> ResultadoSpd<()> {
        if !self.verificar_contrasena(actual)? {
            return Err(ErrorSpd::new(
                "La contraseña actual no es correcta.",
                COD_CONTRASENA,
            ));
        }
        Ok(())
    }

    /// Rota la clave de datos: clave nueva, `spd.llave.nueva` con su envoltura, `PRAGMA rekey` y renombrado. Conserva el
    /// contador del fichero de estado ya visto.
    fn rotar(&mut self, nueva_contrasena: &str) -> ResultadoSpd<ClaveRecuperacion> {
        let (Some(bd), Some(vieja)) = (self.bd.as_ref(), self.clave.as_ref()) else {
            return Err(ErrorSpd::bloqueado());
        };
        let ruta_estado = self.ruta(NOMBRE_ESTADO);
        let antes = leer_estado(&ruta_estado, &vieja[..]);
        let nueva = nueva_clave_datos();
        let llave = envolver_con_contrasena(&nueva, nueva_contrasena, &self.op.kdf)?;
        let ruta_nueva = self.ruta(NOMBRE_LLAVE_NUEVA);
        escribir_atomico(&ruta_nueva, &llave.a_bytes())?;
        if let Err(e) = bd.rekey(&nueva) {
            borrar(&ruta_nueva);
            return Err(e);
        }
        // Desde aquí la base sólo abre con la clave nueva. Si el renombrado fallara, se completa al abrir.
        if fs::rename(&ruta_nueva, self.ruta_llave()).is_ok() {
            sincronizar_carpeta(&self.ruta_llave());
        }
        let farmacia = nombre_farmacia(bd);
        let r = recuperacion(&nueva, &farmacia);
        self.clave = Some(nueva);
        if let Ok(Some(sello)) = self.sello_actual() {
            let base = match antes {
                LecturaEstado::Valido { sello: s } if s.contador > sello.contador => s,
                _ => sello,
            };
            let _ = self.escribir_sello(&base);
        }
        Ok(r)
    }

    /// Cambia la contraseña ROTANDO la clave de datos. La clave de recuperación anterior deja de abrir los datos.
    pub fn cambiar_contrasena(
        &mut self,
        actual: &str,
        nueva: &str,
    ) -> ResultadoSpd<ClaveRecuperacion> {
        if self.bd.is_none() {
            return Err(ErrorSpd::bloqueado());
        }
        self.exigir_contrasena_actual(actual)?;
        self.rotar(nueva)
    }

    /// Contraseña → sin contraseña de arranque. Pide la actual. NO rota la clave (la de recuperación sigue valiendo). Si el
    /// sistema no puede proteger la clave, no cambia nada.
    pub fn quitar_contrasena(&mut self, actual: &str) -> ResultadoSpd<()> {
        let Some(clave) = self.clave.as_ref() else {
            return Err(ErrorSpd::bloqueado());
        };
        if self.modo_acceso() == Some(Modo::Sistema) {
            return Err(ErrorSpd::new(
                "Estos datos ya están abiertos sin contraseña de arranque.",
                COD_YA_SIN_CONTRASENA,
            ));
        }
        self.exigir_contrasena_actual(actual)?;
        let llave = envolver_con_protector(clave, self.protector())?;
        escribir_atomico(&self.ruta_llave(), &llave.a_bytes())?;
        Ok(())
    }

    /// Sin contraseña → contraseña. ROTA la clave: mientras estuvo sin contraseña, cualquier proceso del usuario de Windows
    /// pudo leerla. Devuelve la clave de recuperación nueva.
    pub fn poner_contrasena(&mut self, nueva: &str) -> ResultadoSpd<ClaveRecuperacion> {
        if self.bd.is_none() {
            return Err(ErrorSpd::bloqueado());
        }
        if self.modo_acceso() == Some(Modo::Contrasena) {
            return Err(ErrorSpd::new(
                "Estos datos ya tienen contraseña de arranque. Para cambiarla usa «Cambiar contraseña».",
                COD_YA_CON_CONTRASENA,
            ));
        }
        self.rotar(nueva)
    }

    // ───────────────────────────── estado (marcha atrás) ─────────────────────────────

    fn sello_actual(&self) -> ResultadoSpd<Option<Sello>> {
        match (&self.op.sello, &self.bd) {
            (Some(f), Some(bd)) => f(bd),
            _ => Ok(None),
        }
    }

    fn escribir_sello(&mut self, sello: &Sello) -> ResultadoSpd<()> {
        let clave = self.clave.as_ref().ok_or_else(ErrorSpd::bloqueado)?;
        escribir_estado(&self.ruta(NOMBRE_ESTADO), &clave[..], sello)?;
        self.ultimo_sello = Some(sello.clone());
        Ok(())
    }

    fn actualizar_estado(&mut self, permitir_retroceso: bool) -> ResultadoSpd<()> {
        let (Some(nuevo), Some(clave)) = (self.sello_actual()?, self.clave.as_ref()) else {
            return Ok(());
        };
        if let LecturaEstado::Valido { sello } = leer_estado(&self.ruta(NOMBRE_ESTADO), &clave[..])
        {
            if !permitir_retroceso && !debe_actualizar(&sello, &nuevo) {
                return Ok(());
            }
        }
        self.escribir_sello(&nuevo)
    }

    /// Compara el sello de la base abierta con el fichero de estado. No escribe nada.
    pub fn comprobar_estado(&self) -> ResultadoSpd<EstadoRollback> {
        let (Some(sello), Some(clave)) = (self.sello_actual()?, self.clave.as_ref()) else {
            return Ok(EstadoRollback::Ausente);
        };
        Ok(match leer_estado(&self.ruta(NOMBRE_ESTADO), &clave[..]) {
            LecturaEstado::Ausente => EstadoRollback::Ausente,
            LecturaEstado::Invalido { motivo } => EstadoRollback::Manipulado { motivo },
            LecturaEstado::Valido { sello: guardado } => {
                if evaluar_retroceso(&guardado, &sello) {
                    EstadoRollback::Retroceso {
                        guardado,
                        actual: sello,
                    }
                } else {
                    EstadoRollback::Ok
                }
            }
        })
    }

    /// Anota el sello actual. Sin `permitir_retroceso` nunca baja el contador ya anotado.
    pub fn fijar_estado(&mut self, permitir_retroceso: bool) -> ResultadoSpd<()> {
        self.actualizar_estado(permitir_retroceso)
    }

    /// Tras un cambio confirmado: anota el sello si ha avanzado desde el último que se escribió (la base ya está en disco).
    pub fn persistir(&mut self) -> ResultadoSpd<()> {
        let nuevo = self.sello_actual()?;
        if nuevo.is_none() || nuevo == self.ultimo_sello {
            return Ok(());
        }
        self.actualizar_estado(false)
    }

    // ───────────────────────────── copias y restauración ─────────────────────────────

    /// Lo que lleva una copia: `spd.db` tal cual (cifrado) y las envolturas de su clave. Abierto o no; nunca a mitad de
    /// una transacción (la base en disco es la última confirmada).
    pub fn instantanea(&self) -> ResultadoSpd<ContenidoCopia> {
        if self.bd.as_ref().is_some_and(|b| b.en_transaccion()) {
            return Err(ErrorSpd::new(
                "No se puede copiar a mitad de una operación.",
                COD_ERROR_INTERNO,
            ));
        }
        let bd = fs::read(self.ruta_bd())?;
        Ok(ContenidoCopia {
            llave: leer_opcional(&self.ruta_llave())?,
            llave_nueva: leer_opcional(&self.ruta(NOMBRE_LLAVE_NUEVA))?,
            bd,
        })
    }

    /// Fase 1 de restaurar: abre la copia en un fichero aparte con la contraseña de entonces (o el sistema, o la clave de
    /// recuperación de entonces escrita en `contrasena_copia`), migrándola si es anterior. No toca los datos actuales.
    pub fn preparar_restauracion(
        &self,
        copia: &ContenidoCopia,
        contrasena_copia: &str,
    ) -> ResultadoSpd<Restauracion> {
        let actual = self.clave.as_ref().ok_or_else(ErrorSpd::bloqueado)?;
        let tmp = self.ruta(NOMBRE_BD_RESTAURAR);
        borrar_bd(&tmp);
        escribir_atomico(&tmp, &copia.bd)?;
        let r = self
            .abrir_copia(&tmp, copia, contrasena_copia)
            .and_then(|(bd, k)| {
                // SQLCipher sólo autentica las páginas que lee: antes de usar la copia se leen TODAS.
                let mal: Option<String> = bd
                    .query_row("PRAGMA cipher_integrity_check", [], |f| f.get(0))
                    .ok();
                let integra: String = bd
                    .query_row("PRAGMA integrity_check", [], |f| f.get(0))
                    .unwrap_or_default();
                if mal.is_some() || integra != "ok" {
                    return Err(ErrorSpd::new(
                        "La copia está dañada o ha sido modificada: no se puede restaurar.",
                        COD_FICHERO,
                    ));
                }
                Ok((bd, k))
            });
        match r {
            Ok((bd, clave)) => Ok(Restauracion {
                clave_distinta: !mismo(&clave, actual),
                ruta: tmp,
                bd: Some(bd),
            }),
            Err(e) => {
                borrar_bd(&tmp);
                Err(e)
            }
        }
    }

    fn abrir_copia(
        &self,
        tmp: &Path,
        copia: &ContenidoCopia,
        contrasena_copia: &str,
    ) -> ResultadoSpd<(Bd, ClaveDatos)> {
        let llaves: Vec<Llave> = [&copia.llave, &copia.llave_nueva]
            .into_iter()
            .filter_map(|b| b.as_ref().and_then(|b| Llave::leer(b).ok()))
            .collect();
        let mut error_envoltura: Option<ErrorSpd> = None;
        let mut error_base: Option<ErrorSpd> = None;
        for l in &llaves {
            let k = match l {
                Llave::Sistema { .. } => abrir_con_protector(l, self.protector()),
                Llave::Contrasena { .. } => abrir_con_contrasena(l, contrasena_copia),
            };
            match k {
                Ok(k) => match Bd::abrir(tmp, &k) {
                    Ok(bd) => return Ok((bd, k)),
                    Err(e) if e.codigo == COD_FICHERO => {
                        error_base.get_or_insert(e);
                    }
                    Err(e) => return Err(e),
                },
                Err(e) => {
                    error_envoltura.get_or_insert(e);
                }
            }
        }
        if let Some(e) = error_base {
            return Err(e);
        }
        let e = error_envoltura.unwrap_or_else(|| {
            ErrorSpd::new(
                "La copia no trae su fichero de claves: hace falta su clave de recuperación.",
                COD_CONTRASENA,
            )
        });
        if e.codigo == COD_PROTECTOR && contrasena_copia.is_empty() {
            let motivo = self.motivo_sistema_no_disponible();
            return Err(ErrorSpd::new(
                format!(
                    "Esta copia se hizo sin contraseña de arranque y {}. Hace falta su clave de recuperación.",
                    if motivo.is_empty() {
                        "no se puede abrir con el almacén de claves de Windows".to_string()
                    } else {
                        motivo
                    }
                ),
                "COPIA_SISTEMA_AJENA",
            ));
        }
        if ![COD_CONTRASENA, COD_CLAVE_SISTEMA, COD_PROTECTOR].contains(&e.codigo.as_str()) {
            return Err(e);
        }
        // Si no es la contraseña, se prueba como clave de recuperación (la de entonces).
        let Ok(bytes) = clave_desde_texto(contrasena_copia).map(Zeroizing::new) else {
            return Err(e);
        };
        let k = clave_desde_bytes(&bytes)?;
        match Bd::abrir(tmp, &k) {
            Ok(bd) => Ok((bd, k)),
            Err(e2) if e2.codigo == COD_FICHERO => Err(e), // clave que no abre: «contraseña incorrecta»
            Err(e2) => Err(e2),
        }
    }

    /// Fase 2: sustituye la base actual por la de la copia, recifrada con la clave de datos ACTUAL (así la contraseña y la
    /// clave de recuperación de hoy siguen valiendo). Si algo falla antes del renombrado, los datos actuales siguen.
    pub fn aplicar_restauracion(&mut self, mut r: Restauracion) -> ResultadoSpd<()> {
        let actual = clave_desde_bytes(&self.clave.as_ref().ok_or_else(ErrorSpd::bloqueado)?[..])?;
        let bd = r.bd.take().ok_or_else(ErrorSpd::bloqueado)?;
        if r.clave_distinta {
            bd.rekey(&actual)?;
        }
        bd.cerrar()?;
        if let Some(vieja) = self.bd.take() {
            let _ = vieja.cerrar();
        }
        let renombrado = fs::rename(&r.ruta, self.ruta_bd());
        sincronizar_carpeta(&self.ruta_bd());
        let bd = Bd::abrir(&self.ruta_bd(), &actual);
        match (renombrado, bd) {
            (Ok(()), Ok(bd)) => {
                self.instalar(bd, actual);
                Ok(())
            }
            (renombrado, bd) => {
                // Se vuelve a dejar abierta la base que haya en su sitio (la actual si no se llegó a renombrar).
                if let Ok(bd) = bd {
                    self.instalar(bd, actual);
                } else if let Ok(bd) = Bd::abrir(&self.ruta_bd(), &actual) {
                    self.instalar(bd, actual);
                }
                Err(renombrado.err().map(ErrorSpd::from).unwrap_or_else(|| {
                    ErrorSpd::new("No se pudo abrir la base restaurada.", COD_FICHERO)
                }))
            }
        }
    }

    // ───────────────────────────── bloquear ─────────────────────────────

    /// Anota el estado, cierra la base y borra la clave de memoria. Devuelve el error de anotar o cerrar, si lo hubo
    /// (aun así queda bloqueado).
    pub fn bloquear(&mut self) -> Option<ErrorSpd> {
        let mut error = self.persistir().err();
        if let Some(bd) = self.bd.take() {
            if let Err(e) = bd.cerrar() {
                error.get_or_insert(e);
            }
        }
        self.clave = None; // Zeroizing borra la clave
        self.ultimo_sello = None;
        error
    }
}

impl Drop for Almacen {
    fn drop(&mut self) {
        let _ = self.bloquear();
    }
}
