//! Servicios de SPD sin Tauri: almacenamiento cifrado, claves, copias y consultas externas.
//! Todo lo que toca disco o red vive aquí; las reglas viven en `spd-dominio`.

pub mod actualizador;
pub mod almacen;
pub mod bd;
pub mod cima;
pub mod clinica;
pub mod codigos;
pub mod contexto;
#[cfg(any(test, feature = "pruebas"))]
pub mod contexto_pruebas;
pub mod contrasena;
pub mod contrato;
pub mod copias;
pub mod error;
pub mod estado_local;
pub mod fs_atomico;
pub mod http;
pub mod llave;
pub mod migracion_v4;
pub mod migracion_v5_residencia;
pub mod migracion_v6_flujo;
pub mod migracion_v7_tarjeta;
pub mod migracion_v8_correccion;
pub mod migracion_v9_llenado;
pub mod plantillas;
pub mod preparacion;
pub mod protector;
pub mod sistema;

#[cfg(test)]
mod pruebas;
