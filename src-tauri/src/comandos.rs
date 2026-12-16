//! Comando único de la interfaz. Mismo contrato que el `window.spd` de Electron: siempre devuelve un `Resultado`
//! (nunca un error de Tauri), de modo que la interfaz no recibe rechazos.

use std::panic::{catch_unwind, AssertUnwindSafe};

use serde_json::Value;
use spd_servicios::contrato::fallo;
use spd_servicios::error::COD_ERROR_INTERNO;
use tauri::Manager;

use crate::arg::COD_ARGUMENTOS;
use crate::estado::EstadoApp;
use crate::metodos::{self, no_implementado};

/// Máximo de argumentos de un método (como el preload de Electron).
pub const MAX_ARGUMENTOS: usize = 8;

/// Fallo genérico de un error inesperado (pánico): sin detalles internos hacia la interfaz.
pub fn error_interno() -> Value {
    fallo("Error interno del programa.", Some(COD_ERROR_INTERNO))
}

/// Ejecuta `f`; si entra en pánico, devuelve [`error_interno`] en vez de propagarlo.
pub fn proteger(f: impl FnOnce() -> Value) -> Value {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| error_interno())
}

/// Lo que hace `invocar`, sin Tauri (para probarlo): valida el método y los argumentos y despacha al grupo.
pub fn invocar_en(estado: &EstadoApp, metodo: &Value, args: Option<&Value>) -> Value {
    let args: &[Value] = match args {
        None | Some(Value::Null) => &[],
        Some(Value::Array(a)) => a,
        Some(_) => return fallo("Los argumentos deben ser una lista.", Some(COD_ARGUMENTOS)),
    };
    if args.len() > MAX_ARGUMENTOS {
        return fallo("Demasiados argumentos.", Some(COD_ARGUMENTOS));
    }
    let metodo = match metodo.as_str() {
        Some(m) if metodos::es_metodo(m) => m,
        _ => return no_implementado(),
    };
    proteger(|| metodos::despachar(estado, metodo, args).unwrap_or_else(no_implementado))
}

/// Despacha `metodo` del contrato con sus argumentos posicionales. Corre fuera del hilo de la interfaz.
#[tauri::command]
pub async fn invocar(app: tauri::AppHandle, metodo: Value, args: Option<Value>) -> Value {
    let tarea = tauri::async_runtime::spawn_blocking(move || match app.try_state::<EstadoApp>() {
        Some(estado) => invocar_en(&estado, &metodo, args.as_ref()),
        None => error_interno(),
    });
    tarea.await.unwrap_or_else(|_| error_interno())
}

/// Actividad del usuario en la ventana (teclado, ratón, toque): reinicia el reloj del bloqueo por inactividad. La
/// interfaz la manda como mucho una vez por segundo; aquí sólo se anota (no toca la base).
#[tauri::command]
pub fn actividad(app: tauri::AppHandle) {
    if let Some(v) = app.try_state::<std::sync::Arc<crate::inactividad::Inactividad>>() {
        v.actividad();
    }
}
