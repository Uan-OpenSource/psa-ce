//! The icon that Explorer and the taskbar show for the Windows exe, and its name and version.
use std::path::PathBuf;

fn main() {
    println!("cargo::rerun-if-changed=assets/psa.rc");
    println!("cargo::rerun-if-changed=assets/psa.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let icon = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets/psa.ico");
    let text = std::fs::read_to_string("assets/psa.rc").unwrap().replace("@ICON@", &icon.to_string_lossy().replace('\\', "/"));
    let (product, exe) = if std::env::var_os("CARGO_FEATURE_LIVE").is_some() { ("PSA Live", "psa-live") } else { ("PSA Sample", "psa-sample") };
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let text = text.replace("@PRODUCT@", product).replace("@EXE@", exe).replace("@COMMAS@", &["MAJOR", "MINOR", "PATCH"].map(|part| std::env::var(format!("CARGO_PKG_VERSION_{part}")).unwrap()).join(",")).replace("@VERSION@", &version);
    let filled = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("psa.rc");
    std::fs::write(&filled, text).unwrap();
    embed_resource::compile(filled, embed_resource::NONE).manifest_optional().unwrap();
}
