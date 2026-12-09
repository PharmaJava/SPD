fn main() {
    // Sólo se expone a la interfaz el comando propio `invocar` (lista blanca por capacidades).
    let atributos = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(&["invocar"]));
    tauri_build::try_build(atributos).expect("fallo al preparar Tauri");
}
