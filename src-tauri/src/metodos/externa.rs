//! Grupo «Externo» del contrato: `ApiExterna`: CIMA, impresión, PDF, diálogos, portapapeles, códigos y actualizador.
//!
//! Cada método tiene UNA entrada en `despachar`; mientras no esté portado responde `NO_IMPLEMENTADO`. Para portar
//! uno, sustituye su `no_implementado()` (ver el ejemplo en `metodos/mod.rs`). Este fichero es sólo de este grupo.

//! El grupo se reparte en dos submódulos para que se porten en paralelo sin pisarse:
//!  - `red`: lo que sale a internet o genera códigos (CIMA, QR/DataMatrix, actualizador);
//!  - `actualizador`: el adaptador real del actualizador (preferencias, diálogos, copia previa, lanzar y salir);
//!  - `escritorio`: lo que toca el sistema operativo (impresoras, imprimir, PDF, diálogo de carpeta, portapapeles).

pub mod actualizador;
pub mod escritorio;
pub mod red;

use serde_json::Value;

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
    "guardarCsv",
    "abrirMesaLuz",
    "estadoActualizaciones",
    "guardarPreferenciasActualizaciones",
    "buscarActualizaciones",
    "listarVersiones",
];

/// Estado propio del grupo. Va en su PROPIO mutex (`EstadoApp::externa`), no en `Nucleo`:
/// una consulta de red o un diálogo no debe tener bloqueada la base.
#[derive(Default)]
pub struct EstadoGrupo {
    pub red: red::EstadoRed,
    pub escritorio: escritorio::EstadoEscritorio,
}

/// Atiende `metodo` si es de este grupo (`None` si no lo es).
pub fn despachar(estado: &EstadoApp, metodo: &str, args: &[Value]) -> Option<Value> {
    red::despachar(estado, metodo, args).or_else(|| escritorio::despachar(estado, metodo, args))
}
