//! Grupo «clínica base» (port del antiguo `src/servicios/clinica-base.ts` y `src/servicios/clinica/*.ts`): pacientes, centros,
//! contactos, salud, medicamentos, tratamientos, pautas, envases y panel «Hoy».
//!
//! Reglas comunes: sin sesión → «Inicia sesión» (SIN_SESION); cada escritura en una transacción con la auditoría
//! dentro y `persistir` al final; todo el SQL con parámetros; el historial no se borra: se versiona o se marca.

pub mod afectados;
pub mod cobertura;
pub mod comun;
pub mod envases;
pub mod medicamentos;

pub mod pacientes;
pub mod panel;
pub mod pautas;
pub mod pedido;
pub mod situacion;
pub mod tratamientos;

#[cfg(test)]
mod pruebas;
