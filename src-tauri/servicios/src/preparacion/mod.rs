//! Grupo «Preparación y documentos»: port del antiguo `src/servicios/clinica-preparacion.ts` y `src/servicios/preparacion/*`.

pub mod alertas;
pub mod carga;
pub mod ciclo;
pub mod correccion;
pub mod documentos;
pub mod entrega;
pub mod flujo;
pub mod llenado;
pub mod residencia;
pub mod tarjeta;
pub mod util;
pub mod vigencia;
pub mod vistas;

#[cfg(test)]
mod pruebas;
