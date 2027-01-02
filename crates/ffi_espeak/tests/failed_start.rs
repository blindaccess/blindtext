//! process test for an espeak initialization that failed due to missing data.

#![allow(clippy::unwrap_used)]

/// Says to a copy of this program that it is the one that starts eSpeak.
#[cfg(target_os = "linux")]
const CHILD: &str = "BLINDTEXT_ESPEAK_FAILED_START";
/// What the child says after both of its checks.
#[cfg(target_os = "linux")]
const CHECKED: &str = "both failed starts were checked";

/// A folder that goes away with the test.
#[cfg(target_os = "linux")]
struct DirectoryTemporary(std::path::PathBuf);

#[cfg(target_os = "linux")]
impl DirectoryTemporary {
    fn new() -> Self {
        let mark = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "blindtext-espeak-inicio-fallido-{}-{mark}",
            std::process::id()
        ));
        // `create_dir` fails if it exists; a foreign path is never reused or cleaned.
        std::fs::create_dir(&directory).unwrap();
        Self(directory)
    }
}

#[cfg(target_os = "linux")]
impl Drop for DirectoryTemporary {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// eSpeak starts once per process, so the start that has to fail has a process of its own.
#[cfg(target_os = "linux")]
#[test]
fn a_start_without_data_is_told() {
    use std::fs::{self, File};
    use std::process::{Command, Stdio};
    use std::time::Duration;

    if std::env::var_os(CHILD).is_some() {
        child();
        return;
    }

    let guard = DirectoryTemporary::new();
    let directory = guard.0.clone();
    let project_data = directory.join("datos");
    fs::create_dir(&project_data).unwrap();

    let output_result = File::create(directory.join("stdout")).unwrap();
    let error = File::create(directory.join("stderr")).unwrap();
    let procedure = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "a_start_without_data_is_told", "--nocapture"])
        .env(CHILD, "1")
        .env("ESPEAK_DATA_PATH", &project_data)
        .stdout(Stdio::from(output_result))
        .stderr(Stdio::from(error))
        .spawn()
        .unwrap();

    let current_status = wait_or_kill(procedure, Duration::from_secs(5));
    assert!(
        current_status.is_some_and(|status| status.success()),
        "el hijo superó los cinco segundos o terminó mal, {current_status:?}: {}",
        read_output(&directory)
    );
    // a child that checked nothing also ends well
    assert!(
        read_output(&directory).contains(CHECKED),
        "{}",
        read_output(&directory)
    );
}

/// Waits for the child; one that takes longer is killed, and gives `None`.
#[cfg(target_os = "linux")]
fn wait_or_kill(
    mut child: std::process::Child,
    time: std::time::Duration,
) -> Option<std::process::ExitStatus> {
    let deadline = std::time::Instant::now() + time;
    while std::time::Instant::now() < deadline {
        if let Some(status) = child.try_wait().unwrap() {
            return Some(status);
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let _ = child.kill();
    let _ = child.wait();
    None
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

    match PreparationEspeak::new() {
        Err(ErrorEspeak::State {
            operation: "inicializar",
            current_status,
        }) => assert_ne!(current_status, 0),
        Err(other_item) => panic!("se esperaba error de inicialización, llegó {other_item}"),
        Ok(_) => panic!("la inicialización aceptó un directorio sin datos"),
    }
    assert!(matches!(
        PreparationEspeak::new(),
        Err(ErrorEspeak::CycleClaimed)
    ));
    println!("{CHECKED}");
}

/// On platforms without the Linux adapter nothing is tested, and whoever asks for it is told.
#[cfg(not(target_os = "linux"))]
#[test]
#[ignore = "it needs Linux"]
fn a_start_without_data_is_told() {
    panic!("it needs Linux");
}
