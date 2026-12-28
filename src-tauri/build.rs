fn main() {
    if cfg!(feature = "devtools") {
        tauri_build::build();
    } else {
        // Only include top-level capabilities when the connector is absent.
        println!("cargo:rerun-if-changed=capabilities");
        let attrs = tauri_build::Attributes::new().capabilities_path_pattern("./capabilities/*.*");
        tauri_build::try_build(attrs).expect("failed to build Tauri app");
    }
}
