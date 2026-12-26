fn main() {
    println!("cargo:rerun-if-changed=sf-btop.manifest");
    if let Ok(dir) = std::env::var("CARGO_MANIFEST_DIR") {
        let manifest = std::path::Path::new(&dir).join("sf-btop.manifest");
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
            manifest.display()
        );
    }
}
