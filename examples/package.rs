//! Package the native release build for the CI artifact uploader.
use sha2::{Digest, Sha256};
use std::{
    env::consts::{ARCH, EXE_SUFFIX, OS},
    fs,
    path::Path,
};
fn main() -> std::io::Result<()> {
    let name = format!(
        "ai-instruction-checker-{}-{OS}-{ARCH}{EXE_SUFFIX}",
        env!("CARGO_PKG_VERSION")
    );
    let out = Path::new("target/dist");
    fs::create_dir_all(out)?;
    let binary = out.join(&name);
    fs::copy(
        format!("target/release/ai-instruction-checker{EXE_SUFFIX}"),
        &binary,
    )?;
    let hash = Sha256::digest(fs::read(binary)?);
    fs::write(
        out.join(format!("{name}.sha256")),
        format!("{hash:x}  {name}\n"),
    )
}
