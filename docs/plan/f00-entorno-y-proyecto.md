# f00: entorno y proyecto

objetivo: dejar un workspace vacío que compile, con reglas que fallen solas, y equipos linux donde probar de verdad.

crates: todos, vacíos.

depende de: nada.

terminado cuando: `scripts/verificar.sh` pasa en limpio en linux x86_64 y aarch64, y hay una sesión gnome wayland automática para pruebas.

cantidad de puntos: 38.

## puntos

- f00.001: crear el repositorio git en `proyectos/blindtext`, con `.gitignore` para `target/` y artefactos de voces.
- f00.002: agregar `LICENSE` con gpl-3.0-or-later, según la decisión d19.
- f00.003: crear `Cargo.toml` de workspace con `[workspace.dependencies]` y `[workspace.lints]` una sola vez.
- f00.004: activar `clippy::all` y `clippy::pedantic` en `warn`, y `unsafe_code = "deny"` en los lints del workspace, con cada excepción justificada por escrito. va `deny` y no `forbid` porque `forbid` no se puede anular con `allow`, y `concurrencia` y los `ffi_*` no compilarían. el `forbid` va en cada crate seguro, punto f00.011.
- f00.005: fijar la versión en `rust-toolchain.toml` con rust 1.99.1 o la estable vigente el día de arrancar.
- f00.006: confirmar la edition vigente con `cargo new` y usarla en todo el workspace.
- f00.007: crear `.cargo/config.toml` con objetivo `x86-64-v3` para x86_64 y sin ajustes de cpu en aarch64.
- f00.008: definir el perfil de lanzamiento: `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `opt-level = 3`.
- f00.009: definir un perfil `medicion` con los mismos ajustes pero con símbolos, para perfilar.
- f00.010: crear los crates vacíos de `docs/arquitectura.md`, cada uno con su comentario de responsabilidad en español.
- f00.011: poner `#![forbid(unsafe_code)]` en cada crate salvo `concurrencia` y los `ffi_*`.
- f00.012: poner en esos crates `#![deny(unsafe_op_in_unsafe_fn)]` y la regla de comentar la invariante de cada bloque.
- f00.013: crear `pruebas_arquitectura` leyendo `cargo metadata --format-version 1` con `serde_json`.
- f00.014: verificar en esa prueba las flechas permitidas de `docs/arquitectura.md`.
- f00.015: verificar en esa prueba la lista prohibida para `dominio` y `aplicacion`: `tokio`, `zbus`, `pipewire`, `clap`, y todo `ffi_*`.
- f00.016: agregar a esa prueba la búsqueda de texto en los `use` como segunda red.
- f00.017: hacer que cada falla diga qué dependencia sobra y de qué capa a qué capa.
- f00.018: verificar en esa prueba que solo `concurrencia` y los `ffi_*` contienen la palabra `unsafe`.
- f00.019: crear `rustfmt.toml`, `clippy.toml` y `deny.toml`.
- f00.020: crear `scripts/verificar.sh` con `cargo fmt --check`, clippy con `-D warnings`, pruebas, `cargo audit` y `cargo deny check`.
- f00.021: hacer que los scripts impriman líneas cortas y completas, sin barras de progreso, y que respeten `NO_COLOR`.
- f00.022: crear `scripts/limpiar.sh` con `cargo clean` y comprobación de `du -sh target`, como exige la regla global.
- f00.023: crear una máquina virtual debian o fedora x86_64 en el servidor de pruebas para pruebas automáticas.
- f00.024: compilar en esa máquina usando los e-cores 8 a 15 con nice bajo y en segundo plano, según la regla del servidor de pruebas.
- f00.025: instalar en esa máquina at-spi2-core 2.62 o la versión más nueva disponible, orca 51, gtk4, qt6, firefox, chromium, vscode y libreoffice.
- f00.026: crear una máquina virtual linux aarch64 en la mac, con salida de audio virtual, para escuchar el lector.
- f00.027: verificar que voiceover en la mac no interfiere con el teclado capturado por esa máquina.
- f00.028: documentar cómo entrar y salir de esa máquina usando solo teclado y voz.
- f00.029: definir qué equipo físico x86_64 con audio directo se usa para las mediciones finales.
- f00.030: escribir el script que levanta `gnome-shell --headless --wayland --virtual-monitor` en un bus descartable con `dbus-run-session`.
- f00.031: escribir el script equivalente con `kwin_wayland --virtual`.
- f00.032: escribir el script equivalente con niri y con sway.
- f00.033: comprobar en esas sesiones que `at-spi-bus-launcher` arranca y que `gdbus` lista aplicaciones.
- f00.034: activar en las sesiones de prueba de mutter la opción de depuración que quita el control de acceso de `KeyboardMonitor`.
- f00.035: crear un sumidero de audio nulo de pipewire para las pruebas sin hardware.
- f00.036: crear `CLAUDE.md` del proyecto con reglas, comandos y estado, y actualizarlo en cada sesión.
- f00.037: dejar `docs/plan/estado.md` con la fase y el punto actual.
- f00.038: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.
