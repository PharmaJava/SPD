//! Grupo «Externo» del contrato: `ApiExterna`: CIMA, impresión, PDF, diálogos, portapapeles, códigos y actualizador.
//!
//! Cada método tiene UNA entrada en `despachar`; mientras no esté portado responde `NO_IMPLEMENTADO`. Para portar
//! uno, sustituye su `no_implementado()` (ver el ejemplo en `metodos/mod.rs`). Este fichero es sólo de este grupo.

use serde_json::Value;

use super::no_implementado;
use crate::estado::EstadoApp;

/// Métodos del grupo, en el orden de `src/servicios/metodos.ts`.
pub const METODOS: &[&str] = &[
    "consultarCima",
    "listarImpresoras",
    "imprimirHtml",
    "exportarPdf",
    "elegirCarpeta",
    "codigoSvg",
    "copiarAlPortapapeles",
    "estadoActualizaciones",
    "guardarPreferenciasActualizaciones",
    "buscarActualizaciones",
    "listarVersiones",
];

/// Estado propio del grupo. Va en su PROPIO mutex (`EstadoApp::externa`), no en `Nucleo`:
/// una consulta de red o un diálogo no debe tener bloqueada la base. Aquí: cliente HTTP, preferencias del
/// actualizador en memoria, impresoras…
#[derive(Default)]
pub struct EstadoGrupo {}

/// Atiende `metodo` si es de este grupo (`None` si no lo es).
pub fn despachar(estado: &EstadoApp, metodo: &str, args: &[Value]) -> Option<Value> {
    let _ = (estado, args);
    Some(match metodo {
        // consultarCima(cn: string) → RespuestaCima
        "consultarCima" => no_implementado(),
        // listarImpresoras() → ImpresoraDto[]
        "listarImpresoras" => no_implementado(),
        // imprimirHtml(html: string, opciones: { impresora?: string; anchoMm?: number; altoMm?: number; silenciosa?: boolean }) → null
        "imprimirHtml" => no_implementado(),
        // exportarPdf(html: string, nombreSugerido: string, opciones?: { anchoMm?: number; altoMm?: number }) → { ruta: string } | null
        "exportarPdf" => no_implementado(),
        // elegirCarpeta(titulo: string) → string | null
        "elegirCarpeta" => no_implementado(),
        // codigoSvg(texto: string, simbologia: 'qrcode' | 'datamatrix') → string
        "codigoSvg" => no_implementado(),
        // copiarAlPortapapeles(texto: string) → null
        "copiarAlPortapapeles" => no_implementado(),
        // estadoActualizaciones() → PreferenciasActualizaciones
        "estadoActualizaciones" => no_implementado(),
        // guardarPreferenciasActualizaciones(p: { comprobarAlArrancar?: boolean; versionIgnorada?: string | null }) → PreferenciasActualizaciones
        "guardarPreferenciasActualizaciones" => no_implementado(),
        // buscarActualizaciones() → ResultadoBusquedaActualizacion
        "buscarActualizaciones" => no_implementado(),
        // listarVersiones() → VersionPublicada[]
        "listarVersiones" => no_implementado(),
        _ => return None,
    })
}
