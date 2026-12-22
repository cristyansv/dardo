//! Makes the pictures of the logo again, for dark pages and for light ones.
//!
//! `cargo run -p dardo-stage --features testing --example logo -- assets`

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() -> std::io::Result<()> {
    let folder = std::env::args().nth(1).expect("into which folder?");
    let folder = std::path::Path::new(&folder);
    let name = dardo_stage::brand::NAME.to_lowercase();
    for (look, is_dark) in [("dark", true), ("light", false)] {
        let file = folder.join(format!("{name}-logo-{look}.png"));
        std::fs::write(file, dardo_stage::testing::logo(is_dark, 2.0))?;
    }
    Ok(())
}
