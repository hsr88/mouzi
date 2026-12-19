fn main() {
    if std::env::var_os("CARGO_FEATURE_MSIX_STORE").is_some() {
        println!("cargo:rerun-if-changed=../packaging/msix/windows-store.manifest");
        let windows = tauri_build::WindowsAttributes::new()
            .app_manifest(include_str!("../packaging/msix/windows-store.manifest"));
        tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
            .expect("Store build configuration failed");
    } else {
        tauri_build::build()
    }
}
