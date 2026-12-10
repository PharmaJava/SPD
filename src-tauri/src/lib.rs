//! SPD — backend en Rust (Tauri 2). La interfaz Svelte sólo habla con el comando `invocar`.

pub mod arg;
pub mod comandos;
pub mod contexto_app;
pub mod estado;
pub mod metodos;

#[cfg(test)]
mod pruebas;

use tauri::Manager;

/// Arranca la aplicación de escritorio.
pub fn ejecutar() {
    tauri::Builder::default()
        // Una sola instancia: si se abre otra, se enfoca la que ya está en marcha.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(ventana) = app.get_webview_window("principal") {
                let _ = ventana.unminimize();
                let _ = ventana.set_focus();
            }
        }))
        .setup(|app| {
            let ruta = app.path().app_data_dir()?;
            let version = app.package_info().version.to_string();
            app.manage(estado::EstadoApp::new(ruta, version));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![comandos::invocar])
        .run(tauri::generate_context!())
        .expect("no se pudo arrancar SPD");
}
