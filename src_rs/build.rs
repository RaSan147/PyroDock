#[cfg(windows)]
fn main() {
    let manifest_dir =
        std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set by cargo");
    let icon = std::path::Path::new(&manifest_dir).join("../Assets/PyroDockLogo.ico");
    println!("cargo:rerun-if-changed={}", icon.display());

    winres::WindowsResource::new()
        .set_icon(icon.to_str().expect("icon path must be valid UTF-8"))
        .set("CompanyName", "PyroDock")
        .set("ProductName", "PyroDock")
        .set("FileDescription", "PyroDock")
        .compile()
        .expect("failed to embed Windows executable icon");
}

#[cfg(not(windows))]
fn main() {}
