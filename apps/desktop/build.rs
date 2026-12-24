use std::path::Path;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let root = Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets");
    let icon = root.join("icon.ico");
    let manifest = root.join("app.manifest");
    println!("cargo:rerun-if-changed={}", icon.display());
    println!("cargo:rerun-if-changed={}", manifest.display());

    let mut resource = winresource::WindowsResource::new();
    resource.set_icon(icon.to_str().unwrap());
    resource.set_manifest_file(manifest.to_str().unwrap());
    resource.set_language(0x0409);
    resource.set("FileDescription", "Converting");
    resource.set("ProductName", "Converting");
    resource.set("InternalName", "Converting");
    resource.set("OriginalFilename", "converting.exe");
    resource.set("FileVersion", &std::env::var("CARGO_PKG_VERSION").unwrap());
    resource.set(
        "ProductVersion",
        &std::env::var("CARGO_PKG_VERSION").unwrap(),
    );
    resource.set(
        "LegalCopyright",
        "Copyright (c) 2026 Converting contributors",
    );
    resource
        .compile()
        .expect("failed to embed Windows resources");
}
