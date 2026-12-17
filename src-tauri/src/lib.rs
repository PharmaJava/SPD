//! SPD — backend en Rust (Tauri 2). La interfaz Svelte sólo habla con los comandos `invocar` y `actividad`.

pub mod arg;
pub mod comandos;
pub mod contexto_app;
pub mod estado;
pub mod inactividad;
pub mod metodos;
pub mod planificador;
pub mod ventana;

#[cfg(test)]
mod pruebas;
#[cfg(test)]
mod pruebas_acceso;
#[cfg(test)]
mod pruebas_recorrido;

use std::sync::Arc;

use tauri::{Emitter, Manager};

use crate::estado::EstadoApp;
use crate::metodos::externa::actualizador::{
    plataforma_actual, ruta_preferencias, tauri_real::SistemaTauri, DepsAplicacion,
    ESPERA_AL_ARRANCAR,
};
use crate::metodos::externa::escritorio::tauri_real::{
    purgar_temporales_impresion, EscritorioTauri,
};
use crate::metodos::externa::red;
use spd_servicios::http::{ClienteHttp, ClienteReqwest};

/// `bloqueoMinutos` de los ajustes (None si no se pueden leer: se queda el plazo que había).
fn plazo_bloqueo(app: &tauri::AppHandle) -> Option<serde_json::Value> {
    let estado = app.try_state::<EstadoApp>()?;
    let r = metodos::despachar(&estado, "obtenerAjustes", &[])?;
    (r["ok"] == true).then(|| r["datos"]["bloqueoMinutos"].clone())
}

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
        // Diálogos de guardar y de carpeta: sólo los usa Rust; la capacidad no concede ningún permiso del plugin.
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let ruta = app.path().app_data_dir()?;
            let version = app.package_info().version.to_string();
            app.manage(EstadoApp::new(ruta.clone(), version));

            // Impresión: carpeta temporal propia dentro de los datos; se limpian los restos de un cierre a mitad.
            let carpeta_impresion = ruta.join("impresion-tmp");
            purgar_temporales_impresion(&carpeta_impresion);
            app.state::<EstadoApp>().externa().escritorio.plataforma = Some(Arc::new(
                EscritorioTauri::new(app.handle().clone(), carpeta_impresion),
            ));

            // Red: CIMA y actualizador con un mismo cliente (sin redirecciones automáticas). Si este equipo no puede
            // hacer HTTPS, CIMA responde «no disponible» y el actualizador no se conecta.
            match ClienteReqwest::new() {
                Ok(c) => {
                    let http: Arc<dyn ClienteHttp> = Arc::new(c);
                    let deps = DepsAplicacion {
                        sistema: SistemaTauri {
                            app: app.handle().clone(),
                        },
                        http: Arc::clone(&http),
                        ruta_preferencias: ruta_preferencias(&ruta),
                        carpeta_temporal: std::env::temp_dir(),
                        version: app.package_info().version.to_string(),
                        plataforma: plataforma_actual().to_string(),
                    };
                    let estado = app.state::<EstadoApp>();
                    let mut g = estado.externa();
                    g.red.http = Some(http);
                    g.red.actualizador = Some(Arc::new(deps));
                }
                Err(e) => eprintln!("[spd] red: {e}"),
            }

            // Ventana principal, creada aquí (no desde la configuración) para engancharle la política de seguridad.
            let conf = app
                .config()
                .app
                .windows
                .iter()
                .find(|w| w.label == "principal")
                .cloned()
                .ok_or("falta la ventana «principal» en tauri.conf.json")?;
            ventana::endurecer(
                tauri::WebviewWindowBuilder::from_config(app.handle(), &conf)?,
                ventana::url_base(app.handle()),
            )
            .build()?;

            // Bloqueo por inactividad: bloquea y avisa a la interfaz (evento `spd:estado`).
            let (h1, h2) = (app.handle().clone(), app.handle().clone());
            app.manage(inactividad::arrancar(
                move || plazo_bloqueo(&h1),
                move || {
                    if let Some(e) = h2.try_state::<EstadoApp>() {
                        if let Err(err) = metodos::sistema::bloquear_por_inactividad(&e) {
                            eprintln!("bloqueo por inactividad: {}", err.codigo);
                        }
                    }
                    let _ = h2.emit_to("principal", inactividad::EVENTO_ESTADO, ());
                },
            ));

            // Copia automática diaria (sólo si hay carpeta de copias configurada).
            let h3 = app.handle().clone();
            planificador::arrancar(move || match h3.try_state::<EstadoApp>() {
                Some(e) => metodos::sistema::crear_copia_automatica(&e),
                None => Err(spd_servicios::error::ErrorSpd::new(
                    "El programa aún no ha arrancado.",
                    "COPIA",
                )),
            });

            // Comprobación de actualizaciones al arrancar (si está activada): sólo en la versión instalada, con unos
            // segundos de margen, en su propio hilo y sin enseñar errores. Nunca bloquea el arranque ni la base.
            if !tauri::is_dev() {
                let h4 = app.handle().clone();
                let _ = std::thread::Builder::new()
                    .name("spd-actualizaciones".into())
                    .spawn(move || {
                        std::thread::sleep(ESPERA_AL_ARRANCAR);
                        if let Some(e) = h4.try_state::<EstadoApp>() {
                            red::comprobar_al_arrancar(&e);
                        }
                    });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            comandos::invocar,
            comandos::actividad
        ])
        .run(tauri::generate_context!())
        .expect("no se pudo arrancar SPD");
}
