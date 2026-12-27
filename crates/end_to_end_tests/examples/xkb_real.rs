//! XKB test with explicit maps, generations and Rust counter; it does not discover the session.
#![forbid(unsafe_code)]
#[cfg(target_os = "linux")]
#[global_allocator]
static ALLOCATOR: ffi_linux::AllocatorCounter = ffi_linux::AllocatorCounter;

#[cfg(target_os = "linux")]
mod linux {
    use ffi_linux::count_reservations;
    use ffi_xkbcommon::{CodeXkb, MapXkb, StateModifiersXkb};
    use infrastructure_input::{ErrorDistribution, TranslatorDistribution};
    use std::{error::Error, ffi::OsString, hint::black_box, io, path::Path};

    type Outcome<T> = Result<T, Box<dyn Error>>;
    const MAP: &[u8] = include_bytes!("../../ffi_xkbcommon/tests/datos/distribucion.xkb");
    const WITHOUT_NUMERIC: &[u8] =
        include_bytes!("../../ffi_xkbcommon/tests/datos/sin_numlock.xkb");

    pub(super) fn execute() -> Outcome<()> {
        let call_arguments: Vec<OsString> = std::env::args_os().skip(1).collect();
        if call_arguments.is_empty() {
            rehearse_traversal()?;
            rehearse_replacement()?;
            println!(
                "XKB explícito: máscaras reales, dos grupos, capitalización y cero reservas Rust medidos"
            );
            println!(
                "reemplazo válido/erróneo y generaciones viejas/ajenas comprobados; sin fuente global de sesión"
            );
            return Ok(());
        }
        if call_arguments.len() != 3 {
            return Err(failure("xkb.argumentos").into());
        }
        let source_code = number(&call_arguments[1])?;
        let anticipated = number(&call_arguments[2])?;
        rehearse_map_external(Path::new(&call_arguments[0]), source_code, anticipated)
    }

    fn number(input_value: &OsString) -> Outcome<u32> {
        Ok(input_value
            .to_str()
            .ok_or_else(|| failure("xkb.numero"))?
            .parse()?)
    }

    fn current_status(depressed: u32, blocked_values: u32, object_group: u32) -> StateModifiersXkb {
        StateModifiersXkb {
            depressed,
            held: 0,
            blocked_values,
            object_group,
        }
    }

    fn rehearse_traversal() -> Outcome<()> {
        let mut translator = TranslatorDistribution::new_item(MAP, current_status(0, 0, 0))?;
        let generation = translator.generation();
        let masks = translator.masks_lock();
        assert_eq!(masks.numeric.map(std::num::NonZeroU32::get), Some(0x20));
        assert_eq!(
            masks.capital_letters.map(std::num::NonZeroU32::get),
            Some(2)
        );
        let (_, positive) = count_reservations(|| black_box(vec![0_u8; 4096]));
        assert!(positive > 0);
        let source_code = CodeXkb::desde_evdev(30)?;
        let (outcome, reservations) = count_reservations(|| -> Result<(), ErrorDistribution> {
            for _ in 0..1000 {
                for (mods, anticipated) in [
                    (current_status(0, 0, 0), 97),
                    (current_status(1, 0, 0), 65),
                    (current_status(0, 2, 0), 65),
                    (current_status(0, 0, 1), 113),
                ] {
                    translator.refresh_state(&generation, mods)?;
                    let translation = translator.translate(&generation, source_code)?;
                    assert_eq!(translation.symbols(), [anticipated]);
                    assert_eq!(translation.character().map(u32::from), Some(anticipated));
                }
            }
            Ok(())
        });
        outcome?;
        assert_eq!(reservations, 0);
        Ok(())
    }

    fn rehearse_replacement() -> Outcome<()> {
        let mut translator = TranslatorDistribution::new_item(MAP, current_status(0, 0, 0))?;
        let previous = translator.generation();
        let other_item = TranslatorDistribution::new_item(MAP, current_status(0, 0, 0))?;
        let source_code = CodeXkb::desde_evdev(30)?;
        assert!(matches!(
            translator.translate(&other_item.generation(), source_code),
            Err(ErrorDistribution::GenerationNoCurrent)
        ));
        assert!(
            translator
                .replace_map(b"mapa invalido", current_status(0, 0, 0))
                .is_err()
        );
        assert_eq!(previous, translator.generation());
        assert_eq!(
            translator.translate(&previous, source_code)?.symbols(),
            [97]
        );
        let following = translator.replace_map(WITHOUT_NUMERIC, current_status(0, 0, 0))?;
        assert_ne!(previous, following);
        assert!(translator.masks_lock().numeric.is_none());
        assert!(matches!(
            translator.translate(&previous, source_code),
            Err(ErrorDistribution::GenerationNoCurrent)
        ));
        Ok(())
    }

    fn rehearse_map_external(file_path: &Path, source_code: u32, anticipated: u32) -> Outcome<()> {
        let spoken_text = std::fs::read(file_path)?;
        let mapping = MapXkb::from_text(&spoken_text)?;
        let translator = mapping.create_state(current_status(0, 0, 0))?;
        let outcome = translator.translate(CodeXkb::new_item(source_code)?)?;
        assert_eq!(outcome.symbols(), [anticipated]);
        println!(
            "mapa aportado por ensayo Wayland: código XKB={source_code}, símbolo={anticipated}, grupo0 explícito"
        );
        Ok(())
    }

    fn failure(source_code: &'static str) -> io::Error {
        io::Error::other(source_code)
    }
}

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::execute()
}
#[cfg(not(target_os = "linux"))]
fn main() {}
