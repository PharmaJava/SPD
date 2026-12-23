//! Base de datos en disco cifrada con SQLCipher 4 (sustituye al antiguo `src/servicios/db.ts`, que usaba sql.js en memoria).
//!
//! - La clave es la clave de datos de 32 bytes, pasada CRUDA (`PRAGMA key = "x'…'"`): SQLCipher no deriva nada.
//! - Una base nueva recibe `db/schema.sql` entero (versión 3) y después las migraciones numeradas de `MIGRACIONES`.
//! - `PRAGMA foreign_keys = ON` en cada conexión.
//! - Diario clásico (`journal_mode = DELETE`): la línea `PRAGMA journal_mode = WAL` del esquema se quita. Así la base es
//!   UN fichero (sin `-wal`/`-shm` al lado que copiar o perder) y `PRAGMA rekey` trabaja sobre un único fichero.
//! - `transaccion` admite anidación con savepoints, como la del TS.

use std::cell::Cell;
use std::ops::Deref;
use std::path::Path;

use rusqlite::{Connection, OpenFlags, Params};
use zeroize::Zeroizing;

use crate::error::*;

/// `db/schema.sql`, el de la versión 3 (el mismo fichero del que salía `ESQUEMA_V1` en el TS).
pub const ESQUEMA_SQL: &str = include_str!("../../../db/schema.sql");
/// Versión que deja `db/schema.sql`.
pub const VERSION_ESQUEMA_INICIAL: i64 = 3;

/// Una migración: pasa la base de `version - 1` a `version`. Cada una va en su transacción y SÓLO añade.
#[derive(Clone, Copy)]
pub struct Migracion {
    pub version: i64,
    pub aplicar: fn(&Bd) -> ResultadoSpd<()>,
}

/// Migraciones posteriores a la versión 3, en orden y consecutivas (4, 5…). Cada una en su fichero.
pub static MIGRACIONES: &[Migracion] = &[
    crate::migracion_v4::MIGRACION_V4,
    crate::migracion_v5_residencia::MIGRACION_V5,
    crate::migracion_v6_flujo::MIGRACION_V6,
    crate::migracion_v7_tarjeta::MIGRACION_V7,
    crate::migracion_v8_correccion::MIGRACION_V8,
    crate::migracion_v9_llenado::MIGRACION_V9,
];

/// Versión de esquema de este programa.
pub fn version_esquema() -> i64 {
    version_tras(MIGRACIONES)
}

fn version_tras(migraciones: &[Migracion]) -> i64 {
    migraciones
        .last()
        .map_or(VERSION_ESQUEMA_INICIAL, |m| m.version)
}

/// Resultado de `run`: filas cambiadas y último id insertado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ejecutado {
    pub cambios: usize,
    pub ultimo_id: i64,
}

/// Conexión abierta (y desbloqueada) a la base.
pub struct Bd {
    conn: Connection,
    profundidad: Cell<u32>,
}

impl Deref for Bd {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        &self.conn
    }
}

fn pragma_clave(nombre: &str, clave: &[u8; 32]) -> Zeroizing<String> {
    let hex = Zeroizing::new(hex::encode(clave));
    Zeroizing::new(format!("PRAGMA {nombre} = \"x'{}'\";", hex.as_str()))
}

fn danada() -> ErrorSpd {
    ErrorSpd::new(
        "El fichero de datos está dañado, ha sido modificado o no corresponde a esta clave.",
        COD_FICHERO,
    )
}

/// SQLCipher sólo autentica las páginas que lee: se leen TODAS (HMAC de cada página y estructura de SQLite). Una base
/// truncada o con una página tocada se rechaza aquí, antes de usarla, en vez de fallar a mitad de una operación.
pub fn comprobar_integridad(bd: &Connection) -> ResultadoSpd<()> {
    let mal: Option<String> = bd
        .query_row("PRAGMA cipher_integrity_check", [], |f| f.get(0))
        .ok();
    let integra: String = bd
        .query_row("PRAGMA integrity_check", [], |f| f.get(0))
        .unwrap_or_default();
    if mal.is_some() || integra != "ok" {
        return Err(danada());
    }
    Ok(())
}

impl Bd {
    fn envolver(conn: Connection) -> Bd {
        Bd {
            conn,
            profundidad: Cell::new(0),
        }
    }

    /// Aplica la clave, comprueba que abre de verdad y activa las claves foráneas.
    fn desbloquear(conn: Connection, clave: Option<&[u8; 32]>) -> ResultadoSpd<Bd> {
        if let Some(k) = clave {
            conn.execute_batch(&pragma_clave("key", k))
                .map_err(|_| danada())?;
        }
        // La primera lectura es la que descifra: clave errónea o páginas manipuladas fallan aquí (NOTADB / HMAC).
        conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| {
            r.get::<_, i64>(0)
        })
        .map_err(|_| danada())?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        Ok(Bd::envolver(conn))
    }

    /// Crea una base NUEVA en `ruta` (que no debe existir) con el esquema vigente.
    pub fn crear(ruta: &Path, clave: &[u8; 32]) -> ResultadoSpd<Bd> {
        Self::crear_con(ruta, clave, MIGRACIONES)
    }

    /// `crear` con una lista de migraciones concreta (para probar el marco de migraciones).
    pub fn crear_con(ruta: &Path, clave: &[u8; 32], migraciones: &[Migracion]) -> ResultadoSpd<Bd> {
        if ruta.exists() {
            return Err(ErrorSpd::new(
                "Ya existen datos en esta carpeta.",
                COD_YA_INICIALIZADO,
            ));
        }
        let conn = Connection::open_with_flags(
            ruta,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        let bd = Self::desbloquear(conn, Some(clave))?;
        migrar_con(&bd, migraciones)?;
        Ok(bd)
    }

    /// Abre una base existente con su clave y la pone al día. Clave errónea o fichero dañado → `FICHERO_CORRUPTO`;
    /// base de una versión más nueva → `VERSION_BASE`.
    pub fn abrir(ruta: &Path, clave: &[u8; 32]) -> ResultadoSpd<Bd> {
        Self::abrir_con(ruta, clave, MIGRACIONES)
    }

    pub fn abrir_con(ruta: &Path, clave: &[u8; 32], migraciones: &[Migracion]) -> ResultadoSpd<Bd> {
        if !ruta.is_file() {
            return Err(ErrorSpd::new(
                "No hay datos creados todavía.",
                COD_NO_INICIALIZADO,
            ));
        }
        let conn = Connection::open_with_flags(
            ruta,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|_| danada())?;
        let bd = Self::desbloquear(conn, Some(clave))?;
        comprobar_integridad(&bd)?;
        if bd.version()? < 1 {
            return Err(ErrorSpd::corrupto("la base no tiene esquema"));
        }
        migrar_con(&bd, migraciones)?;
        Ok(bd)
    }

    /// Base en memoria SIN cifrar con el esquema vigente: para las pruebas de los demás servicios (como `abrirDb()`).
    pub fn en_memoria() -> ResultadoSpd<Bd> {
        let bd = Self::desbloquear(Connection::open_in_memory()?, None)?;
        migrar_con(&bd, MIGRACIONES)?;
        Ok(bd)
    }

    /// La conexión de rusqlite (también accesible por `Deref`).
    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    /// Ejecuta una o varias sentencias sin parámetros.
    pub fn exec(&self, sql: &str) -> ResultadoSpd<()> {
        Ok(self.conn.execute_batch(sql)?)
    }

    /// Ejecuta una sentencia con parámetros (port de `run`).
    pub fn run<P: Params>(&self, sql: &str, params: P) -> ResultadoSpd<Ejecutado> {
        let cambios = self.conn.execute(sql, params)?;
        Ok(Ejecutado {
            cambios,
            ultimo_id: self.conn.last_insert_rowid(),
        })
    }

    /// `PRAGMA user_version`.
    pub fn version(&self) -> ResultadoSpd<i64> {
        Ok(self
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))?)
    }

    /// ¿Hay una transacción abierta con `transaccion`?
    pub fn en_transaccion(&self) -> bool {
        self.profundidad.get() > 0
    }

    /// BEGIN/COMMIT; si `f` devuelve `Err` (o entra en pánico), ROLLBACK y se devuelve el error. Admite anidación
    /// (savepoints): un fallo interno sólo deshace lo suyo.
    pub fn transaccion<T, E>(&self, f: impl FnOnce(&Bd) -> Result<T, E>) -> Result<T, E>
    where
        E: From<ErrorSpd>,
    {
        let nivel = self.profundidad.get();
        let nombre = format!("sp{nivel}");
        let abrir = if nivel == 0 {
            "BEGIN".to_string()
        } else {
            format!("SAVEPOINT {nombre}")
        };
        self.exec(&abrir).map_err(E::from)?;
        self.profundidad.set(nivel + 1);
        let mut guarda = Guarda {
            bd: self,
            nivel,
            nombre,
            hecha: false,
        };
        let r = f(self);
        match r {
            Ok(v) => {
                let cerrar = if nivel == 0 {
                    "COMMIT".to_string()
                } else {
                    format!("RELEASE {}", guarda.nombre)
                };
                if let Err(e) = self.exec(&cerrar) {
                    return Err(E::from(e)); // la guarda deshace
                }
                guarda.hecha = true;
                self.profundidad.set(nivel);
                Ok(v)
            }
            Err(e) => Err(e), // la guarda deshace al salir
        }
    }

    /// Cambia la clave de la base (`PRAGMA rekey`): todas las páginas quedan cifradas con la clave nueva.
    pub fn rekey(&self, nueva: &[u8; 32]) -> ResultadoSpd<()> {
        if self.en_transaccion() {
            return Err(ErrorSpd::new(
                "No se puede cambiar la clave con una transacción abierta.",
                COD_ERROR_INTERNO,
            ));
        }
        self.conn.execute_batch(&pragma_clave("rekey", nueva))?;
        self.conn
            .query_row("SELECT count(*) FROM sqlite_master", [], |r| {
                r.get::<_, i64>(0)
            })?;
        Ok(())
    }

    /// Cierra la conexión.
    pub fn cerrar(self) -> ResultadoSpd<()> {
        self.conn.close().map_err(|(_, e)| ErrorSpd::from(e))
    }
}

/// Deshace la transacción (o el savepoint) si no se confirmó: por error o por pánico.
struct Guarda<'a> {
    bd: &'a Bd,
    nivel: u32,
    nombre: String,
    hecha: bool,
}

impl Drop for Guarda<'_> {
    fn drop(&mut self) {
        if self.hecha {
            return;
        }
        let sql = if self.nivel == 0 {
            "ROLLBACK".to_string()
        } else {
            format!("ROLLBACK TO {0}; RELEASE {0}", self.nombre)
        };
        let _ = self.bd.conn.execute_batch(&sql);
        self.bd.profundidad.set(self.nivel);
    }
}

/// El esquema sin `PRAGMA journal_mode = WAL` (no se puede dentro de una transacción, y se usa el diario clásico).
pub fn esquema_aplicable() -> String {
    ESQUEMA_SQL
        .lines()
        .filter(|l| {
            !l.trim()
                .to_ascii_uppercase()
                .starts_with("PRAGMA JOURNAL_MODE")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Aplica el esquema a una base vacía (`user_version = 0`) y las migraciones que falten. Cada paso en su transacción.
pub fn migrar_con(bd: &Bd, migraciones: &[Migracion]) -> ResultadoSpd<()> {
    let mut esperada = VERSION_ESQUEMA_INICIAL;
    for m in migraciones {
        esperada += 1;
        if m.version != esperada {
            return Err(ErrorSpd::new(
                format!(
                    "Las migraciones de la base no son consecutivas ({} donde tocaba {esperada}).",
                    m.version
                ),
                COD_ERROR_INTERNO,
            ));
        }
    }
    let objetivo = version_tras(migraciones);
    let mut v = bd.version()?;
    if v > objetivo {
        return Err(ErrorSpd::new(
            format!("La base de datos es de una versión más nueva ({v}) que este programa ({objetivo}). Actualiza el programa."),
            COD_VERSION_BASE,
        ));
    }
    if v == 0 {
        bd.transaccion(|bd| {
            bd.exec(&esquema_aplicable())?;
            bd.exec(&format!("PRAGMA user_version = {VERSION_ESQUEMA_INICIAL};"))
        })?;
        v = VERSION_ESQUEMA_INICIAL;
    }
    for m in migraciones.iter().filter(|m| m.version > v) {
        bd.transaccion(|bd| {
            (m.aplicar)(bd)?;
            bd.exec(&format!("PRAGMA user_version = {};", m.version))
        })?;
    }
    Ok(())
}
