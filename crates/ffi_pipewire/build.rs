use std::error::Error;
use std::path::PathBuf;
use std::process::Command;

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=src/linux/puente.c");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return Ok(());
    }
    let mut build_tool = cc::Build::new();
    build_tool.file("src/linux/puente.c");
    let host = std::env::var("HOST")?;
    if host.contains("apple-darwin") {
        let destination = std::env::var("TARGET")?;
        // The bridge does not use libc headers; clang produces ELF without a Linux sysroot.
        build_tool
            .compiler("clang")
            .flag(format!("--target={destination}"));
        // Apple's ar does not index ELF; use the one from the same Rust toolchain.
        let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        let output_result = Command::new(rustc).args(["--print", "sysroot"]).output()?;
        if !output_result.status.success() {
            return Err(std::io::Error::other("no se pudo consultar el sysroot Rust").into());
        }
        let root = String::from_utf8(output_result.stdout)?;
        let archivador = PathBuf::from(root.trim())
            .join("lib/rustlib")
            .join(host)
            .join("bin/llvm-ar");
        if !archivador.is_file() {
            return Err(std::io::Error::other(
                "para comprobar Linux desde macOS, instalá rustup component add llvm-tools-preview",
            )
            .into());
        }
        build_tool.archiver(archivador);
    }
    build_tool.try_compile("blindtext_puente_pipewire")?;
    println!("cargo:rustc-link-lib=pthread");
    Ok(())
}
