// Puts the app and its notices inside the installer. The workflow builds the app first and passes the folder in AURORA_PAYLOAD.
use std::path::PathBuf;

fn main() {
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let payload = std::env::var_os("AURORA_PAYLOAD").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("../dist/AuroraVision.exe"));
    let bytes = std::fs::read(&payload).unwrap_or_default();
    std::fs::write(out.join("payload.exe"), bytes).unwrap();
    for name in ["LICENSE", "THIRD-PARTY.md"] {
        let file = payload.parent().map(|p| p.join(name)).filter(|p| p.exists()).unwrap_or_else(|| PathBuf::from("..").join(name));
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        std::fs::write(out.join(name), text).unwrap();
    }
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    std::fs::write(out.join("version.txt"), version).unwrap();
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=AURORA_PAYLOAD");
}
