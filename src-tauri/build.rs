fn main() {
    // Sólo se exponen a la interfaz los comandos propios `invocar` y `actividad` (lista blanca por capacidades).
    let atributos = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(&["invocar", "actividad"]));
    tauri_build::try_build(atributos).expect("fallo al preparar Tauri");
}
