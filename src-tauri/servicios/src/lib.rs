//! Servicios de SPD sin Tauri: almacenamiento cifrado, claves, copias y consultas externas.
//! Todo lo que toca disco o red vive aquí; las reglas viven en `spd-dominio`.

pub mod bd;
pub mod llave;
pub mod protector;
