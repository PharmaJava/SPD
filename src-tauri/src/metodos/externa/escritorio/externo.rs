//! Port de `crearExterno` (del antiguo `src/principal/externo.ts`) para impresoras, impresión, PDF, carpeta y portapapeles.
//!
//! Todo lo que toca el sistema entra por [`Escritorio`] (la `DepsExterno` del TS): la lógica se prueba con dobles en
//! cualquier sistema y el adaptador real (Tauri + WebView2, `tauri_real.rs`) es fino.
//!  - El HTML se escribe en un fichero temporal de una carpeta propia DENTRO de los datos del programa y se BORRA
//!    siempre (lleva datos de pacientes). La página oculta no ejecuta nada ni sale a internet.
//!  - Imprimir y exportar a PDF se rechazan si el programa está bloqueado.
//!  - Si piden una impresora concreta, se comprueba que existe; no se imprime «en otra».
//!  - Ningún método lanza: todos devuelven un `Resultado` JSON.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};
use spd_servicios::contrato::{fallo, ok};

use super::logica::{
    argumentos_pdf, argumentos_print, documento_con_csp, impresora_instalada, largo_js,
    motivo_html_invalido, nombre_fichero_seguro, normalizar_opciones, recortar_js,
    ArgumentosImpresion, ArgumentosPdf,
};

pub const TIEMPO_IMPRESION: Duration = Duration::from_secs(60);
pub const TIEMPO_CARGA: Duration = Duration::from_secs(20);
pub const TEXTO_TIEMPO_CARGA: &str = "El documento tardó demasiado en cargarse.";
pub const TEXTO_TIEMPO_IMPRESION: &str = "La impresora no respondió a tiempo.";
pub const TEXTO_TIEMPO_PDF: &str = "La generación del PDF tardó demasiado.";
const MENSAJE_BLOQUEADO: &str =
    "El programa está bloqueado: introduce la contraseña de la farmacia para imprimir o exportar.";

/// Una impresora instalada (`{ name, isDefault }` de Electron).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Impresora {
    pub nombre: String,
    pub predeterminada: bool,
}

/// Resultado de mandar a imprimir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultadoImpresion {
    pub ok: bool,
    pub motivo: Option<String>,
}

/// Página oculta de impresión.
pub trait VentanaImpresion {
    /// Carga el fichero; `Err(TEXTO_TIEMPO_CARGA)` si pasa `tope`.
    fn cargar_archivo(&mut self, ruta: &Path, tope: Duration) -> Result<(), String>;
    fn imprimir(
        &mut self,
        a: &ArgumentosImpresion,
        tope: Duration,
    ) -> Result<ResultadoImpresion, String>;
    fn a_pdf(&mut self, a: &ArgumentosPdf, tope: Duration) -> Result<Vec<u8>, String>;
    fn destruir(&mut self);
}

/// Lo que el sistema pone (diálogos, impresoras, disco, portapapeles).
pub trait Escritorio: Send + Sync {
    fn crear_ventana_impresion(&self) -> Result<Box<dyn VentanaImpresion + '_>, String>;
    fn impresoras(&self) -> Result<Vec<Impresora>, String>;
    /// Diálogo de guardar con un filtro de una extensión («pdf», «csv»). `Ok(None)` = cancelado.
    fn mostrar_guardar(
        &self,
        titulo: &str,
        ruta_sugerida: &Path,
        extension: &str,
    ) -> Result<Option<PathBuf>, String>;
    /// Diálogo de carpeta. `Ok(None)` = cancelado.
    fn mostrar_carpeta(&self, titulo: &str) -> Result<Option<PathBuf>, String>;
    fn carpeta_documentos(&self) -> PathBuf;
    /// Escribe en el portapapeles. `None` = este equipo no tiene portapapeles para el programa.
    fn copiar(&self, texto: &str) -> Option<Result<(), String>>;
    fn crear_carpeta_temporal(&self) -> Result<PathBuf, String>;
    fn escribir(&self, ruta: &Path, datos: &[u8]) -> Result<(), String>;
    fn borrar_carpeta(&self, ruta: &Path) -> Result<(), String>;
    /// Abre (o trae al frente) la ventana de la mesa de luz. `None` = no hay ventanas aparte en este entorno.
    fn abrir_mesa_luz(&self) -> Option<Result<(), String>> {
        None
    }
}

/// Carga el HTML en la página oculta, ejecuta `f` y limpia SIEMPRE (página y fichero temporal).
fn con_documento<T>(
    d: &dyn Escritorio,
    html: &str,
    f: impl FnOnce(&mut dyn VentanaImpresion) -> Result<T, String>,
) -> Result<T, String> {
    let carpeta = d.crear_carpeta_temporal()?;
    let mut ventana: Option<Box<dyn VentanaImpresion + '_>> = None;
    let r = (|| {
        let fichero = carpeta.join("documento.html");
        // La CSP de impresión va dentro del documento (un `file://` no lleva cabeceras).
        d.escribir(&fichero, documento_con_csp(html).as_bytes())?;
        let v = ventana.insert(d.crear_ventana_impresion()?);
        v.cargar_archivo(&fichero, TIEMPO_CARGA)?;
        f(v.as_mut())
    })();
    if let Some(mut v) = ventana {
        v.destruir();
    }
    let _ = d.borrar_carpeta(&carpeta); // si falla, se purga al arrancar
    r
}

/// Ruta como texto para la interfaz.
fn ruta_texto(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

pub fn listar_impresoras(d: &dyn Escritorio) -> Value {
    match d.impresoras() {
        Ok(l) => ok(Value::Array(
            l.into_iter()
                .map(|i| json!({ "nombre": i.nombre, "predeterminada": i.predeterminada }))
                .collect(),
        )),
        Err(e) => fallo(
            &format!("No se pudo obtener la lista de impresoras: {e}"),
            Some("IMPRESORAS"),
        ),
    }
}

pub fn imprimir_html(
    d: &dyn Escritorio,
    desbloqueado: bool,
    html: Option<&Value>,
    opciones: Option<&Value>,
) -> Value {
    if !desbloqueado {
        return fallo(MENSAJE_BLOQUEADO, Some("BLOQUEADO"));
    }
    if let Some(m) = motivo_html_invalido(html) {
        return fallo(m, Some("IMPRESION_ENTRADA"));
    }
    let o = match normalizar_opciones(opciones) {
        Ok(o) => o,
        Err(e) => return fallo(&e, Some("IMPRESION_ENTRADA")),
    };
    let html = html.and_then(Value::as_str).unwrap_or_default();
    if let Some(imp) = &o.impresora {
        match d.impresoras() {
            Ok(l) if impresora_instalada(imp, l.iter().map(|i| i.nombre.as_str())) => {}
            Ok(_) => {
                return fallo(
                    &format!("La impresora «{imp}» no está instalada en este equipo."),
                    Some("IMPRESORA_NO_ENCONTRADA"),
                )
            }
            Err(e) => return fallo(&format!("No se pudo imprimir: {e}"), Some("IMPRESION")),
        }
    }
    let args = argumentos_print(&o);
    match con_documento(d, html, |v| v.imprimir(&args, TIEMPO_IMPRESION)) {
        Ok(r) if r.ok => ok(Value::Null),
        Ok(r) => fallo(
            &match r.motivo {
                Some(m) if !m.is_empty() => format!("No se pudo imprimir: {m}"),
                _ => "No se pudo imprimir.".into(),
            },
            Some("IMPRESION"),
        ),
        Err(e) => fallo(&format!("No se pudo imprimir: {e}"), Some("IMPRESION")),
    }
}

pub fn exportar_pdf(
    d: &dyn Escritorio,
    desbloqueado: bool,
    html: Option<&Value>,
    nombre_sugerido: Option<&Value>,
    opciones: Option<&Value>,
) -> Value {
    if !desbloqueado {
        return fallo(MENSAJE_BLOQUEADO, Some("BLOQUEADO"));
    }
    if let Some(m) = motivo_html_invalido(html) {
        return fallo(m, Some("IMPRESION_ENTRADA"));
    }
    let o = match normalizar_opciones(opciones) {
        Ok(o) => o,
        Err(e) => return fallo(&e, Some("IMPRESION_ENTRADA")),
    };
    let html = html.and_then(Value::as_str).unwrap_or_default();
    let r = (|| -> Result<Option<PathBuf>, String> {
        let sugerida = d
            .carpeta_documentos()
            .join(nombre_fichero_seguro(nombre_sugerido, "pdf"));
        let Some(sel) = d.mostrar_guardar("Guardar como PDF", &sugerida, "pdf")? else {
            return Ok(None);
        };
        let texto = ruta_texto(&sel);
        let ruta = if texto.to_ascii_lowercase().ends_with(".pdf") {
            sel
        } else {
            PathBuf::from(texto + ".pdf")
        };
        let args = argumentos_pdf(o.ancho_mm, o.alto_mm);
        let pdf = con_documento(d, html, |v| v.a_pdf(&args, TIEMPO_IMPRESION))?;
        if pdf.len() < 100 {
            return Err(VACIO.into());
        }
        d.escribir(&ruta, &pdf)?;
        Ok(Some(ruta))
    })();
    match r {
        Ok(None) => ok(Value::Null),
        Ok(Some(ruta)) => ok(json!({ "ruta": ruta_texto(&ruta) })),
        Err(e) if e == VACIO => fallo(VACIO, Some("PDF")),
        Err(e) => fallo(&format!("No se pudo guardar el PDF: {e}"), Some("PDF")),
    }
}
const VACIO: &str = "El PDF generado está vacío.";

/// Tope del CSV (la lista de pedido de una farmacia cabe de sobra).
pub const MAX_CSV: usize = 1_000_000;

/// Guarda un texto CSV (la lista de pedido para el programa de gestión) donde elija la persona. Como el PDF: se
/// rechaza con el programa bloqueado y no se escribe nada si se cancela.
pub fn guardar_csv(
    d: &dyn Escritorio,
    desbloqueado: bool,
    texto: Option<&Value>,
    nombre_sugerido: Option<&Value>,
) -> Value {
    if !desbloqueado {
        return fallo(MENSAJE_BLOQUEADO, Some("BLOQUEADO"));
    }
    let texto = match texto {
        Some(Value::String(s)) if !s.trim().is_empty() && s.len() <= MAX_CSV => s,
        _ => return fallo("No hay ninguna lista que guardar.", Some("TEXTO_NO_VALIDO")),
    };
    let r = (|| -> Result<Option<PathBuf>, String> {
        let sugerida = d
            .carpeta_documentos()
            .join(nombre_fichero_seguro(nombre_sugerido, "csv"));
        let Some(sel) = d.mostrar_guardar("Guardar la lista como CSV", &sugerida, "csv")? else {
            return Ok(None);
        };
        let t = ruta_texto(&sel);
        let ruta = if t.to_ascii_lowercase().ends_with(".csv") {
            sel
        } else {
            PathBuf::from(t + ".csv")
        };
        d.escribir(&ruta, texto.as_bytes())?;
        Ok(Some(ruta))
    })();
    match r {
        Ok(None) => ok(Value::Null),
        Ok(Some(ruta)) => ok(json!({ "ruta": ruta_texto(&ruta) })),
        Err(e) => fallo(&format!("No se pudo guardar el CSV: {e}"), Some("CSV")),
    }
}

pub fn elegir_carpeta(d: &dyn Escritorio, titulo: Option<&Value>) -> Value {
    let t = match titulo {
        Some(Value::String(s)) if !spd_dominio::js::trim_js(s).is_empty() => recortar_js(s, 120),
        _ => "Elegir carpeta",
    };
    match d.mostrar_carpeta(t) {
        Ok(sel) => ok(sel.map_or(Value::Null, |p| Value::String(ruta_texto(&p)))),
        Err(e) => fallo(
            &format!("No se pudo abrir el selector de carpetas: {e}"),
            Some("CARPETA"),
        ),
    }
}

/// `abrirMesaLuz()`: ventana aparte, sin acceso al programa (no puede pedir datos), que dibuja sólo la cuadrícula.
pub fn abrir_mesa_luz(d: &dyn Escritorio) -> Value {
    match d.abrir_mesa_luz() {
        None => fallo(
            "Aquí no se pueden abrir ventanas aparte: abre la mesa de luz en otra pestaña.",
            Some("NO_DISPONIBLE"),
        ),
        Some(Ok(())) => ok(Value::Null),
        Some(Err(e)) => fallo(
            &format!("No se pudo abrir la mesa de luz: {e}"),
            Some("MESA_LUZ"),
        ),
    }
}

pub fn copiar_al_portapapeles(d: &dyn Escritorio, texto: Option<&Value>) -> Value {
    let texto = match texto {
        Some(Value::String(s)) if !s.is_empty() && largo_js(s) <= 5000 => s,
        _ => return fallo("Texto no válido para copiar.", Some("TEXTO_NO_VALIDO")),
    };
    match d.copiar(texto) {
        None => fallo(
            "Este equipo no permite copiar desde el programa.",
            Some("NO_DISPONIBLE"),
        ),
        Some(Ok(())) => ok(Value::Null),
        Some(Err(e)) => fallo(&format!("No se pudo copiar: {e}"), Some("COPIAR")),
    }
}

#[cfg(test)]
#[path = "pruebas_externo.rs"]
mod pruebas;
