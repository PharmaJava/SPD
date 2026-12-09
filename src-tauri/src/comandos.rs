//! Comando único de la interfaz. Mismo contrato que el `window.spd` de Electron:
//! siempre devuelve un `Resultado` (nunca un error de Tauri), de modo que la interfaz no recibe rechazos.

use serde_json::{json, Value};

/// Respuesta de fallo con mensaje en español y código estable.
pub fn fallo(mensaje: &str, codigo: &str) -> Value {
    json!({ "ok": false, "error": mensaje, "codigo": codigo })
}

/// Despacha `metodo` del contrato. Por ahora todos los métodos responden «no implementado».
#[tauri::command]
pub async fn invocar(metodo: String, args: Vec<Value>) -> Value {
    let _ = (metodo, args);
    fallo("Función no disponible en esta versión.", "NO_IMPLEMENTADO")
}
