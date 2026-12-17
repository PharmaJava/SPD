//! Despachador del contrato por grupos (los de `src/servicios/metodos.ts`, con «clínica» partida en dos).
//!
//! Cada grupo vive en su fichero y sólo se toca ése: `sistema.rs`, `clinica.rs`, `preparacion.rs`, `externa.rs`, `dominio.rs`.
//!
//! ## Cómo se porta un método (ejemplo de principio a fin)
//!
//! El servicio va en `spd-servicios` (sin Tauri) y recibe un `&dyn Contexto`, así se prueba con
//! `contexto_pruebas::crear_contexto_pruebas`:
//!
//! ```ignore
//! // spd-servicios/src/pacientes.rs
//! pub fn obtener_paciente(ctx: &dyn Contexto, id: f64) -> ResultadoSpd<PacienteDto> {
//!     let bd = ctx.bd()?;
//!     let p = leer_paciente(bd, id)?;                    // ErrorSpd con su mensaje y código si no existe
//!     bd.transaccion(|bd| {
//!         ctx.auditar(DatosAuditoria::new("ver", "paciente").con_id(p.id))?;
//!         Ok::<_, ErrorSpd>(())
//!     })?;
//!     ctx.persistir();
//!     Ok(p)
//! }
//! ```
//!
//! y en el fichero del grupo se cambia `no_implementado()` por:
//!
//! ```ignore
//! "obtenerPaciente" => responder(|| {
//!     let id: f64 = arg(args, 0)?;                        // ARGUMENTOS «Falta el argumento 1.» si no viene
//!     con_contexto(estado, |ctx| pacientes::obtener_paciente(ctx, id))
//! }),
//! ```
//!
//! `responder` convierte el `ResultadoSpd<T>` en el `Resultado` JSON del TS; `con_contexto` toma la base y la sesión
//! (mutex `nucleo`), construye el `ContextoApp` y, si el servicio pidió `persistir`, anota el sello al terminar.
//! Un método que cambia el núcleo (desbloquear, iniciar sesión…) usa `estado.nucleo()` directamente.

pub mod clinica;
pub mod dominio;
pub mod externa;
pub mod preparacion;
pub mod sistema;

use serde::Serialize;
use serde_json::Value;
use spd_servicios::contrato::{a_resultado, fallo};
use spd_servicios::error::ResultadoSpd;

use crate::estado::EstadoApp;

pub use crate::arg::{arg, arg_opcional};
pub use crate::contexto_app::con_contexto;

/// Código de un método que existe en el contrato pero aún no está portado.
pub const COD_NO_IMPLEMENTADO: &str = "NO_IMPLEMENTADO";

/// Respuesta de un método aún no portado.
pub fn no_implementado() -> Value {
    fallo(
        "Función no disponible en esta versión.",
        Some(COD_NO_IMPLEMENTADO),
    )
}

/// Ejecuta `f` y devuelve su `Resultado` JSON (`{ok:true,datos}` o `{ok:false,error,codigo}`).
pub fn responder<T: Serialize>(f: impl FnOnce() -> ResultadoSpd<T>) -> Value {
    a_resultado(f())
}

/// `despachar` de un grupo.
pub type Despachador = fn(&EstadoApp, &str, &[Value]) -> Option<Value>;

/// Un grupo: nombre, sus métodos y su despachador.
pub struct Grupo {
    pub nombre: &'static str,
    pub metodos: &'static [&'static str],
    pub despachar: Despachador,
}

/// Los cinco grupos, en el orden de metodos.ts.
pub const GRUPOS: [Grupo; 5] = [
    Grupo {
        nombre: "sistema",
        metodos: sistema::METODOS,
        despachar: sistema::despachar,
    },
    Grupo {
        nombre: "clinica",
        metodos: clinica::METODOS,
        despachar: clinica::despachar,
    },
    Grupo {
        nombre: "preparacion",
        metodos: preparacion::METODOS,
        despachar: preparacion::despachar,
    },
    Grupo {
        nombre: "externa",
        metodos: externa::METODOS,
        despachar: externa::despachar,
    },
    Grupo {
        nombre: "dominio",
        metodos: dominio::METODOS,
        despachar: dominio::despachar,
    },
];

/// Todos los métodos del contrato, grupo a grupo.
pub fn todos_los_metodos() -> impl Iterator<Item = &'static str> {
    GRUPOS.iter().flat_map(|g| g.metodos.iter().copied())
}

/// ¿Es `nombre` un método del contrato? Lista blanca: `__proto__`, `constructor`… no lo son.
pub fn es_metodo(nombre: &str) -> bool {
    todos_los_metodos().any(|m| m == nombre)
}

/// Pasa `metodo` al grupo que lo declara. `None` si no es de ninguno (o su grupo no lo atiende).
pub fn despachar(estado: &EstadoApp, metodo: &str, args: &[Value]) -> Option<Value> {
    GRUPOS
        .iter()
        .find(|g| g.metodos.contains(&metodo))
        .and_then(|g| (g.despachar)(estado, metodo, args))
}
