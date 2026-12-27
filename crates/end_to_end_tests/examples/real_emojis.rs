//! Emits the real results of the catalog and normalization for an external oracle.
#![forbid(unsafe_code)]

#[path = "support/real_emojis.rs"]
mod probe;

fn main() {
    if let Err(error) = probe::execute() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
