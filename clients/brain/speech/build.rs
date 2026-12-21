//! ONNX Runtime asks the compiler's own library which macOS it runs on. Rust
//! answers that too, but not in a program built with link-time optimization
//! (the release profile), so this links clang's library.

use std::process::Command;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let clang = Command::new("xcrun").args(["clang", "--print-resource-dir"]).output();
    let folder = clang.expect("Xcode's command line tools are installed").stdout;
    println!(
        "cargo::rustc-link-search=native={}/lib/darwin",
        String::from_utf8_lossy(&folder).trim()
    );
    println!("cargo::rustc-link-lib=clang_rt.osx");
}
