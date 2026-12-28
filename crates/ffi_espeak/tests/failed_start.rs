//! process test for an espeak initialization that failed due to missing data.

#![allow(clippy::unwrap_used)]

#[cfg(target_os = "linux")]
fn main() {
    use std::fs::{self, File};
    use std::process::{Command, Stdio};
    use std::thread;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    const ARGUMENT_CHILD: &str = "--hijo-datos-ausentes";
    const TIMEOUT: Duration = Duration::from_secs(5);

    struct DirectoryTemporary(std::path::PathBuf);
    impl Drop for DirectoryTemporary {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    struct ProcessChild {
        procedure: std::process::Child,
        completed_record: bool,
    }
    impl Drop for ProcessChild {
        fn drop(&mut self) {
            if !self.completed_record {
                let _ = self.procedure.kill();
                let _ = self.procedure.wait();
            }
        }
    }

    if std::env::args().nth(1).as_deref() == Some(ARGUMENT_CHILD) {
        child();
        return;
    }

    let mark = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "blindtext-espeak-inicio-fallido-{}-{mark}",
        std::process::id()
    ));
    // `create_dir` fails if it exists; a foreign path is never reused or cleaned.
    fs::create_dir(&directory).unwrap();
    let _guard = DirectoryTemporary(directory.clone());
    let project_data = directory.join("datos");
    fs::create_dir(&project_data).unwrap();

    let output_result = File::create(directory.join("stdout")).unwrap();
    let error = File::create(directory.join("stderr")).unwrap();
    let procedure = Command::new(std::env::current_exe().unwrap())
        .arg(ARGUMENT_CHILD)
        .env("ESPEAK_DATA_PATH", &project_data)
        .stdout(Stdio::from(output_result))
        .stderr(Stdio::from(error))
        .spawn()
        .unwrap();

    let mut procedure = ProcessChild {
        procedure,
        completed_record: false,
    };
    let deadline = Instant::now() + TIMEOUT;
    let mut expired_item = false;
    loop {
        if procedure.procedure.try_wait().unwrap().is_some() {
            break;
        }
        if Instant::now() >= deadline {
            expired_item = true;
            let _ = procedure.procedure.kill();
            let _ = procedure.procedure.wait();
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    let current_status = procedure.procedure.wait().unwrap();
    procedure.completed_record = true;
    assert!(
        !expired_item,
        "el hijo superó el plazo de cinco segundos: {}",
        read_output(&directory)
    );
    assert!(
        current_status.success(),
        "el hijo terminó con {current_status}: {}",
        read_output(&directory)
    );
}

#[cfg(target_os = "linux")]
fn read_output(directory: &std::path::Path) -> String {
    use std::fs::File;
    use std::io::Read;

    let mut output_result = String::new();
    for object_name in ["stdout", "stderr"] {
        let mut file_item = File::open(directory.join(object_name)).unwrap();
        let _ = file_item.read_to_string(&mut output_result);
    }
    output_result
}

#[cfg(target_os = "linux")]
fn child() {
    use ffi_espeak::{ErrorEspeak, PreparationEspeak};

    match PreparationEspeak::new_instance() {
        Err(ErrorEspeak::State {
            operation: "inicializar",
            current_status,
        }) => assert_ne!(current_status, 0),
        Err(other_item) => panic!("se esperaba error de inicialización, llegó {other_item}"),
        Ok(_) => panic!("la inicialización aceptó un directorio sin datos"),
    }
    assert!(matches!(
        PreparationEspeak::new_instance(),
        Err(ErrorEspeak::CycleClaimed)
    ));
}

/// On platforms without the Linux adapter nothing is tested, and it says so.
#[cfg(not(target_os = "linux"))]
fn main() {
    println!("failed_start: skipped, it needs Linux");
}
