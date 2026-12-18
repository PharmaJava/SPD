//! Grupo «Externo», parte «escritorio»: impresoras, imprimir, PDF, diálogo de carpeta y portapapeles. Sólo los
//! métodos de esta parte; el resto los atiende el otro submódulo.
//!
//!  - `logica`: validación de opciones, nombres de PDF y tamaños (puro, probado en cualquier sistema).
//!  - `externo`: los métodos sobre el rasgo [`externo::Escritorio`] (probados con dobles).
//!  - `tauri_real`: el adaptador real (diálogos, portapapeles, ficheros temporales, página oculta).
//!  - `win`: impresoras, impresión y PDF con WebView2 (sólo Windows).

pub mod externo;
pub mod logica;
pub mod tauri_real;
#[cfg(windows)]
pub mod win;

use std::sync::Arc;

use serde_json::Value;

use crate::estado::EstadoApp;
use crate::metodos::no_implementado;

/// Estado propio de esta parte (dentro del mutex `EstadoApp::externa`).
#[derive(Default)]
pub struct EstadoEscritorio {
    /// El sistema real; lo pone `lib.rs` al arrancar. Sin él (pruebas sin Tauri) los métodos no están disponibles.
    pub plataforma: Option<Arc<dyn externo::Escritorio>>,
}

/// Atiende `metodo` si es de esta parte (`None` si no lo es).
pub fn despachar(estado: &EstadoApp, metodo: &str, args: &[Value]) -> Option<Value> {
    if !matches!(
        metodo,
        "listarImpresoras"
            | "imprimirHtml"
            | "exportarPdf"
            | "elegirCarpeta"
            | "copiarAlPortapapeles"
            | "guardarCsv"
            | "abrirMesaLuz"
    ) {
        return None;
    }
    // Se clona y se suelta el cerrojo: un diálogo abierto o una impresión no deben dejar parado el grupo.
    let Some(d) = estado.externa().escritorio.plataforma.clone() else {
        return Some(no_implementado());
    };
    let d = d.as_ref();
    let a = |i: usize| args.get(i);
    let desbloqueado = || estado.nucleo().almacen.esta_desbloqueado();
    Some(match metodo {
        // listarImpresoras() → ImpresoraDto[]
        "listarImpresoras" => externo::listar_impresoras(d),
        // imprimirHtml(html, opciones) → null
        "imprimirHtml" => externo::imprimir_html(d, desbloqueado(), a(0), a(1)),
        // exportarPdf(html, nombreSugerido, opciones?) → { ruta } | null
        "exportarPdf" => externo::exportar_pdf(d, desbloqueado(), a(0), a(1), a(2)),
        // elegirCarpeta(titulo) → string | null
        "elegirCarpeta" => externo::elegir_carpeta(d, a(0)),
        // guardarCsv(texto, nombreSugerido) → { ruta } | null
        "guardarCsv" => externo::guardar_csv(d, desbloqueado(), a(0), a(1)),
        // abrirMesaLuz() → null
        "abrirMesaLuz" => externo::abrir_mesa_luz(d),
        // copiarAlPortapapeles(texto) → null
        _ => externo::copiar_al_portapapeles(d, a(0)),
    })
}
