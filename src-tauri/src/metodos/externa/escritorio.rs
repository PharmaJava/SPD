//! Grupo «Externo», parte «escritorio»: impresoras, imprimir, PDF, diálogo de carpeta y portapapeles. Sólo los métodos de esta parte; el resto los atiende el otro submódulo.

use serde_json::Value;

use crate::estado::EstadoApp;
use crate::metodos::no_implementado;

/// Estado propio de esta parte (dentro del mutex `EstadoApp::externa`).
#[derive(Default)]
pub struct EstadoEscritorio {}

/// Atiende `metodo` si es de esta parte (`None` si no lo es).
pub fn despachar(estado: &EstadoApp, metodo: &str, args: &[Value]) -> Option<Value> {
    let _ = (estado, args);
    Some(match metodo {
        // listarImpresoras() → ImpresoraDto[]
        "listarImpresoras" => no_implementado(),
        // imprimirHtml(html: string, opciones: { impresora?: string; anchoMm?: number; altoMm?: number; silenciosa?: boolean }) → null
        "imprimirHtml" => no_implementado(),
        // exportarPdf(html: string, nombreSugerido: string, opciones?: { anchoMm?: number; altoMm?: number }) → { ruta: string } | null
        "exportarPdf" => no_implementado(),
        // elegirCarpeta(titulo: string) → string | null
        "elegirCarpeta" => no_implementado(),
        // copiarAlPortapapeles(texto: string) → null
        "copiarAlPortapapeles" => no_implementado(),
        _ => return None,
    })
}
