//! Makes the app's icon again, from the outline of the dart.
//!
//! `cargo run -p freefall-stage --features testing --example icon -- mac/program/package/AppIcon.icns`
//!
//! With a folder in place of that file it writes the pictures into it.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() -> std::io::Result<()> {
    use std::path::Path;
    use std::process::Command;

    let out = std::env::args().nth(1).expect("where to?");
    let out = Path::new(&out);
    if out.extension().is_none_or(|kind| kind != "icns") {
        return paint(out);
    }
    let set = std::env::temp_dir().join("AppIcon.iconset");
    paint(&set)?;
    let done = Command::new("iconutil")
        .args(["-c", "icns", "-o"])
        .args([out, &set])
        .status()?;
    std::fs::remove_dir_all(set)?;
    assert!(done.success(), "iconutil could not make {}", out.display());
    Ok(())
}

/// As `iconutil` wants them: each size, and twice as many pixels for it.
#[cfg(target_os = "macos")]
fn paint(folder: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    for size in [16, 32, 128, 256, 512] {
        for (times, name) in [(1, ""), (2, "@2x")] {
            let file = folder.join(format!("icon_{size}x{size}{name}.png"));
            std::fs::write(file, freefall_stage::testing::icon(times * size))?;
        }
    }
    Ok(())
}
