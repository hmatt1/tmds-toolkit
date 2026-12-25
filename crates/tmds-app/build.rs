//! Gives the .exe its icon, and what Windows shows of it under Properties.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut about = winresource::WindowsResource::new();
    about.set_icon("icon.ico");
    about.set("ProductName", "TrackMania DS toolkit");
    // The Task Manager shows this one.
    about.set("FileDescription", "TrackMania DS toolkit");
    about.set("LegalCopyright", "MIT License");
    about
        .compile()
        .expect("the icon needs Windows' SDK, as linking does");
}
