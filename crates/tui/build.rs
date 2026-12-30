use std::{env, process::Command};

fn main() {
    for source in ["go.mod", "go.sum", "main.go", "view.go", "embed.go"] {
        println!("cargo:rerun-if-changed={source}");
    }
    let out = env::var("OUT_DIR").unwrap();
    let status = Command::new("go")
        .args(["build", "-mod=readonly", "-buildmode=c-archive", "-o", &format!("{out}/libtea.a"), "."])
        .status()
        .expect("Install Go 1.26 or newer to build the Bubble Tea interface");
    assert!(status.success(), "Go could not build the Bubble Tea interface");
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-lib=static=tea");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-lib=framework=CoreFoundation");
    }
}
