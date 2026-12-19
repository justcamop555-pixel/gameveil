fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");

    // Embed the icon and version information into Windows executables. The
    // check uses the target OS (not cfg!) because build scripts run on the
    // host even when cross-compiling.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("assets/icon.ico");
    resource.set("FileDescription", "GameVeil — Discord Rich Presence studio");
    resource.set("ProductName", "GameVeil");
    resource.set("OriginalFilename", "gameveil.exe");
    resource.set("LegalCopyright", "Copyright © 2026 GameVeil contributors");
    resource.set("FileVersion", env!("CARGO_PKG_VERSION"));
    resource.set("ProductVersion", env!("CARGO_PKG_VERSION"));
    if let Err(err) = resource.compile() {
        panic!("failed to embed Windows resources: {err}");
    }
}
