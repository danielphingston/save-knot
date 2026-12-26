//! Compiles the UI to WebAssembly and writes the files the Go binary embeds.
//!
//! Run it with `cargo run -p xtask` from the `ui` directory, or `make ui`.

use std::error::Error;
use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::process::Command;

use flate2::{Compression, GzBuilder};

const NAME: &str = "saveknot_ui";
const TARGET: &str = "wasm32-unknown-unknown";

fn main() -> Result<(), Box<dyn Error>> {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).parent().ok_or("no workspace directory")?;
    let output = workspace.join("../internal/api/web/dist");

    let status = Command::new(env!("CARGO"))
        .current_dir(workspace)
        .args(["build", "--locked", "--release", "--package", "saveknot-ui", "--lib", "--target", TARGET])
        .status()?;
    if !status.success() {
        return Err(format!("cargo build failed. If the target is missing, run: rustup target add {TARGET}").into());
    }

    fs::create_dir_all(&output)?;
    wasm_bindgen_cli_support::Bindgen::new()
        .input_path(workspace.join(format!("target/{TARGET}/release/{NAME}.wasm")))
        .out_name(NAME)
        .web(true)?
        .typescript(false)
        .generate(&output)?;

    // Only the compressed copy is embedded: every browser with WebGL and
    // WebAssembly accepts gzip. A fixed header keeps builds reproducible.
    let plain = output.join(format!("{NAME}_bg.wasm"));
    let wasm = fs::read(&plain)?;
    let mut encoder = GzBuilder::new().mtime(0).write(Vec::new(), Compression::best());
    encoder.write_all(&wasm)?;
    let compressed = encoder.finish()?;
    fs::write(output.join(format!("{NAME}_bg.wasm.gz")), &compressed)?;
    fs::remove_file(plain)?;

    println!("UI ready: {} KB, {} KB compressed", wasm.len() / 1024, compressed.len() / 1024);
    Ok(())
}
