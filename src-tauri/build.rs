fn main() {
    let manifest = tauri_build::AppManifest::new().commands(&["request"]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("4MAT application manifest");
}
