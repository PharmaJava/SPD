//! Lo que los servicios necesitan del entorno: port del antiguo `src/servicios/contexto.ts`.
//!
//! El sistema real (capa Tauri) y el contexto de pruebas implementan [`Contexto`]; los servicios sólo hablan con el
//! trait, así se prueban con una base en memoria y sin ficheros. La escritura de la auditoría encadenada es UNA:
//! [`auditar_en`], la que hace `escribirAuditoria` del antiguo `src/servicios/sistema.ts`.

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{params, OptionalExtension};
use serde_json::Value;
use spd_dominio::auditoria::{crear_entrada, DatosEntrada, EntradaAuditoria, HASH_GENESIS};

use crate::bd::Bd;
use crate::contrato::UsuarioPublico;
use crate::error::{ErrorSpd, ResultadoSpd, COD_ERROR_INTERNO};
use crate::estado_local::Sello;

/// Campos que se enmascaran en la auditoría (`CAMPOS_OCULTOS` de sistema.ts).
pub const CAMPOS_OCULTOS: [&str; 6] = [
    "hash_clave",
    "pin",
    "contrasena",
    "nuevaContrasena",
    "claveRecuperacion",
    "clave",
];

/// Clave de `ajuste` donde se guarda el hash del último eslabón (`ULTIMO_HASH` de sistema.ts): borrar la última
/// entrada no rompe la cadena, pero sí descuadra este testigo.
pub const ULTIMO_HASH: &str = "auditoria_ultimo_hash";

/// Una entrada a escribir en la auditoría (`DatosAuditoria` de contexto.ts).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DatosAuditoria {
    /// 'crear' | 'modificar' | 'ver' | 'imprimir' | 'validar' …
    pub accion: String,
    /// 'paciente' | 'envase' | 'preparacion' …
    pub entidad: String,
    /// `entidadId?: string | number | null`, ya como texto (`String(n)`). Usa [`DatosAuditoria::con_id`].
    pub entidad_id: Option<String>,
    /// `None` = `undefined` (se guarda `null`, como `d.antes ?? null`).
    pub antes: Option<Value>,
    pub despues: Option<Value>,
    pub motivo: Option<String>,
    /// `usuarioId?: number | null`: `None` = no se dio (vale el de la sesión); `Some(None)` = nadie; `Some(Some(id))` =
    /// ese usuario (p. ej. quien valida sin PIN).
    pub usuario_id: Option<Option<i64>>,
}

impl DatosAuditoria {
    pub fn new(accion: impl Into<String>, entidad: impl Into<String>) -> Self {
        DatosAuditoria {
            accion: accion.into(),
            entidad: entidad.into(),
            ..Default::default()
        }
    }

    /// `entidadId`: un número se escribe como `String(n)` (los ids son enteros).
    pub fn con_id(mut self, id: impl ToString) -> Self {
        self.entidad_id = Some(id.to_string());
        self
    }

    pub fn con_antes(mut self, v: Value) -> Self {
        self.antes = Some(v);
        self
    }

    pub fn con_despues(mut self, v: Value) -> Self {
        self.despues = Some(v);
        self
    }

    pub fn con_motivo(mut self, m: impl Into<String>) -> Self {
        self.motivo = Some(m.into());
        self
    }

    /// Atribuye la entrada a `usuario` (`None` = nadie) en vez de a la sesión.
    pub fn a_nombre_de(mut self, usuario: Option<i64>) -> Self {
        self.usuario_id = Some(usuario);
        self
    }

    /// `d.usuarioId !== undefined ? d.usuarioId : sesion?.id ?? null`.
    pub fn usuario_efectivo(&self, sesion: Option<&UsuarioPublico>) -> Option<i64> {
        match self.usuario_id {
            Some(u) => u,
            None => sesion.map(|s| s.id),
        }
    }
}

/// Quién actúa en una acción que exige un farmacéutico/titular identificado (`identificarValidador`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Validador {
    pub usuario: UsuarioPublico,
    pub sesion: UsuarioPublico,
    pub sin_pin: bool,
}

/// `Contexto` de contexto.ts.
pub trait Contexto {
    /// Base abierta. `Err(bloqueado)` si el programa está bloqueado.
    fn bd(&self) -> ResultadoSpd<&Bd>;
    /// Ahora según el reloj del programa (inyectable en pruebas).
    fn ahora(&self) -> DateTime<Utc>;
    /// Usuario con sesión iniciada, o `None`.
    fn sesion(&self) -> Option<UsuarioPublico>;
    /// `identificarValidador?`: `None` si el contexto no lo implementa (entonces vale la sesión, como en el TS:
    /// `ctx.identificarValidador ? … : { usuario: sesion, sesion, sinPin: false }`).
    fn identificar_validador(&self, _validador_id: Option<f64>) -> Option<ResultadoSpd<Validador>> {
        None
    }
    /// Escribe en la auditoría encadenada. Debe llamarse DENTRO de la misma transacción que el cambio.
    fn auditar(&self, d: DatosAuditoria) -> ResultadoSpd<()>;
    /// Pide guardar (anotar el sello del estado local). Puede agrupar varias llamadas.
    fn persistir(&self);
}

/// `Date.prototype.toISOString()`: UTC con milisegundos (`2026-11-02T09:00:00.000Z`).
pub fn iso_js(fecha: DateTime<Utc>) -> String {
    fecha.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Copia de `v` con los números enteros sin `.0`, para que el JSON guardado sea el de `JSON.stringify`.
fn numeros_js(v: &Value) -> Value {
    match v {
        Value::Number(n) => match n.as_f64() {
            Some(x)
                if n.is_f64()
                    && x.is_finite()
                    && x.fract() == 0.0
                    && x.abs() < 9_007_199_254_740_992.0 =>
            {
                Value::from(x as i64)
            }
            _ => v.clone(),
        },
        Value::Array(a) => Value::Array(a.iter().map(numeros_js).collect()),
        Value::Object(o) => {
            Value::Object(o.iter().map(|(k, x)| (k.clone(), numeros_js(x))).collect())
        }
        otro => otro.clone(),
    }
}

/// `JSON.stringify(v)` (orden de claves de inserción, números como JS).
pub fn json_js(v: &Value) -> String {
    serde_json::to_string(&numeros_js(v)).unwrap_or_else(|_| "null".to_string())
}

/// Escribe una entrada de auditoría encadenada en `bd` (`escribirAuditoria` de sistema.ts): lee el último hash, crea
/// la entrada con los campos ocultos enmascarados, la inserta y actualiza el testigo [`ULTIMO_HASH`].
/// `usuario_id` ya resuelto (ver [`DatosAuditoria::usuario_efectivo`]); `momento` en ISO con milisegundos ([`iso_js`]).
pub fn auditar_en(
    bd: &Bd,
    d: &DatosAuditoria,
    usuario_id: Option<i64>,
    momento: &str,
) -> ResultadoSpd<EntradaAuditoria> {
    let ult: Option<String> = bd
        .query_row(
            "SELECT hash FROM auditoria ORDER BY id DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let e = crear_entrada(
        &DatosEntrada {
            momento: momento.to_string(),
            usuario_id,
            accion: d.accion.clone(),
            entidad: d.entidad.clone(),
            entidad_id: d.entidad_id.clone(),
            antes: d.antes.clone().unwrap_or(Value::Null),
            despues: d.despues.clone().unwrap_or(Value::Null),
            motivo: d.motivo.clone(),
            campos_ocultos: Some(CAMPOS_OCULTOS.iter().map(|c| c.to_string()).collect()),
        },
        ult.as_deref().unwrap_or(HASH_GENESIS),
    )
    .map_err(|m| ErrorSpd::new(m, COD_ERROR_INTERNO))?;
    bd.run(
        "INSERT INTO auditoria(momento,usuario_id,accion,entidad,entidad_id,antes,despues,motivo,hash_previo,hash) VALUES (?,?,?,?,?,?,?,?,?,?)",
        params![
            e.momento,
            e.usuario_id,
            e.accion,
            e.entidad,
            e.entidad_id,
            json_js(&e.antes),
            json_js(&e.despues),
            e.motivo,
            e.hash_previo,
            e.hash
        ],
    )?;
    bd.run(
        "INSERT INTO ajuste(clave,valor) VALUES (?,?) ON CONFLICT(clave) DO UPDATE SET valor = excluded.valor",
        params![ULTIMO_HASH, e.hash],
    )?;
    Ok(e)
}

/// Lee la auditoría entera en orden de id (para `verificar_cadena`). `antes`/`despues` se guardan como JSON.
pub fn leer_auditoria(bd: &Bd) -> ResultadoSpd<Vec<EntradaAuditoria>> {
    let mut st = bd.prepare(
        "SELECT momento,usuario_id,accion,entidad,entidad_id,antes,despues,motivo,hash_previo,hash FROM auditoria ORDER BY id",
    )?;
    let filas = st.query_map([], |r| {
        let json = |t: Option<String>| {
            t.and_then(|t| serde_json::from_str(&t).ok())
                .unwrap_or(Value::Null)
        };
        Ok(EntradaAuditoria {
            momento: r.get(0)?,
            usuario_id: r.get(1)?,
            accion: r.get(2)?,
            entidad: r.get(3)?,
            entidad_id: r.get(4)?,
            antes: json(r.get(5)?),
            despues: json(r.get(6)?),
            motivo: r.get(7)?,
            hash_previo: r.get(8)?,
            hash: r.get(9)?,
        })
    })?;
    Ok(filas.collect::<Result<Vec<_>, _>>()?)
}

/// Sello de la auditoría para el fichero de estado (detección de marcha atrás): id y hash de la última entrada (la
/// función `sello` que sistema.ts pasa al almacén). `None` si la base aún no tiene auditoría.
pub fn sello_auditoria(bd: &Bd) -> ResultadoSpd<Option<Sello>> {
    Ok(bd
        .query_row(
            "SELECT id, hash FROM auditoria ORDER BY id DESC LIMIT 1",
            [],
            |r| {
                Ok(Sello {
                    contador: r.get(0)?,
                    hash: r.get(1)?,
                })
            },
        )
        .optional()?)
}
