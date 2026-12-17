//! `npm run dev:servidor` → http://127.0.0.1:5174 con el backend de Rust (ver `lib.rs`).
//!
//!   SPD_DATOS=/ruta npm run dev:servidor   → usa (y conserva) esa carpeta de datos; por defecto una temporal nueva
//!   SPD_DEV_PUERTO=5180 …                  → otro puerto (0 = uno libre; se dice cuál)
//!   SPD_DEV_SIN_RED=1 …                    → sin cliente de CIMA (consultarCima responde «no disponible»)

use std::sync::Arc;

use spd_dev_servidor::{carpeta_datos, escuchar, puerto, servir, ServidorDev};

fn main() {
    let salir = |e: String| -> ! {
        eprintln!("spd-dev-servidor: {e}");
        std::process::exit(1)
    };
    let puerto = puerto(std::env::var("SPD_DEV_PUERTO").ok()).unwrap_or_else(|e| salir(e));
    let datos = carpeta_datos(std::env::var("SPD_DATOS").ok())
        .unwrap_or_else(|e| salir(format!("carpeta de datos: {e}")));
    let con_red = std::env::var("SPD_DEV_SIN_RED").map_or(true, |v| v.is_empty() || v == "0");
    let dev = ServidorDev::new(&datos, con_red)
        .unwrap_or_else(|e| salir(format!("carpeta de datos: {e}")));
    let (servidor, dir) =
        escuchar(puerto).unwrap_or_else(|e| salir(format!("puerto {puerto}: {e}")));
    println!(
        "SPD servidor de desarrollo (Rust) en http://{dir}  (datos: {})",
        datos.display()
    );
    if let Some(m) = dev.modulos().as_object() {
        for (k, v) in m {
            if let Some(t) = v.as_str() {
                println!("  ⚠ {k}: {t}");
            }
        }
    }
    servir(&servidor, Arc::new(dev));
}
