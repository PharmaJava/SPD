//! Adaptador real de [`Escritorio`] con Tauri: diálogos (plugin dialog, sólo desde Rust), portapapeles (`arboard`),
//! ficheros temporales de impresión y la página oculta (WebView2 en Windows; en otro sistema, un fallo claro).

use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::time::Duration;

use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;

use super::externo::{Escritorio, Impresora, VentanaImpresion};

/// Prefijo de las carpetas temporales de impresión (se purgan al arrancar).
pub const PREFIJO_TEMPORAL: &str = "spd-impresion-";
#[cfg(not(windows))]
const SOLO_WINDOWS: &str =
    "Imprimir, exportar a PDF y ver las impresoras sólo está disponible en Windows.";

pub struct EscritorioTauri {
    app: AppHandle,
    /// `…/impresion-tmp` dentro de los datos del programa (no en la carpeta temporal compartida del sistema).
    carpeta_impresion: PathBuf,
}

impl EscritorioTauri {
    pub fn new(app: AppHandle, carpeta_impresion: PathBuf) -> Self {
        EscritorioTauri {
            app,
            carpeta_impresion,
        }
    }

    fn principal(&self) -> Option<tauri::WebviewWindow> {
        self.app.get_webview_window("principal")
    }
}

/// Borra los restos de impresiones anteriores (si el programa se cerró a mitad). Se llama al arrancar.
pub fn purgar_temporales_impresion(carpeta: &Path) -> usize {
    let mut n = 0;
    if let Ok(l) = std::fs::read_dir(carpeta) {
        for e in l.flatten() {
            if e.file_name()
                .to_string_lossy()
                .starts_with(PREFIJO_TEMPORAL)
            {
                let _ = std::fs::remove_dir_all(e.path());
                n += 1;
            }
        }
    }
    n
}

fn texto(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Crea `carpeta` y dentro una carpeta nueva de uso exclusivo (0700 en Unix).
pub fn crear_carpeta_exclusiva(carpeta: &Path) -> Result<PathBuf, String> {
    crear_carpeta_exclusiva_con(carpeta, PREFIJO_TEMPORAL)
}

/// Como [`crear_carpeta_exclusiva`], con el prefijo dado (el actualizador usa `spd-actualizacion-`).
pub fn crear_carpeta_exclusiva_con(carpeta: &Path, prefijo: &str) -> Result<PathBuf, String> {
    std::fs::create_dir_all(carpeta).map_err(texto)?;
    let semilla = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    for i in 0..100u32 {
        let c = carpeta.join(format!("{prefijo}{}-{semilla:x}-{i}", std::process::id()));
        #[cfg(unix)]
        let b = {
            let mut b = std::fs::DirBuilder::new();
            std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
            b
        };
        // En Windows la carpeta hereda los permisos de la carpeta de datos del usuario.
        #[cfg(not(unix))]
        let b = std::fs::DirBuilder::new();
        match b.create(&c) {
            Ok(()) => return Ok(c),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(texto(e)),
        }
    }
    Err("No se pudo crear la carpeta temporal.".into())
}

impl Escritorio for EscritorioTauri {
    fn abrir_mesa_luz(&self) -> Option<Result<(), String>> {
        // La ventana «mesa-luz» NO está en ninguna capacidad (capabilities/default.json sólo nombra «principal»):
        // no puede llamar al programa ni pedir datos. Recibe el dibujo de la ventana principal por BroadcastChannel.
        if let Some(v) = self.app.get_webview_window("mesa-luz") {
            return Some(v.set_focus().map_err(texto));
        }
        Some(
            tauri::WebviewWindowBuilder::new(
                &self.app,
                "mesa-luz",
                tauri::WebviewUrl::App("index.html#/mesa-luz".into()),
            )
            .title("Mesa de luz")
            .inner_size(1024.0, 768.0)
            .build()
            .map(|_| ())
            .map_err(texto),
        )
    }

    fn crear_ventana_impresion(&self) -> Result<Box<dyn VentanaImpresion + '_>, String> {
        #[cfg(windows)]
        {
            Ok(Box::new(ventana_windows::VentanaWebView2::new(
                self.app.clone(),
            )))
        }
        #[cfg(not(windows))]
        {
            Err(SOLO_WINDOWS.into())
        }
    }

    fn impresoras(&self) -> Result<Vec<Impresora>, String> {
        #[cfg(windows)]
        {
            super::win::impresoras().map(|l| {
                l.into_iter()
                    .map(|(nombre, predeterminada)| Impresora {
                        nombre,
                        predeterminada,
                    })
                    .collect()
            })
        }
        #[cfg(not(windows))]
        {
            Err(SOLO_WINDOWS.into())
        }
    }

    fn mostrar_guardar(
        &self,
        titulo: &str,
        ruta_sugerida: &Path,
        extension: &str,
    ) -> Result<Option<PathBuf>, String> {
        let mut d = self
            .app
            .dialog()
            .file()
            .set_title(titulo)
            .add_filter(extension.to_uppercase(), &[extension]);
        if let Some(dir) = ruta_sugerida.parent() {
            d = d.set_directory(dir);
        }
        if let Some(n) = ruta_sugerida.file_name() {
            d = d.set_file_name(n.to_string_lossy());
        }
        if let Some(v) = self.principal() {
            d = d.set_parent(&v);
        }
        d.blocking_save_file()
            .map(|p| p.into_path().map_err(texto))
            .transpose()
    }

    fn mostrar_carpeta(&self, titulo: &str) -> Result<Option<PathBuf>, String> {
        let mut d = self
            .app
            .dialog()
            .file()
            .set_title(titulo)
            .set_can_create_directories(true);
        if let Some(v) = self.principal() {
            d = d.set_parent(&v);
        }
        d.blocking_pick_folder()
            .map(|p| p.into_path().map_err(texto))
            .transpose()
    }

    fn carpeta_documentos(&self) -> PathBuf {
        self.app
            .path()
            .document_dir()
            .or_else(|_| self.app.path().home_dir())
            .unwrap_or_default()
    }

    fn copiar(&self, t: &str) -> Option<Result<(), String>> {
        let mut c = arboard::Clipboard::new().ok()?;
        Some(c.set_text(t).map_err(texto))
    }

    fn crear_carpeta_temporal(&self) -> Result<PathBuf, String> {
        crear_carpeta_exclusiva(&self.carpeta_impresion)
    }

    fn escribir(&self, ruta: &Path, datos: &[u8]) -> Result<(), String> {
        std::fs::write(ruta, datos).map_err(texto)
    }

    fn borrar_carpeta(&self, ruta: &Path) -> Result<(), String> {
        std::fs::remove_dir_all(ruta).map_err(texto)
    }
}

/// Espera la respuesta de una operación de WebView2 (llega por un canal desde el hilo de la interfaz).
#[cfg(windows)]
fn esperar<T>(
    rx: &std::sync::mpsc::Receiver<Result<T, String>>,
    tope: Duration,
    texto_tiempo: &str,
) -> Result<T, String> {
    rx.recv_timeout(tope)
        .map_err(|_| texto_tiempo.to_string())?
}

#[cfg(windows)]
mod ventana_windows {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::mpsc;
    use std::time::Duration;

    use tauri::webview::{NewWindowResponse, PageLoadEvent, PermissionResponse};
    use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

    use super::super::externo::{
        ResultadoImpresion, VentanaImpresion, TEXTO_TIEMPO_CARGA, TEXTO_TIEMPO_IMPRESION,
        TEXTO_TIEMPO_PDF,
    };
    use super::super::logica::{ArgumentosImpresion, ArgumentosPdf};
    use super::super::win;
    use super::{esperar, texto};

    static SIGUIENTE: AtomicU64 = AtomicU64::new(1);

    /// Ventana oculta: sin scripts (`IsScriptEnabled = false`), sin menú ni herramientas, sin permisos ni descargas,
    /// y sólo puede estar en `about:blank` o en el fichero temporal. El documento lleva además su CSP (`<meta>`).
    /// Su etiqueta no está en ninguna capacidad: no puede llamar a ningún comando.
    pub struct VentanaWebView2 {
        app: AppHandle,
        ventana: Option<WebviewWindow>,
        carpeta: Option<PathBuf>,
    }

    impl VentanaWebView2 {
        pub fn new(app: AppHandle) -> Self {
            VentanaWebView2 {
                app,
                ventana: None,
                carpeta: None,
            }
        }

        fn ventana(&self) -> Result<&WebviewWindow, String> {
            self.ventana
                .as_ref()
                .ok_or_else(|| "El documento no está cargado.".to_string())
        }
    }

    impl VentanaImpresion for VentanaWebView2 {
        fn cargar_archivo(&mut self, ruta: &Path, tope: Duration) -> Result<(), String> {
            let url = Url::from_file_path(ruta)
                .map_err(|_| "Ruta del documento no válida.".to_string())?;
            self.carpeta = ruta.parent().map(Path::to_path_buf);
            let (tx, rx) = mpsc::channel::<Result<(), String>>();
            let tx_carga = tx.clone();
            let etiqueta = format!("impresion-{}", SIGUIENTE.fetch_add(1, Ordering::Relaxed));
            let en_blanco = Url::parse("about:blank").map_err(texto)?;
            let v = WebviewWindowBuilder::new(&self.app, etiqueta, WebviewUrl::External(en_blanco))
                .visible(false)
                .focused(false)
                .skip_taskbar(true)
                .inner_size(900.0, 1200.0)
                .incognito(true)
                .devtools(false)
                .browser_accelerator_keys(false)
                .on_navigation(|u| u.as_str() == "about:blank" || u.scheme() == "file")
                .on_new_window(|_, _| NewWindowResponse::Deny)
                .on_permission_request(|_, _| PermissionResponse::Deny)
                .on_download(|_, _| false)
                .on_page_load(move |_, p| {
                    if p.event() == PageLoadEvent::Finished && p.url().scheme() == "file" {
                        let _ = tx_carga.send(Ok(()));
                    }
                })
                .build()
                .map_err(texto)?;
            let destino = url.to_string();
            let r = v.with_webview(move |pw| {
                if let Err(e) = win::preparar_y_navegar(&pw.controller(), &destino) {
                    let _ = tx.send(Err(e));
                }
            });
            self.ventana = Some(v);
            r.map_err(texto)?;
            super::esperar(&rx, tope, TEXTO_TIEMPO_CARGA)
        }

        fn imprimir(
            &mut self,
            a: &ArgumentosImpresion,
            tope: Duration,
        ) -> Result<ResultadoImpresion, String> {
            let mut a = a.clone();
            let mut copias = 1;
            if !a.silenciosa {
                // Diálogo propio del sistema (elige impresora y copias); después se imprime sin otro diálogo y se sabe
                // cuándo termina, para borrar el temporal.
                let padre = self
                    .app
                    .get_webview_window("principal")
                    .and_then(|w| w.hwnd().ok())
                    .map_or(0, |h| h.0 as isize);
                match win::dialogo_impresora(padre, a.impresora.as_deref())? {
                    None => {
                        return Ok(ResultadoImpresion {
                            ok: false,
                            motivo: Some("se canceló".into()),
                        })
                    }
                    Some((nombre, n)) => {
                        a.impresora = Some(nombre);
                        copias = n;
                    }
                }
            }
            let (tx, rx) = mpsc::channel();
            self.ventana()?
                .with_webview(move |pw| {
                    let fin = tx.clone();
                    if let Err(e) =
                        win::imprimir(&pw.controller(), &pw.environment(), &a, copias, move |r| {
                            let _ = fin.send(r);
                        })
                    {
                        let _ = tx.send(Err(e));
                    }
                })
                .map_err(texto)?;
            esperar(&rx, tope, TEXTO_TIEMPO_IMPRESION)
        }

        fn a_pdf(&mut self, a: &ArgumentosPdf, tope: Duration) -> Result<Vec<u8>, String> {
            let carpeta = self
                .carpeta
                .clone()
                .ok_or_else(|| "El documento no está cargado.".to_string())?;
            let salida = carpeta.join("documento.pdf");
            let (tx, rx) = mpsc::channel();
            let a = a.clone();
            let destino = salida.clone();
            self.ventana()?
                .with_webview(move |pw| {
                    let fin = tx.clone();
                    if let Err(e) = win::a_pdf(
                        &pw.controller(),
                        &pw.environment(),
                        &a,
                        &destino,
                        move |r| {
                            let _ = fin.send(r);
                        },
                    ) {
                        let _ = tx.send(Err(e));
                    }
                })
                .map_err(texto)?;
            esperar(&rx, tope, TEXTO_TIEMPO_PDF)?;
            std::fs::read(&salida).map_err(texto)
        }

        fn destruir(&mut self) {
            if let Some(v) = self.ventana.take() {
                let _ = v.destroy();
            }
        }
    }
}
