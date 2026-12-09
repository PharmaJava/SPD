// Punto de entrada del ejecutable: toda la aplicación vive en la librería (`spd_lib`).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    spd_lib::ejecutar();
}
