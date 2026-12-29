#![forbid(unsafe_code)]

#[cfg(target_os = "linux")]
use std::time::Duration;

#[cfg(target_os = "linux")]
use accessible_mirror::LimitsMirror;
#[cfg(target_os = "linux")]
use application_layer::queries::StateReview;
#[cfg(target_os = "linux")]
use domain::ReferenceObject;
#[cfg(target_os = "linux")]
use infrastructure_atspi::access_path::{
    AccessibleObject, BusEnvironment, connect_bus_accessibility,
};
#[cfg(target_os = "linux")]
use infrastructure_atspi::service::{AtspiServiceConfig, RequestReview, ServiceMirror};

#[cfg(target_os = "linux")]
fn print_output(fragments: &[infrastructure_atspi::service::FragmentReview]) {
    for piece in fragments {
        let startup_state = piece.range_extent.startup_state();
        let end_point = piece.range_extent.end_point();
        println!(
            "{startup_state}:{end_point}\t{:?}\t{:?}",
            piece.strip_off,
            piece.spoken_text.as_str()
        );
    }
}

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut call_arguments = std::env::args().skip(1);
    let bus = call_arguments
        .next()
        .ok_or("Falta el bus de la aplicación")?;
    let file_path = call_arguments
        .next()
        .ok_or("Falta la ruta del campo de texto")?;
    let connection = connect_bus_accessibility(
        &BusEnvironment::of_process(),
        Duration::from_secs(2),
        |_| {},
    )?;
    let mut service = ServiceMirror::new(
        connection.accessibility,
        connection.direction_value,
        LimitsMirror::default(),
        AtspiServiceConfig::with_environment(Some("1")),
    )?;
    service.incorporate(&AccessibleObject {
        sender: bus.clone(),
        file_path: "/org/a11y/atspi/accessible/root".to_owned(),
    });
    let mut request = RequestReview::new(ReferenceObject {
        sender: &bus,
        file_path: &file_path,
    });
    let current_status = loop {
        let current_status = service.advance_review(&mut request)?;
        if current_status != StateReview::InProgress {
            break current_status;
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    println!("{current_status:?}");
    print_output(request.fragments());
    service.shut()?;
    if current_status == StateReview::FailedAttempt {
        return Err("Falló la consulta de texto visible".into());
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn main() -> std::process::ExitCode {
    eprintln!("La prueba de revisión visible requiere Linux con AT-SPI.");
    std::process::ExitCode::FAILURE
}
