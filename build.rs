use std::{fs, path::Path};
fn main() {
    let dir = Path::new("packages/dashboard/dist");
    for asset in ["index.html", "style.css", "app.js"] {
        let path = dir.join(asset);
        println!("cargo:rerun-if-changed={}", path.display());
        let output = Path::new(&std::env::var("OUT_DIR").unwrap()).join(asset);
        fs::write(output, fs::read(path).unwrap_or_default()).unwrap();
    }
}
