//! Compiles translations and embeds the icon and version information in
//! Windows executables.

fn main() {
    fastframe_i18n::build::compile_catalogs("assets/i18n");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        link_apple_runtime();
    }

    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=packaging/windows/zapfast.ico");
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon("packaging/windows/zapfast.ico")
            .set("ProductName", "ZapFast")
            .set("FileDescription", "ZapFast");
        if let Err(error) = resource.compile() {
            println!("cargo:warning=Windows resources not embedded: {error}");
        }
    }
}

/// Custom: the speech engine asks which macOS it runs on through
/// `__isPlatformVersionAtLeast`. Rust's standard library has one, but a
/// release build's link-time optimisation drops it before the engine's C is
/// linked, and only then: every other build links without this. Apple's
/// compiler keeps the original beside it.
fn link_apple_runtime() {
    let folder = std::process::Command::new("clang")
        .arg("--print-resource-dir")
        .output()
        .ok()
        .and_then(|output| String::from_utf8(output.stdout).ok());
    let Some(folder) = folder else {
        println!("cargo:warning=clang was not found; a release build will not link");
        return;
    };
    let library = format!("{}/lib/darwin/libclang_rt.osx.a", folder.trim());
    // Looks again when an update of Apple's tools moves it.
    println!("cargo:rerun-if-changed={library}");
    println!("cargo:rustc-link-arg-bins={library}");
}
