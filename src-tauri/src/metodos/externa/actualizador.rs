//! Adaptador del actualizador para la aplicación: lo que en `main.ts` eran las dependencias de `crearActualizador`
//! (preferencias en un JSON, diálogos, copia previa, carpeta temporal, lanzar el instalador y salir).
//!
//! La lógica y las reglas de seguridad están en `spd_servicios::actualizador`; aquí sólo se conecta con el sistema.
//! Lo que necesita Tauri entra por [`Sistema`] (diálogos, estado de la aplicación, lanzar, salir), así el resto del
//! adaptador (ficheros, textos, orden del cierre) se prueba con dobles en cualquier sistema.
//!
//! Decisiones (ver docs/MIGRACION-TAURI.md):
//!  - Preferencias en `actualizaciones.json` dentro de la carpeta de datos y FUERA de la base cifrada (se necesitan
//!    antes de desbloquear), escritas con `fs_atomico` (en el TS, `writeFile` sin más). No llevan datos de nadie.
//!  - Los diálogos tienen los textos del TS. El primer botón es el predeterminado de Windows (TaskDialog): se pone
//!    primero el botón SEGURO («Más tarde», «Cancelar»), que era el `defaultId`/`cancelId` de Electron. Cerrar el
//!    diálogo o un resultado inesperado cuenta como el botón seguro: nada se instala sin pulsar «Instalar ahora».
//!  - Antes de lanzar el instalador se bloquea y se cierra la base (`servicios.cerrar()` del TS: bloqueo total
//!    «cierre del programa»), con tope de 8 s. Si el instalador no arranca, SPD NO se cierra (el TS salía igual): se
//!    queda bloqueado y se avisa a la interfaz.

use std::fs::OpenOptions;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use spd_dominio::actualizaciones::PreferenciasActualizacion;
use spd_servicios::actualizador::{notas_para_dialogo, Decision, DepsActualizador};
use spd_servicios::error::ResultadoSpd;
use spd_servicios::fs_atomico::escribir_atomico;
use spd_servicios::http::ClienteHttp;

use super::escritorio::tauri_real::crear_carpeta_exclusiva_con;

pub const FICHERO_PREFERENCIAS: &str = "actualizaciones.json";
pub const PREFIJO_DESCARGA: &str = "spd-actualizacion-";
pub const TITULO: &str = "Actualización de SPD";
pub const BOTON_INSTALAR: &str = "Instalar ahora";
pub const BOTON_LUEGO: &str = "Más tarde";
pub const BOTON_IGNORAR: &str = "No volver a avisar de esta versión";
pub const BOTON_CERRAR_E_INSTALAR: &str = "Cerrar SPD e instalar";
pub const BOTON_CANCELAR: &str = "Cancelar";
/// Tope para cerrar la base antes de lanzar el instalador (el `setTimeout(…, 8000)` del TS).
pub const TIEMPO_CIERRE: Duration = Duration::from_secs(8);
/// Espera antes de la comprobación al arrancar (el `setTimeout(…, 20_000)` de `main.ts`).
pub const ESPERA_AL_ARRANCAR: Duration = Duration::from_secs(20);

/// `process.platform`: `"win32"` sólo en Windows (el actualizador sólo instala allí).
pub fn plataforma_actual() -> &'static str {
    if cfg!(windows) {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        std::env::consts::OS
    }
}

/// Texto del diálogo «hay una versión nueva» (`message` + `detail` de Electron, en un solo texto).
pub fn texto_pregunta(version_actual: &str, version_nueva: &str, notas: &str) -> String {
    format!(
        "Hay una versión nueva de SPD: {version_nueva} (tienes la {version_actual}).\n\n{}\n\nSi aceptas: se hará una copia de seguridad de tus datos, se descargará el instalador desde github.com/PharmaJava/SPD, se comprobará su suma SHA-256 y sólo entonces se te pedirá cerrar SPD para instalarlo.",
        notas_para_dialogo(notas, 1200)
    )
}

/// Texto del diálogo de cierre antes de instalar.
pub fn texto_cierre(version: &str) -> String {
    format!(
        "Descarga de la versión {version} verificada.\n\nPara instalarla hay que cerrar SPD ahora. Guarda lo que estés haciendo. Antes de instalar se hará una copia de seguridad («antes de actualizar a v{version}»)."
    )
}

/// Botones del aviso: el primero es el predeterminado (Intro) y debe ser el seguro.
pub const BOTONES_PREGUNTA: [&str; 3] = [BOTON_LUEGO, BOTON_INSTALAR, BOTON_IGNORAR];
/// Botones del cierre: el primero (predeterminado) es «Cancelar».
pub const BOTONES_CIERRE: [&str; 2] = [BOTON_CANCELAR, BOTON_CERRAR_E_INSTALAR];

/// Botón pulsado → decisión. Sólo «Instalar ahora» instala; cerrar el diálogo o cualquier otra cosa es «Más tarde».
pub fn decision_de(boton: Option<&str>) -> Decision {
    match boton {
        Some(BOTON_INSTALAR) => Decision::Instalar,
        Some(BOTON_IGNORAR) => Decision::Ignorar,
        _ => Decision::Luego,
    }
}

/// Lo que el adaptador necesita de la aplicación (Tauri). El real es `SistemaTauri`; en pruebas, un doble.
pub trait Sistema: Send + Sync {
    /// Diálogo modal con estos botones (el primero, predeterminado). Devuelve la etiqueta pulsada; `None` = cerrado.
    fn dialogo(&self, titulo: &str, mensaje: &str, botones: &[&str]) -> Option<String>;
    /// Copia «antes de actualizar a vX» (`crearCopiaPreActualizacion`).
    fn copia_antes(&self, version: &str) -> ResultadoSpd<Option<String>>;
    /// Bloquea y cierra la base (`servicios.cerrar()`), sin esperar más de `tope`.
    fn cerrar_datos(&self, tope: Duration);
    /// Lanza el instalador desligado de SPD.
    fn lanzar(&self, ruta: &Path) -> Result<(), String>;
    /// Avisa a la interfaz de que el estado ha cambiado (p. ej., quedó bloqueado).
    fn avisar_interfaz(&self);
    /// Sale del programa.
    fn salir(&self);
}

/// Las dependencias del actualizador en la aplicación.
pub struct DepsAplicacion<S: Sistema> {
    pub sistema: S,
    pub http: Arc<dyn ClienteHttp>,
    /// `…/actualizaciones.json` en la carpeta de datos.
    pub ruta_preferencias: PathBuf,
    /// Dónde se crean las carpetas de descarga (la temporal del sistema, como `os.tmpdir()`).
    pub carpeta_temporal: PathBuf,
    pub version: String,
    pub plataforma: String,
}

fn texto(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl<S: Sistema> DepsActualizador for DepsAplicacion<S> {
    fn http(&self) -> &dyn ClienteHttp {
        self.http.as_ref()
    }

    fn plataforma(&self) -> &str {
        &self.plataforma
    }

    fn version_actual(&self) -> &str {
        &self.version
    }

    fn leer_prefs(&self) -> Result<Value, String> {
        let t = std::fs::read_to_string(&self.ruta_preferencias).map_err(texto)?;
        serde_json::from_str(&t).map_err(texto)
    }

    fn guardar_prefs(&self, p: &PreferenciasActualizacion) -> Result<(), String> {
        if let Some(c) = self.ruta_preferencias.parent() {
            std::fs::create_dir_all(c).map_err(texto)?;
        }
        let json = serde_json::to_vec(p).map_err(texto)?;
        escribir_atomico(&self.ruta_preferencias, &json).map_err(texto)
    }

    fn preguntar(&self, version_actual: &str, version_nueva: &str, notas: &str) -> Decision {
        let pulsado = self.sistema.dialogo(
            TITULO,
            &texto_pregunta(version_actual, version_nueva, notas),
            &BOTONES_PREGUNTA,
        );
        decision_de(pulsado.as_deref())
    }

    fn confirmar_cierre(&self, version_nueva: &str) -> bool {
        let pulsado = self
            .sistema
            .dialogo(TITULO, &texto_cierre(version_nueva), &BOTONES_CIERRE);
        pulsado.as_deref() == Some(BOTON_CERRAR_E_INSTALAR)
    }

    fn copia_antes(&self, version_nueva: &str) -> ResultadoSpd<Option<String>> {
        self.sistema.copia_antes(version_nueva)
    }

    fn crear_carpeta_temporal(&self) -> Result<PathBuf, String> {
        crear_carpeta_exclusiva_con(&self.carpeta_temporal, PREFIJO_DESCARGA)
    }

    fn abrir_escritura(&self, ruta: &Path) -> Result<Box<dyn Write>, String> {
        let mut o = OpenOptions::new();
        o.write(true).create_new(true); // nunca se escribe sobre un fichero que ya estuviera
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        let f = o.open(ruta).map_err(texto)?;
        Ok(Box::new(BufWriter::new(f)))
    }

    fn borrar_carpeta(&self, ruta: &Path) {
        let _ = std::fs::remove_dir_all(ruta);
    }

    fn cerrar_y_lanzar(&self, ruta_instalador: &Path) -> Result<(), String> {
        self.sistema.cerrar_datos(TIEMPO_CIERRE);
        match self.sistema.lanzar(ruta_instalador) {
            Ok(()) => {
                self.sistema.salir();
                Ok(())
            }
            Err(e) => {
                // La base ya está cerrada: la interfaz tiene que enterarse de que está bloqueado.
                self.sistema.avisar_interfaz();
                Err(e)
            }
        }
    }

    fn registrar(&self, mensaje: &str) {
        // Sin datos de pacientes: sólo códigos y detalles técnicos de red.
        eprintln!("[spd] {mensaje}");
    }
}

// ───────────────────────── Sistema real (Tauri) ─────────────────────────

pub mod tauri_real {
    use std::path::Path;
    use std::sync::mpsc;
    use std::time::Duration;

    use tauri::{AppHandle, Emitter, Manager};
    use tauri_plugin_dialog::{
        DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult,
    };

    use super::Sistema;
    use crate::estado::EstadoApp;
    use crate::metodos::sistema::{con_sistema, crear_copia_pre_actualizacion};
    use spd_servicios::error::{ErrorSpd, ResultadoSpd};

    pub struct SistemaTauri {
        pub app: AppHandle,
    }

    impl Sistema for SistemaTauri {
        fn dialogo(&self, titulo: &str, mensaje: &str, botones: &[&str]) -> Option<String> {
            let b = match botones {
                [a, b] => MessageDialogButtons::OkCancelCustom(a.to_string(), b.to_string()),
                [a, b, c] => MessageDialogButtons::YesNoCancelCustom(
                    a.to_string(),
                    b.to_string(),
                    c.to_string(),
                ),
                _ => return None,
            };
            let mut d = self
                .app
                .dialog()
                .message(mensaje)
                .title(titulo)
                .kind(MessageDialogKind::Info)
                .buttons(b);
            if let Some(v) = self.app.get_webview_window("principal") {
                d = d.parent(&v);
            }
            // Sólo cuenta una etiqueta propia; «Ok», «Yes», cerrar… no deciden nada (cuentan como el botón seguro).
            match d.blocking_show_with_result() {
                MessageDialogResult::Custom(s) if botones.contains(&s.as_str()) => Some(s),
                _ => None,
            }
        }

        fn copia_antes(&self, version: &str) -> ResultadoSpd<Option<String>> {
            match self.app.try_state::<EstadoApp>() {
                Some(e) => crear_copia_pre_actualizacion(&e, version),
                None => Err(ErrorSpd::simple("El programa aún no ha arrancado.")),
            }
        }

        fn cerrar_datos(&self, tope: Duration) {
            let app = self.app.clone();
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                if let Some(e) = app.try_state::<EstadoApp>() {
                    // Si ya estaba bloqueado no pasa nada; un error de guardado ya lo vio quien llamó antes.
                    let _ = con_sistema(&e, |s| s.bloqueo(Some("cierre del programa"), true));
                }
                let _ = tx.send(());
            });
            let _ = rx.recv_timeout(tope);
        }

        fn lanzar(&self, ruta: &Path) -> Result<(), String> {
            let mut c = std::process::Command::new(ruta);
            c.stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                const DETACHED_PROCESS: u32 = 0x0000_0008;
                const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
                c.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
            }
            c.spawn().map(drop).map_err(|e| e.to_string())
        }

        fn avisar_interfaz(&self) {
            let _ = self
                .app
                .emit_to("principal", crate::inactividad::EVENTO_ESTADO, ());
        }

        fn salir(&self) {
            self.app.exit(0);
        }
    }
}

/// `actualizaciones.json` en la carpeta de datos (fuera de la base cifrada).
pub fn ruta_preferencias(ruta_datos: &Path) -> PathBuf {
    ruta_datos.join(FICHERO_PREFERENCIAS)
}

#[cfg(test)]
#[path = "pruebas_actualizador.rs"]
mod pruebas;
