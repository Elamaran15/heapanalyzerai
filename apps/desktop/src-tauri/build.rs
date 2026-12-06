fn main() {
    // tauri-build sets `cfg(dev)` when the UI is not embedded; declare it for the release guard in lib.rs.
    println!("cargo::rustc-check-cfg=cfg(dev)");
    // tauri-build does not watch the icons, so a changed icon would keep the old one in the exe.
    println!("cargo::rerun-if-changed=icons");
    tauri_build::build()
}
