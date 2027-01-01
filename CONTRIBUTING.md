# Contributing to BlindText

Thank you for being here. You do not need to program to help.

## If you use it

Tell what happened in an [issue](https://github.com/blindaccess/blindtext/issues): what you did, what the
reader said and what you expected. The program, the desktop and the voice help a lot. Please do not paste
private text.

A problem that somebody could use against others goes in [private](SECURITY.md).

## If you program

- Code, comments and new documents are in English. The phrases of the reader are in `crates/messages`, in
  Spanish and in English.
- Read the [architecture](docs/arquitectura.md) and the rules in [CLAUDE.md](CLAUDE.md). Many documents are still
  in Spanish.
- Orca's code may be read but not copied.
- `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` have to pass.
  Most tests that touch the desktop need Linux.
- `python3 -B scripts/check-scripts.py` has to pass if you touch a shell or Python script. It needs `shellcheck` and
  `ruff`.
- `bash scripts/verify_project.sh` is the whole gate, and the
  [checks with real programs](scripts/acceptance/README.md) say what is heard.
- Try your change without looking at the screen.

The [checks of GitHub](.github/workflows/checks.yml) run what needs no desktop, sound or keyboard, so passing them is
not the whole gate.

We treat each other [with respect](CODE_OF_CONDUCT.md). By contributing you accept the [GPL 3 or later](LICENSE).
