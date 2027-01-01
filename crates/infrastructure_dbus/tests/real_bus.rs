//! Linux integration with a private bus and a private properties service.
//!
//! Launches `dbus-daemon --print-address`, waits for its real address (with `guid`) on the daemon's
//! own output, and connects with that address, by path and by abstract name. It requires
//! `dbus-daemon` and, for the properties service, `python3` with `gi` (packages `python3-gi` and
//! `gir1.2-glib-2.0`). If something is missing, the test fails with the reason: it is not skipped
//! silently. The `_on_broker` variants run the same against a private `dbus-broker` (f02.031). On
//! other systems the test is explicitly skipped and recorded as ignored.

#![forbid(unsafe_code)]

#[cfg(target_os = "linux")]
mod common;

#[cfg(not(target_os = "linux"))]
#[test]
#[ignore = "las pruebas del bus real requieren linux, dbus-daemon y python3-gi"]
fn real_bus_requires_linux() {}

#[cfg(target_os = "linux")]
mod linux {
    use std::error::Error;
    use std::fs::{self, DirBuilder, File};
    use std::io::{self, Read, Write};
    use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    use std::path::PathBuf;
    use std::process::{Child, ChildStdout, Command, Stdio};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::mpsc;
    use std::thread;
    use std::time::{Duration, Instant};

    use ffi_linux::{InterestSocket, send_bytes, send_with_descriptors, wait_socket};
    use infrastructure_dbus::{
        Amount, ClientLoop, ConfigurationLoop, ConnectionUnix, DataFields, DestinationProperties,
        DirectoryPath, EndRequest, ErrorAuthenticationConnection, ErrorCable, ErrorConnection,
        ErrorLoop, Flags, IdentifierRequest, InputConnection, LoopDbus, MessageText,
        MethodSignature, ObjectDiagnostic, OrderBytes, Pickup, Reading, ReasonEnd, Reception,
        RequestBus, RequestFinished, ResponseReleaseName, ResponseRequestName, StringValue,
        TableRequests, ThreadLoop, TypeMessage, TypeUnique, TypedProperty, WriterMessage,
        authenticate_connection, classify_response, decode_change_owner, decode_response_empties,
        decode_response_get, decode_response_get_all, decode_response_get_name_owner,
        decode_response_hello, decode_response_introspect, decode_response_machine_id,
        decode_response_name_has_owner, decode_response_ping, decode_response_release_name,
        decode_response_request_name,
    };

    type Outcome<T> = Result<T, Box<dyn Error>>;
    type Change = (String, String, String);
    type Descriptors = [Option<OwnedFd>; 4];
    const TIMEOUT: Duration = Duration::from_secs(5);
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    const SERVICE: &str = "org.blindtext.Test";
    const PATH_SERVICE: &[u8] = b"/org/blindtext/Test";

    /// How the private bus listens, and therefore how it prints its address.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Transport {
        /// `unix:path=`: a socket file inside the private directory.
        DirectoryPath,
        /// `unix:abstract=`: a name in the Linux abstract namespace, with no file.
        AbstractConcept,
        /// A private `dbus-broker` on a socket file, started by socket activation.
        Broker,
    }

    struct DirectoryPrivate(PathBuf);

    impl DirectoryPrivate {
        fn new() -> io::Result<Self> {
            let folder = std::env::temp_dir().join(format!(
                "blindtext-bus-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            DirBuilder::new().mode(0o700).create(&folder)?;
            Ok(Self(folder))
        }
    }

    impl Drop for DirectoryPrivate {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    struct ProcessPrivate {
        child: Child,
        output_result: Option<ChildStdout>,
        registration: PathBuf,
    }

    impl ProcessPrivate {
        /// Launches the command with standard output on its own pipe, to read its first line.
        fn launch(
            reader_command: &mut Command,
            registration: PathBuf,
            dependency: &str,
        ) -> Outcome<Self> {
            let faults = File::create(&registration)?;
            let mut child = reader_command
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(faults)
                .spawn()
                .map_err(|error| {
                    io::Error::other(format!("setup linux: se requiere {dependency}: {error}"))
                })?;
            let output_result = child.stdout.take();
            Ok(Self {
                child,
                output_result,
                registration,
            })
        }

        /// First line of standard output, waited for with `poll` up to the deadline. It does not
        /// sleep: the process wakes the wait when it writes or when it exits.
        fn first_line(&mut self) -> Outcome<String> {
            let upper_bound = Instant::now() + TIMEOUT;
            let mut text_line = Vec::new();
            let mut partial = [0_u8; 256];
            loop {
                let output_result = self
                    .output_result
                    .as_mut()
                    .ok_or("la salida del subproceso ya se leyó")?;
                wait_socket(output_result.as_fd(), InterestSocket::Reading, upper_bound)?;
                let read_values = output_result.read(&mut partial)?;
                if read_values == 0 {
                    return Err(self.completed_record().into());
                }
                text_line.extend_from_slice(&partial[..read_values]);
                if let Some(end_point) = text_line.iter().position(|byte| *byte == b'\n') {
                    text_line.truncate(end_point);
                    return Ok(String::from_utf8(text_line)?);
                }
            }
        }

        /// The reason the subprocess closed its output without announcing that it was ready.
        fn completed_record(&mut self) -> io::Error {
            // one that closed its output and goes on is killed when this value is dropped
            let current_status = match self.child.try_wait() {
                Ok(Some(status)) => status.to_string(),
                Ok(None) => "still running".to_owned(),
                Err(error) => error.to_string(),
            };
            let registration = fs::read_to_string(&self.registration).unwrap_or_default();
            io::Error::other(format!(
                "setup linux: el subproceso terminó con {current_status} sin avisar que estaba listo: {registration}"
            ))
        }
    }

    impl Drop for ProcessPrivate {
        fn drop(&mut self) {
            // Only the child created by this test is terminated, never processes by name.
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    struct BusPrivate {
        // The fields are destroyed in this order: the daemon before its directory.
        procedure: ProcessPrivate,
        directory: DirectoryPrivate,
        /// The address the daemon printed, with its real `guid`.
        direction_value: String,
    }

    impl BusPrivate {
        fn launch(transport: Transport) -> Outcome<Self> {
            let directory = DirectoryPrivate::new()?;
            if transport == Transport::Broker {
                return Self::launch_broker(directory);
            }
            let listens = match transport {
                Transport::DirectoryPath | Transport::Broker => {
                    crate::common::address::unix_path_address(&directory.0.join("bus.sock"))
                }
                Transport::AbstractConcept => crate::common::address::unix_path_address(
                    &directory.0.join("bus"),
                )
                .replacen("path=", "abstract=", 1),
            };
            let mut reader_command = Command::new("dbus-daemon");
            reader_command
                .args(["--session", "--nofork", "--nopidfile", "--print-address"])
                .arg(format!("--address={listens}"));
            let mut procedure = ProcessPrivate::launch(
                &mut reader_command,
                directory.0.join("daemon.log"),
                "dbus-daemon",
            )?;
            // The daemon prints the address once it is already listening: there is no race with
            // bind and listen.
            let direction_value = procedure.first_line()?;
            let name_prefix = match transport {
                Transport::DirectoryPath | Transport::Broker => "unix:path=",
                Transport::AbstractConcept => "unix:abstract=",
            };
            assert!(
                direction_value.starts_with(name_prefix),
                "dirección inesperada: {direction_value}"
            );
            assert!(
                direction_value.contains(",guid="),
                "la dirección real trae guid: {direction_value}"
            );
            Ok(Self {
                procedure,
                directory,
                direction_value,
            })
        }

        // Starts dbus-broker the way the AT-SPI launcher does, on a socket passed by activation.
        fn launch_broker(directory: DirectoryPrivate) -> Outcome<Self> {
            let socket = directory.0.join("bus.sock");
            let mut reader_command = Command::new("systemd-socket-activate");
            reader_command
                .args([
                    "-E",
                    "XDG_RUNTIME_DIR",
                    "-E",
                    "DBUS_SESSION_BUS_ADDRESS",
                    "-l",
                ])
                .arg(&socket)
                .args(["dbus-broker-launch", "--scope", "user"]);
            let procedure = ProcessPrivate::launch(
                &mut reader_command,
                directory.0.join("broker.log"),
                "systemd-socket-activate, dbus-broker and a user session bus",
            )?;
            let upper_bound = Instant::now() + TIMEOUT;
            while !socket.exists() {
                if Instant::now() >= upper_bound {
                    return Err("setup linux: dbus-broker did not open its socket".into());
                }
                thread::sleep(Duration::from_millis(5));
            }
            let direction_value = crate::common::address::unix_path_address(&socket);
            Ok(Self {
                procedure,
                directory,
                direction_value,
            })
        }

        /// The uid of the test process, which is the one that authenticates `EXTERNAL`.
        fn uid() -> Outcome<u32> {
            Ok(fs::metadata("/proc/self")?.uid())
        }

        fn service_properties(&self) -> Outcome<ProcessPrivate> {
            let mut reader_command = Command::new("/usr/bin/python3");
            reader_command.args(["-c", SERVICE_PYTHON, &self.direction_value]);
            let mut procedure = ProcessPrivate::launch(
                &mut reader_command,
                self.directory.0.join("gio.log"),
                "/usr/bin/python3 con gi y Gio (paquetes python3-gi y gir1.2-glib-2.0)",
            )?;
            let notice = procedure.first_line()?;
            assert_eq!(notice, "listo");
            Ok(procedure)
        }
    }

    /// Connects to the daemon's address, retrying for a bounded time if it is not serving yet.
    fn connect_with_retry(direction_value: &str, upper_bound: Instant) -> Outcome<ConnectionUnix> {
        loop {
            match ConnectionUnix::establish_connection(direction_value, upper_bound) {
                Ok(connection) => return Ok(connection),
                Err(ErrorConnection::Platform(error))
                    if matches!(
                        error.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                    ) && Instant::now() < upper_bound =>
                {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(error) => return Err(error.into()),
            }
        }
    }

    struct Client<'a> {
        connection: ConnectionUnix,
        input_entry: InputConnection<'a>,
        changes: Vec<Change>,
        serial: u32,
    }

    impl<'a> Client<'a> {
        fn establish_connection(bus: &BusPrivate, storage: &'a mut [u8]) -> Outcome<Self> {
            let upper_bound = Instant::now() + TIMEOUT;
            let mut connection = connect_with_retry(&bus.direction_value, upper_bound)?;
            // dbus-daemon prints its guid; a socket-activated broker address has none.
            assert_eq!(
                connection.guid_expected().is_some(),
                bus.direction_value.contains(",guid="),
                "the guid in the address is verified while authenticating"
            );
            let mut reception = Reception::new(storage);
            let descriptors = authenticate_connection(
                &mut connection,
                BusPrivate::uid()?,
                true,
                &mut reception,
                upper_bound,
            )?;
            assert!(descriptors, "el bus privado acepta pasar descriptores");
            Ok(Self {
                connection,
                input_entry: InputConnection::new(reception, descriptors),
                changes: Vec::new(),
                serial: 0,
            })
        }

        fn next_serial(&mut self) -> u32 {
            self.serial += 1;
            self.serial
        }

        fn transmit_message(&self, mut bytes: &[u8], upper_bound: Instant) -> Outcome<()> {
            while !bytes.is_empty() {
                ensure_timeout(upper_bound)?;
                match send_bytes(self.connection.as_fd(), bytes) {
                    Ok(0) => return Err(io::Error::other("escritura sin progreso").into()),
                    Ok(quantity) => bytes = &bytes[quantity..],
                    Err(errno) => match io::Error::from_raw_os_error(errno.raw_os_error()).kind() {
                        io::ErrorKind::Interrupted => {}
                        io::ErrorKind::WouldBlock => {
                            wait_socket(
                                self.connection.as_fd(),
                                InterestSocket::Writing,
                                upper_bound,
                            )?;
                        }
                        _ => return Err(errno.into()),
                    },
                }
            }
            Ok(())
        }

        /// Sends the message with a descriptor attached to the first byte, and the rest, if any,
        /// separately.
        fn send_with_descriptor(
            &self,
            bytes: &[u8],
            descriptor: BorrowedFd<'_>,
            upper_bound: Instant,
        ) -> Outcome<()> {
            loop {
                ensure_timeout(upper_bound)?;
                match send_with_descriptors(self.connection.as_fd(), bytes, &[descriptor]) {
                    Ok(quantity) => return self.transmit_message(&bytes[quantity..], upper_bound),
                    Err(errno) => match io::Error::from_raw_os_error(errno.raw_os_error()).kind() {
                        io::ErrorKind::Interrupted => {}
                        io::ErrorKind::WouldBlock => {
                            wait_socket(
                                self.connection.as_fd(),
                                InterestSocket::Writing,
                                upper_bound,
                            )?;
                        }
                        _ => return Err(errno.into()),
                    },
                }
            }
        }

        /// Waits for the next complete message and returns it together with its descriptors.
        fn receive(&mut self, upper_bound: Instant) -> Outcome<(Vec<u8>, Descriptors)> {
            loop {
                ensure_timeout(upper_bound)?;
                let mut descriptors: Descriptors = [None, None, None, None];
                if let Some(bytes) = self
                    .input_entry
                    .with_first_message(&mut descriptors, |correspondence| {
                        correspondence.bytes().to_vec()
                    })?
                {
                    return Ok((bytes, descriptors));
                }
                match self.input_entry.read_from(&self.connection)? {
                    Reading::Bytes(_) => {}
                    Reading::WithoutData => {
                        wait_socket(
                            self.connection.as_fd(),
                            InterestSocket::Reading,
                            upper_bound,
                        )?;
                    }
                    Reading::ClosedState => {
                        return Err(io::Error::other("el bus cerró la conexión").into());
                    }
                }
            }
        }

        fn observe(&mut self, correspondence: &MessageText<'_>) -> Outcome<()> {
            if let Some(change_event) = decode_change_owner(correspondence)? {
                self.changes.push((
                    change_event.object_name.to_owned(),
                    change_event.owner_previous.to_owned(),
                    change_event.owner_new.to_owned(),
                ));
            }
            Ok(())
        }

        fn invoke(&mut self, bytes: &[u8]) -> Outcome<Vec<u8>> {
            let serial = MessageText::decode_message(bytes)?.masthead().fixed.serial;
            let upper_bound = Instant::now() + TIMEOUT;
            self.transmit_message(bytes, upper_bound)?;
            loop {
                let (bytes, _) = self.receive(upper_bound)?;
                let correspondence = MessageText::decode_message(&bytes)?;
                self.observe(&correspondence)?;
                if correspondence.masthead().data_fields.serial_response == Some(serial) {
                    if correspondence.masthead().fixed.value_type != TypeMessage::ReturnMethod {
                        return Err(io::Error::other(format!(
                            "el bus devolvió un error: {:?}",
                            correspondence.masthead().data_fields.name_error
                        ))
                        .into());
                    }
                    return Ok(bytes);
                }
            }
        }

        fn submit_request(&mut self, submission: RequestBus<'_>) -> Outcome<Vec<u8>> {
            let serial = self.next_serial();
            let mut buffer_data = [0_u8; 1024];
            let bytes = submission.author(&mut buffer_data, OrderBytes::Small, serial)?;
            self.invoke(bytes)
        }

        /// Sends the call that `author` builds with a new serial and returns its reply.
        fn call(
            &mut self,
            author: impl for<'b> FnOnce(&'b mut [u8], u32) -> Result<&'b [u8], ErrorCable>,
        ) -> Outcome<Vec<u8>> {
            let serial = self.next_serial();
            let mut buffer_data = [0_u8; 1024];
            let bytes = author(&mut buffer_data, serial)?;
            self.invoke(bytes)
        }

        fn wait_change(&mut self, anticipated: &Change) -> Outcome<()> {
            let upper_bound = Instant::now() + TIMEOUT;
            while !self.changes.contains(anticipated) {
                let (bytes, _) = self.receive(upper_bound)?;
                self.observe(&MessageText::decode_message(&bytes)?)?;
            }
            Ok(())
        }
    }

    fn ensure_timeout(upper_bound: Instant) -> io::Result<()> {
        if Instant::now() >= upper_bound {
            Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "se agotó el plazo de la prueba linux",
            ))
        } else {
            Ok(())
        }
    }

    /// `Hello`: returns the unique name the bus assigned.
    fn greet(client: &mut Client<'_>) -> Outcome<String> {
        let response = client.submit_request(RequestBus::Hello)?;
        Ok(decode_response_hello(&MessageText::decode_message(&response)?)?.to_owned())
    }

    fn response_empties(bytes: &[u8]) -> Outcome<()> {
        Ok(decode_response_empties(&MessageText::decode_message(
            bytes,
        )?)?)
    }

    fn has_owner(client: &mut Client<'_>, object_name: &str) -> Outcome<bool> {
        let response = client.submit_request(RequestBus::NameHasOwner(object_name))?;
        Ok(decode_response_name_has_owner(
            &MessageText::decode_message(&response)?,
        )?)
    }

    fn request_name(client: &mut Client<'_>, object_name: &str) -> Outcome<ResponseRequestName> {
        let response = client.submit_request(RequestBus::RequestName(object_name, 0))?;
        Ok(decode_response_request_name(&MessageText::decode_message(
            &response,
        )?)?)
    }

    fn release_name(client: &mut Client<'_>, object_name: &str) -> Outcome<ResponseReleaseName> {
        let response = client.submit_request(RequestBus::ReleaseName(object_name))?;
        Ok(decode_response_release_name(&MessageText::decode_message(
            &response,
        )?)?)
    }

    fn manage_a_bus_private(transport: Transport) -> Outcome<()> {
        let bus = BusPrivate::launch(transport)?;
        let mut storage = vec![0_u8; 65536];
        let mut client = Client::establish_connection(&bus, &mut storage)?;
        let unique = greet(&mut client)?;
        assert!(unique.starts_with(':'));
        let object_name = "org.blindtext.Integration";
        let rule_set = "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged'";
        response_empties(&client.submit_request(RequestBus::AddMatch(rule_set))?)?;
        take_and_release(&mut client, object_name, unique)?;
        response_empties(&client.submit_request(RequestBus::RemoveMatch(rule_set))?)?;
        no_change_without_rule(&mut client)
    }

    /// Takes a name, asks for it again and releases it twice.
    fn take_and_release(client: &mut Client<'_>, name: &str, unique: String) -> Outcome<()> {
        assert!(!has_owner(client, name)?);
        let taken = [request_name(client, name)?, request_name(client, name)?];
        assert_eq!(
            taken,
            [
                ResponseRequestName::OwnerPrimary,
                ResponseRequestName::AlreadyIsOwner
            ]
        );
        client.wait_change(&(name.to_owned(), String::new(), unique.clone()))?;
        assert!(has_owner(client, name)?);
        let owner = client.submit_request(RequestBus::GetNameOwner(name))?;
        let owner = MessageText::decode_message(&owner)?;
        assert_eq!(decode_response_get_name_owner(&owner)?, unique);
        assert_eq!(release_name(client, name)?, ResponseReleaseName::Freed);
        client.wait_change(&(name.to_owned(), unique, String::new()))?;
        assert!(!has_owner(client, name)?);
        assert_eq!(
            release_name(client, name)?,
            ResponseReleaseName::Nonexistent
        );
        Ok(())
    }

    /// Checks that a change is not told once its rule is gone.
    fn no_change_without_rule(client: &mut Client<'_>) -> Outcome<()> {
        let name = "org.blindtext.WithoutRule";
        assert_eq!(
            request_name(client, name)?,
            ResponseRequestName::OwnerPrimary
        );
        // This reply acts as a barrier: the previous change was already processed by the same bus.
        assert!(has_owner(client, name)?);
        assert!(client.changes.iter().all(|change| change.0 != name));
        assert_eq!(release_name(client, name)?, ResponseReleaseName::Freed);
        Ok(())
    }

    #[test]
    fn tracks_owner_changes_on_a_private_addressed_bus() -> Outcome<()> {
        manage_a_bus_private(Transport::DirectoryPath)
    }

    #[test]
    fn tracks_owner_changes_on_a_private_abstract_bus() -> Outcome<()> {
        manage_a_bus_private(Transport::AbstractConcept)
    }

    #[test]
    fn tracks_owner_changes_on_a_private_broker() -> Outcome<()> {
        manage_a_bus_private(Transport::Broker)
    }

    #[test]
    fn bus_answers_ping_and_machine_id_on_daemon() -> Outcome<()> {
        bus_answers_ping_and_machine_id(Transport::DirectoryPath)
    }

    #[test]
    fn bus_answers_ping_and_machine_id_on_broker() -> Outcome<()> {
        bus_answers_ping_and_machine_id(Transport::Broker)
    }

    fn bus_answers_ping_and_machine_id(transport: Transport) -> Outcome<()> {
        let bus = BusPrivate::launch(transport)?;
        let mut storage = vec![0_u8; 8192];
        let mut client = Client::establish_connection(&bus, &mut storage)?;
        greet(&mut client)?;
        let accessible_object = ObjectDiagnostic {
            destination: Some("org.freedesktop.DBus"),
            path: DirectoryPath::new(b"/org/freedesktop/DBus")?,
        };
        let response =
            client.call(|b, serial| accessible_object.ping(b, OrderBytes::Small, serial))?;
        decode_response_ping(&MessageText::decode_message(&response)?)?;
        check_machine_id(&mut client, &accessible_object)?;
        check_introspection(&mut client, &accessible_object)
    }

    fn check_machine_id(client: &mut Client<'_>, bus: &ObjectDiagnostic<'_>) -> Outcome<()> {
        let response = client.call(|b, serial| bus.machine_id(b, OrderBytes::Large, serial))?;
        let id = decode_response_machine_id(&MessageText::decode_message(&response)?)?;
        assert_eq!(id.len(), 32);
        Ok(())
    }

    /// The bus describes its own object: the borrowed text carries its interface.
    fn check_introspection(client: &mut Client<'_>, bus: &ObjectDiagnostic<'_>) -> Outcome<()> {
        let response = client.call(|b, serial| bus.introspect(b, OrderBytes::Small, serial))?;
        let xml = decode_response_introspect(&MessageText::decode_message(&response)?)?;
        assert!(xml.contains("org.freedesktop.DBus.Introspectable"));
        Ok(())
    }

    /// Why a request failed, or `None` if it got a reply.
    type Reason = Option<String>;

    fn name_of_error(correspondence: &MessageText<'_>) -> String {
        correspondence
            .masthead()
            .data_fields
            .name_error
            .and_then(|object_name| object_name.text().ok())
            .unwrap_or("")
            .to_owned()
    }

    /// The reason for a finished request: the remote error name or how it ended.
    fn reason_code(end_point: EndRequest, correspondence: Option<&MessageText<'_>>) -> Reason {
        match end_point {
            EndRequest::Response => None,
            EndRequest::ErrorRemote => Some(correspondence.map_or_default(name_of_error)),
            EndRequest::Deadline => Some("plazo".to_owned()),
            EndRequest::ClosedState => Some("cerrada".to_owned()),
            EndRequest::CancelledRequest => Some("cancelado".to_owned()),
            EndRequest::OverLimit => Some("excedida".to_owned()),
            EndRequest::Denied => Some("rechazado".to_owned()),
        }
    }

    /// Whether a request that ended well brought the answer to that request, which can be read.
    fn is_answered(completed_record: &RequestFinished<'_>) -> bool {
        completed_record.correspondence().is_ok_and(|answer| {
            let serial = answer.masthead().data_fields.serial_response;
            serial == Some(completed_record.identifier().serial())
        })
    }

    /// The same, and the answer is the one of a ping.
    fn is_ping_answered(completed_record: &RequestFinished<'_>) -> bool {
        let answer = completed_record.correspondence();
        is_answered(completed_record) && answer.is_ok_and(|it| decode_response_ping(&it).is_ok())
    }

    /// Collects results, waiting for the loop's signal without sleeping in a loop, until it has at
    /// least `quantity`.
    fn gather(client: &mut ClientLoop, quantity: usize) -> Outcome<Vec<(u64, Reason)>> {
        let upper_bound = Instant::now() + TIMEOUT;
        let mut collected_items = Vec::with_capacity(quantity);
        while collected_items.len() < quantity {
            let pickup = client.gather(|completed_record| {
                let correspondence = completed_record.correspondence().ok();
                let end_point = completed_record.end_point();
                let reason = if end_point == EndRequest::Response && !is_answered(completed_record)
                {
                    Some("ilegible".to_owned())
                } else {
                    reason_code(end_point, correspondence.as_ref())
                };
                collected_items.push((completed_record.context(), reason));
            });
            if pickup.closed_item && collected_items.len() < quantity {
                return Err(
                    format!("el lazo terminó con {} resultados", collected_items.len()).into(),
                );
            }
            if pickup.completed_jobs == 0 && !client.wait_results(upper_bound)? {
                return Err(format!("faltan resultados: hay {}", collected_items.len()).into());
            }
        }
        Ok(collected_items)
    }

    /// The fiftieth request goes to a service that does not exist.
    const fn destination_of(context: u64) -> &'static str {
        if context == 50 {
            "org.blindtext.DoesNotExist"
        } else {
            "org.freedesktop.DBus"
        }
    }

    // Each context that was sent has one result, and only the fiftieth failed.
    fn verify_hundred(sorted: &[(u64, Reason)]) -> Outcome<()> {
        if !sorted.iter().map(|(context, _)| *context).eq(0..100) {
            return Err("cada pedido debía terminar una vez".into());
        }
        for (context, reason_code) in sorted {
            if *context == 50 {
                let reason_code = reason_code.as_deref().ok_or("el pedido 50 debía fallar")?;
                if !reason_code.ends_with("ServiceUnknown") {
                    return Err(format!("error inesperado: {reason_code}").into());
                }
            } else if reason_code.is_some() {
                return Err(format!("el pedido {context} debía responder").into());
            }
        }
        Ok(())
    }

    // Each context that was sent ended once, because the connection closed.
    fn verify_all_closed(mut results: Vec<(u64, Reason)>, sent: u64) -> Outcome<()> {
        results.sort_by_key(|(context, _)| *context);
        let contexts = results.iter().map(|(context, _)| *context);
        let closed = |(_, reason): &(u64, Reason)| reason.as_deref() == Some("cerrada");
        if contexts.eq(0..sent) && results.iter().all(closed) {
            Ok(())
        } else {
            Err("cada pedido debía terminar por el cierre".into())
        }
    }

    // A repeated result does not stand for a missing one.
    #[test]
    fn repeated_results_are_rejected() {
        let mut results: Vec<(u64, Reason)> = (0..100).map(|context| (context, None)).collect();
        results[50].1 = Some("org.freedesktop.DBus.Error.ServiceUnknown".into());
        assert!(verify_hundred(&results).is_ok());
        results[50] = (49, None);
        assert!(verify_hundred(&results).is_err());
        let closed = |context| (context, Some("cerrada".into()));
        assert!(verify_all_closed([2, 0, 1].map(closed).into(), 3).is_ok());
        assert!(verify_all_closed([0, 0, 0].map(closed).into(), 3).is_err());
    }

    fn request_ping(
        client: &mut ClientLoop,
        context: u64,
        deadline: Option<Duration>,
        destination: &str,
    ) -> Outcome<IdentifierRequest> {
        let accessible_object = ObjectDiagnostic {
            destination: Some(destination),
            path: DirectoryPath::new(b"/org/freedesktop/DBus")?,
        };
        Ok(
            client.send_request(context, deadline, |buffer_data, serial| {
                accessible_object
                    .ping(buffer_data, OrderBytes::Small, serial)
                    .map(<[u8]>::len)
            })?,
        )
    }

    /// Signal function that announces, with the name of the thread running it, each time the
    /// `Mark` signal arrives.
    fn notify_marks(
        marks: mpsc::Sender<Option<String>>,
    ) -> impl FnMut(&MessageText<'_>) + Send + 'static {
        move |event_signal| {
            if event_signal
                .masthead()
                .data_fields
                .member
                .map(StringValue::bytes)
                == Some(b"Marca")
            {
                let _ = marks.send(thread::current().name().map(str::to_owned));
            }
        }
    }

    /// Reads a pipe until its end, which only comes when nobody keeps a copy of the other side.
    fn read_whole(reader: &mut io::PipeReader) -> Outcome<Vec<u8>> {
        let limit = Instant::now() + TIMEOUT;
        let mut whole = Vec::new();
        loop {
            wait_socket(reader.as_fd(), InterestSocket::Reading, limit)?;
            let mut part = [0_u8; 64];
            let count = reader.read(&mut part)?;
            if count == 0 {
                return Ok(whole);
            }
            whole.extend_from_slice(&part[..count]);
        }
    }

    /// The call that the other end received: its serial and who made it.
    fn receive_call(peer: &mut Client<'_>) -> Outcome<(u32, String)> {
        let upper_bound = Instant::now() + TIMEOUT;
        loop {
            let (bytes, _) = peer.receive(upper_bound)?;
            let correspondence = MessageText::decode_message(&bytes)?;
            if correspondence.masthead().fixed.value_type == TypeMessage::CallMethod {
                let sender = correspondence
                    .masthead()
                    .data_fields
                    .sender
                    .ok_or("la llamada no trae remitente")?
                    .text()?
                    .to_owned();
                return Ok((correspondence.masthead().fixed.serial, sender));
            }
        }
    }

    /// Asks with one second of time and gives the call that the other end received.
    fn ping_that_arrived(
        client: &mut ClientLoop,
        peer: &mut Client<'_>,
        name_peer: &str,
    ) -> Outcome<(u32, String)> {
        request_ping(client, 1, Some(Duration::from_secs(1)), name_peer)?;
        receive_call(peer)
    }

    /// The other end replies late, and sends a mark signal. The mark travels the same path as the
    /// reply, so when the mark reaches the loop, the late reply has already passed through it.
    fn respond_late(peer: &mut Client<'_>, destination_mark: &str) -> Outcome<()> {
        let call = receive_call(peer)?;
        answer_late(peer, call, destination_mark)
    }

    /// The reply to a call that was already received.
    fn answer_late(
        peer: &mut Client<'_>,
        (serial, sender): (u32, String),
        destination_mark: &str,
    ) -> Outcome<()> {
        let upper_bound = Instant::now() + TIMEOUT;
        let mut buffer_data = [0_u8; 512];
        let data_fields = DataFields {
            serial_response: Some(serial),
            destination: Some(StringValue::of_text(&sender)),
            signature: Some(MethodSignature::EMPTIES),
            ..DataFields::default()
        };
        let own = peer.next_serial();
        let response = WriterMessage::new(
            &mut buffer_data,
            OrderBytes::Small,
            (TypeMessage::ReturnMethod, Flags::default()),
            own,
            &data_fields,
        )?
        .complete()?;
        peer.transmit_message(response, upper_bound)?;

        let mut data_fields = DataFields::event_signal(
            DirectoryPath::new(b"/org/blindtext/Test")?,
            "org.blindtext.Test",
            "Marca",
            MethodSignature::EMPTIES,
        );
        data_fields.destination = Some(StringValue::of_text(destination_mark));
        let own = peer.next_serial();
        let mark = WriterMessage::new(
            &mut buffer_data,
            OrderBytes::Small,
            (TypeMessage::Signal, Flags::default()),
            own,
            &data_fields,
        )?
        .complete()?;
        peer.transmit_message(mark, upper_bound)
    }

    /// Two greeted clients: the loop's, and a peer that never replies on its own.
    struct Scenario<'a> {
        connection: ConnectionUnix,
        input_entry: InputConnection<'a>,
        object_name: String,
        peer: Client<'a>,
        name_peer: String,
    }

    fn scenario<'a>(
        bus: &BusPrivate,
        storage: &'a mut [u8],
        storage_peer: &'a mut [u8],
    ) -> Outcome<Scenario<'a>> {
        let mut client = Client::establish_connection(bus, storage)?;
        let object_name = greet(&mut client)?;
        let mut peer = Client::establish_connection(bus, storage_peer)?;
        let name_peer = greet(&mut peer)?;
        let Client {
            connection,
            input_entry,
            ..
        } = client;
        Ok(Scenario {
            connection,
            input_entry,
            object_name,
            peer,
            name_peer,
        })
    }

    /// Signal function that gathers the owner changes the loop sees.
    fn notify_changes(
        changes: mpsc::Sender<Change>,
    ) -> impl FnMut(&MessageText<'_>) + Send + 'static {
        move |event_signal| {
            if let Ok(Some(change_event)) = decode_change_owner(event_signal) {
                let _ = changes.send((
                    change_event.object_name.to_owned(),
                    change_event.owner_previous.to_owned(),
                    change_event.owner_new.to_owned(),
                ));
            }
        }
    }

    #[test]
    fn bus_rejects_add_match_without_greeting_on_daemon() -> Outcome<()> {
        bus_rejects_add_match_without_greeting(Transport::DirectoryPath)
    }

    #[test]
    fn bus_rejects_add_match_without_greeting_on_broker() -> Outcome<()> {
        bus_rejects_add_match_without_greeting(Transport::Broker)
    }

    fn bus_rejects_add_match_without_greeting(transport: Transport) -> Outcome<()> {
        let bus = BusPrivate::launch(transport)?;
        let mut a = vec![0_u8; 65536];
        let mut client = Client::establish_connection(&bus, &mut a)?;
        let rule_set = "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged'";
        let serial = client.next_serial();
        let mut buffer_data = [0_u8; 1024];
        let bytes =
            RequestBus::AddMatch(rule_set).author(&mut buffer_data, OrderBytes::Small, serial)?;
        let upper_bound = Instant::now() + TIMEOUT;
        client.transmit_message(bytes, upper_bound)?;
        let (response, _) = client.receive(upper_bound)?;
        let correspondence = MessageText::decode_message(&response)?;
        // Without `Hello`, the bus rejects the rule: if the client does not look at the reply, it
        // seems accepted, and afterwards no signal arrives.
        let error = correspondence
            .masthead()
            .data_fields
            .name_error
            .ok_or("el bus tenía que rechazar el AddMatch sin saludar")?;
        assert_eq!(error.text()?, "org.freedesktop.DBus.Error.AccessDenied");
        Ok(())
    }

    /// A loop over a newly authenticated connection, and a peer greeted with its unique name.
    #[allow(clippy::type_complexity)]
    fn loop_with_notifications<'a>(
        bus: &BusPrivate,
        stored_value: &'a mut [u8],
        saved_peer: &'a mut [u8],
    ) -> Outcome<(
        ThreadLoop,
        ClientLoop,
        mpsc::Receiver<Change>,
        Client<'a>,
        String,
    )> {
        let raw_bytes = Client::establish_connection(bus, stored_value)?;
        let mut peer = Client::establish_connection(bus, saved_peer)?;
        let name_peer = greet(&mut peer)?;
        let Client {
            connection,
            input_entry,
            ..
        } = raw_bytes;
        let (changes, receive_change) = mpsc::channel::<Change>();
        let (threadlet, client) = LoopDbus::fire(
            ConfigurationLoop::default(),
            connection,
            &input_entry,
            notify_changes(changes),
        )?;
        Ok((threadlet, client, receive_change, peer, name_peer))
    }

    const MEASURE_ZBUS: &str = "BLINDTEXT_MEASURE_ZBUS";

    // Sequential pings per series: the full series only with the measurement variable.
    fn ping_count() -> u64 {
        if std::env::var_os(MEASURE_ZBUS).is_some() {
            20_000
        } else {
            50
        }
    }

    // Nanoseconds of each sequential `Peer.Ping` to the bus through this crate's loop.
    fn ping_through_loop(bus: &BusPrivate) -> Outcome<Vec<u64>> {
        let mut a = vec![0_u8; 65536];
        let mut b = vec![0_u8; 8192];
        let Scenario {
            connection,
            input_entry,
            ..
        } = scenario(bus, &mut a, &mut b)?;
        let (threadlet, mut client) = LoopDbus::fire(
            ConfigurationLoop::default(),
            connection,
            &input_entry,
            |_| {},
        )?;
        let mut delays = Vec::new();
        for context in 0..ping_count() {
            let started = Instant::now();
            request_ping(&mut client, context, Some(TIMEOUT), "org.freedesktop.DBus")?;
            assert_eq!(gather(&mut client, 1)?, [(context, None)]);
            delays.push(u64::try_from(started.elapsed().as_nanos())?);
        }
        client.shut()?;
        let _ = threadlet.wait_until_ready();
        Ok(delays)
    }

    // The same pings written and read by this crate on the calling thread, without the loop.
    fn ping_on_calling_thread(bus: &BusPrivate) -> Outcome<Vec<u64>> {
        let mut storage = vec![0_u8; 8192];
        let mut client = Client::establish_connection(bus, &mut storage)?;
        greet(&mut client)?;
        let accessible_object = ObjectDiagnostic {
            destination: Some("org.freedesktop.DBus"),
            path: DirectoryPath::new(b"/org/freedesktop/DBus")?,
        };
        let mut buffer_data = [0_u8; 512];
        let mut delays = Vec::new();
        for _ in 0..ping_count() {
            let started = Instant::now();
            let serial = client.next_serial();
            client.invoke(accessible_object.ping(
                &mut buffer_data,
                OrderBytes::Small,
                serial,
            )?)?;
            delays.push(u64::try_from(started.elapsed().as_nanos())?);
        }
        Ok(delays)
    }

    // The same pings through a zbus connection on zbus's own single-thread runtime.
    fn ping_through_zbus(bus: &BusPrivate) -> Outcome<Vec<u64>> {
        zbus::block_on(async {
            let connection = zbus::connection::Builder::address(bus.direction_value.as_str())
                .build()
                .await?;
            let mut delays = Vec::new();
            for _ in 0..ping_count() {
                let started = Instant::now();
                connection
                    .call_method(
                        Some("org.freedesktop.DBus"),
                        "/org/freedesktop/DBus",
                        Some("org.freedesktop.DBus.Peer"),
                        "Ping",
                        &(),
                    )
                    .await?;
                delays.push(u64::try_from(started.elapsed().as_nanos())?);
            }
            Ok::<_, Box<dyn Error>>(delays)
        })
    }

    // p50, p99 in nanoseconds and round trips per second of a sequential series.
    fn ping_summary(mut delays: Vec<u64>) -> (u64, u64, u64) {
        let total: u64 = delays.iter().sum();
        let per_second = u64::try_from(delays.len()).unwrap_or(0) * 1_000_000_000 / total.max(1);
        delays.sort_unstable();
        let at = |percent: usize| delays[(delays.len() - 1) * percent / 100];
        (at(50), at(99), per_second)
    }

    #[test]
    fn ping_round_trips_against_zbus() -> Outcome<()> {
        let bus = BusPrivate::launch(Transport::DirectoryPath)?;
        // two rounds in rotated order, so no client always runs first on the bus
        for round in 0..2 {
            let mut series = [(0, 0, 0); 3];
            for step in 0..3 {
                let client = (step + round) % 3;
                series[client] = ping_summary(match client {
                    0 => ping_through_loop(&bus)?,
                    1 => ping_on_calling_thread(&bus)?,
                    _ => ping_through_zbus(&bus)?,
                });
            }
            let [ours, direct, theirs] = series;
            eprintln!(
                "ping round={round} count={} loop p50={} ns p99={} ns {}/s; \
                 direct p50={} ns p99={} ns {}/s; zbus p50={} ns p99={} ns {}/s",
                ping_count(),
                ours.0,
                ours.1,
                ours.2,
                direct.0,
                direct.1,
                direct.2,
                theirs.0,
                theirs.1,
                theirs.2
            );
            assert!(ours.2 > 0 && direct.2 > 0 && theirs.2 > 0);
        }
        Ok(())
    }

    #[test]
    fn standard_match_rules_also_deliver() -> Outcome<()> {
        for rule_set in [
            "type='signal',member='NameOwnerChanged'",
            "type='signal'",
            "type='signal',interface='org.freedesktop.DBus'",
        ] {
            a_rule_delivery(rule_set)?;
        }
        Ok(())
    }

    /// With that rule set by the loop, the registration of a foreign name reaches the signal
    /// function.
    fn a_rule_delivery(rule_set: &str) -> Outcome<()> {
        let bus = BusPrivate::launch(Transport::DirectoryPath)?;
        let mut a = vec![0_u8; 65536];
        let mut b = vec![0_u8; 8192];
        let (threadlet, mut client, changes, mut peer, _) =
            loop_with_notifications(&bus, &mut a, &mut b)?;
        call_per_the_loop(&mut client, 1, RequestBus::Hello)?;
        call_per_the_loop(&mut client, 2, RequestBus::AddMatch(rule_set))?;
        request_name(&mut peer, "org.blindtext.Rule")?;
        changes
            .recv_timeout(TIMEOUT)
            .map_err(|_| format!("la regla no entregó el alta: {rule_set}"))?;
        client.shut()?;
        let _ = threadlet.wait_until_ready();
        Ok(())
    }

    /// Sends a call to the bus itself through the loop and waits for it to finish without error.
    fn call_per_the_loop(
        client: &mut ClientLoop,
        context: u64,
        submission: RequestBus<'_>,
    ) -> Outcome<()> {
        client.send_request(context, Some(TIMEOUT), |buffer_data, serial| {
            submission
                .author(buffer_data, OrderBytes::Small, serial)
                .map(<[u8]>::len)
        })?;
        assert_eq!(gather(client, 1)?, [(context, None)]);
        Ok(())
    }

    #[test]
    fn loop_delivers_bus_owner_changes_on_daemon() -> Outcome<()> {
        loop_delivers_bus_owner_changes(Transport::DirectoryPath)
    }

    #[test]
    fn loop_delivers_bus_owner_changes_on_broker() -> Outcome<()> {
        loop_delivers_bus_owner_changes(Transport::Broker)
    }

    fn loop_delivers_bus_owner_changes(transport: Transport) -> Outcome<()> {
        let bus = BusPrivate::launch(transport)?;
        let mut a = vec![0_u8; 65536];
        let mut b = vec![0_u8; 8192];
        let (threadlet, mut client, changes, mut peer, name_peer) =
            loop_with_notifications(&bus, &mut a, &mut b)?;
        // The reader's path: `Hello` first, and then the subscription.
        call_per_the_loop(&mut client, 1, RequestBus::Hello)?;
        let rule_set = "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged'";
        call_per_the_loop(&mut client, 2, RequestBus::AddMatch(rule_set))?;
        let claimed = "org.blindtext.Coexistence";
        assert_eq!(
            request_name(&mut peer, claimed)?,
            ResponseRequestName::OwnerPrimary
        );
        let addition = changes.recv_timeout(TIMEOUT)?;
        assert_eq!(
            addition,
            (claimed.to_owned(), String::new(), name_peer.clone())
        );
        assert_eq!(
            release_name(&mut peer, claimed)?,
            ResponseReleaseName::Freed
        );
        let removal_event = changes.recv_timeout(TIMEOUT)?;
        assert_eq!(
            removal_event,
            (claimed.to_owned(), name_peer, String::new())
        );
        client.shut()?;
        assert_eq!(threadlet.wait_until_ready()?, ReasonEnd::Stopped);
        Ok(())
    }

    #[test]
    fn loop_chains_100_requests_and_only_missing_service_fails_on_daemon() -> Outcome<()> {
        loop_chains_100_requests_and_only_missing_service_fails(Transport::DirectoryPath)
    }

    #[test]
    fn loop_chains_100_requests_and_only_missing_service_fails_on_broker() -> Outcome<()> {
        loop_chains_100_requests_and_only_missing_service_fails(Transport::Broker)
    }

    fn loop_chains_100_requests_and_only_missing_service_fails(
        transport: Transport,
    ) -> Outcome<()> {
        let bus = BusPrivate::launch(transport)?;
        let mut a = vec![0_u8; 65536];
        let mut b = vec![0_u8; 8192];
        let Scenario {
            connection,
            input_entry,
            ..
        } = scenario(&bus, &mut a, &mut b)?;
        let (threadlet, mut client) = LoopDbus::fire(
            ConfigurationLoop::default(),
            connection,
            &input_entry,
            |_| {},
        )?;
        for context in 0..100_u64 {
            request_ping(&mut client, context, Some(TIMEOUT), destination_of(context))?;
        }
        let mut results = gather(&mut client, 100)?;
        results.sort_by_key(|(context, _)| *context);
        verify_hundred(&results)?;
        // The connection stays healthy after a request's error.
        request_ping(&mut client, 100, Some(TIMEOUT), "org.freedesktop.DBus")?;
        assert_eq!(gather(&mut client, 1)?, [(100, None)]);
        assert_eq!(client.requests_in_flight(), 0);
        client.shut()?;
        assert_eq!(threadlet.wait_until_ready()?, ReasonEnd::Stopped);
        Ok(())
    }

    #[test]
    fn expired_deadline_ends_request_and_ignores_late_reply() -> Outcome<()> {
        let bus = BusPrivate::launch(Transport::DirectoryPath)?;
        let mut a = vec![0_u8; 8192];
        let mut b = vec![0_u8; 8192];
        let Scenario {
            connection,
            input_entry,
            object_name,
            mut peer,
            name_peer,
        } = scenario(&bus, &mut a, &mut b)?;
        let (marks, receive_mark) = mpsc::channel::<Option<String>>();
        let (threadlet, mut client) = LoopDbus::fire(
            ConfigurationLoop::default(),
            connection,
            &input_entry,
            notify_marks(marks),
        )?;
        let startup_state = Instant::now();
        // the call has to go out before its time, or there would be no late reply
        let call = ping_that_arrived(&mut client, &mut peer, &name_peer)?;
        let results = gather(&mut client, 1)?;
        assert_eq!(results, [(1, Some("plazo".to_owned()))]);
        assert!(startup_state.elapsed() >= Duration::from_millis(990));

        answer_late(&mut peer, call, &object_name)?;
        // Signals arrive on the loop's thread.
        let thread_of_the_signal = receive_mark.recv_timeout(TIMEOUT)?;
        assert_eq!(thread_of_the_signal.as_deref(), Some("hilo_bus"));
        // The late reply already passed through the loop and produced no other result.
        let pickup = client.gather(|_| {});
        assert_eq!(
            pickup,
            Pickup {
                completed_jobs: 0,
                closed_item: false
            }
        );
        // The loop stays alive and matches new requests.
        request_ping(&mut client, 2, None, "org.freedesktop.DBus")?;
        assert_eq!(gather(&mut client, 1)?, [(2, None)]);
        client.shut()?;
        assert_eq!(threadlet.wait_until_ready()?, ReasonEnd::Stopped);
        Ok(())
    }

    // Once a later request has its answer, the first one has gone out and cannot be taken back.
    fn ping_that_went_out(client: &mut ClientLoop, peer: &str) -> Outcome<IdentifierRequest> {
        let id = request_ping(client, 1, None, peer)?;
        request_ping(client, 4, None, "org.freedesktop.DBus")?;
        assert_eq!(gather(client, 1)?, [(4, None)]);
        Ok(id)
    }

    #[test]
    fn cancellation_ignores_late_response() -> Outcome<()> {
        let bus = BusPrivate::launch(Transport::DirectoryPath)?;
        let mut a = vec![0_u8; 8192];
        let mut b = vec![0_u8; 8192];
        let Scenario {
            connection,
            input_entry,
            object_name,
            mut peer,
            name_peer,
        } = scenario(&bus, &mut a, &mut b)?;
        let (marks, receive_mark) = mpsc::channel::<Option<String>>();
        let (threadlet, mut client) = LoopDbus::fire(
            ConfigurationLoop::default(),
            connection,
            &input_entry,
            notify_marks(marks),
        )?;
        let id = ping_that_went_out(&mut client, &name_peer)?;
        assert!(client.cancel(id)?);
        assert!(!client.cancel(id)?, "cancelar dos veces no hace nada");
        // The request sent afterwards completes after the loop handled the cancellation.
        request_ping(&mut client, 2, None, "org.freedesktop.DBus")?;
        assert_eq!(
            gather(&mut client, 2)?,
            [(1, Some("cancelado".to_owned())), (2, None)]
        );
        assert!(!client.cancel(id)?, "el identificador viejo ya no vale");

        respond_late(&mut peer, &object_name)?;
        receive_mark.recv_timeout(TIMEOUT)?;
        // The late reply of the cancelled request completes nothing.
        assert_eq!(client.gather(|_| {}).completed_jobs, 0);
        request_ping(&mut client, 3, None, "org.freedesktop.DBus")?;
        assert_eq!(gather(&mut client, 1)?, [(3, None)]);
        client.shut()?;
        assert_eq!(threadlet.wait_until_ready()?, ReasonEnd::Stopped);
        Ok(())
    }

    #[test]
    fn socket_close_terminates_all_pending_requests() -> Result<(), Box<dyn Error>> {
        let mut bus = BusPrivate::launch(Transport::DirectoryPath)?;
        let mut a = vec![0_u8; 8192];
        let mut b = vec![0_u8; 8192];
        let Scenario {
            connection,
            input_entry,
            peer,
            name_peer,
            ..
        } = scenario(&bus, &mut a, &mut b)?;
        let (threadlet, mut client) = LoopDbus::fire(
            ConfigurationLoop::default(),
            connection,
            &input_entry,
            |_| {},
        )?;
        // The peer never replies: all three stay in flight, with no deadline.
        for context in 0..3_u64 {
            request_ping(&mut client, context, None, &name_peer)?;
        }
        // The bus goes down: its sockets close.
        bus.procedure.child.kill()?;
        let results = gather(&mut client, 3)?;
        verify_all_closed(results, 3)?;
        assert_eq!(threadlet.wait_until_ready()?, ReasonEnd::ConnectionClosed);
        // With the connection closed, the client sees the end, and new requests fail instead of
        // hanging.
        assert!(client.gather(|_| {}).closed_item);
        let new_item = request_ping(&mut client, 9, None, &name_peer);
        assert!(matches!(
            new_item
                .err()
                .and_then(|e| e.downcast::<infrastructure_dbus::ErrorLoop>().ok())
                .as_deref(),
            Some(infrastructure_dbus::ErrorLoop::ClosedState)
        ));
        drop(peer);
        Ok(())
    }

    /// The count of a long run of pings.
    #[derive(Default)]
    struct Stress {
        delivered_items: u64,
        incoming: u64,
        failed_items: u64,
        /// How many times each request finished with a reply.
        seen_items: Vec<u8>,
    }

    impl Stress {
        /// Sends and collects until every request has ended.
        fn run(&mut self, client: &mut ClientLoop, total: u64) -> Outcome<()> {
            let upper_bound = Instant::now() + Duration::from_secs(120);
            while self.incoming < total {
                self.fill_window(client, total)?;
                let pickup = self.collect(client);
                let ended = pickup.closed_item && self.incoming < total;
                if ended || pickup.completed_jobs == 0 && !client.wait_results(upper_bound)? {
                    let (sent, incoming) = (self.delivered_items, self.incoming);
                    return Err(format!("{sent} enviados, {incoming} recibidos").into());
                }
            }
            Ok(())
        }

        /// Sends until the window is full: one must collect before sending more.
        fn fill_window(&mut self, client: &mut ClientLoop, total: u64) -> Outcome<()> {
            let bus = ObjectDiagnostic {
                destination: Some("org.freedesktop.DBus"),
                path: DirectoryPath::new(b"/org/freedesktop/DBus")?,
            };
            while self.delivered_items < total {
                let outcome = client.send_request(self.delivered_items, None, |buffer, serial| {
                    bus.ping(buffer, OrderBytes::Small, serial).map(<[u8]>::len)
                });
                match outcome {
                    Ok(_) => self.delivered_items += 1,
                    Err(ErrorLoop::RequestsInFlight | ErrorLoop::CommandsFull) => break,
                    Err(error) => return Err(error.into()),
                }
            }
            Ok(())
        }

        fn collect(&mut self, client: &mut ClientLoop) -> Pickup {
            client.gather(|completed_record| {
                self.incoming += 1;
                let mark = usize::try_from(completed_record.context())
                    .ok()
                    .and_then(|position| self.seen_items.get_mut(position));
                match (completed_record.end_point(), mark) {
                    (EndRequest::Response, Some(mark)) if is_ping_answered(completed_record) => {
                        *mark = mark.saturating_add(1);
                    }
                    _ => self.failed_items += 1,
                }
            })
        }
    }

    /// Two threads, the client and the loop, against a private `dbus-daemon`: one hundred thousand
    /// `Peer.Ping` with a window of requests in flight, and each one must finish exactly once with
    /// its reply.
    #[test]
    fn preserves_100k_requests_between_client_and_loop() -> Outcome<()> {
        const TOTAL: u64 = 100_000;
        let bus = BusPrivate::launch(Transport::DirectoryPath)?;
        let mut a = vec![0_u8; 65536];
        let mut b = vec![0_u8; 8192];
        let Scenario {
            connection,
            input_entry,
            ..
        } = scenario(&bus, &mut a, &mut b)?;
        let configuration = ConfigurationLoop {
            requests: 256,
            orders: 512,
            bytes_message: 1024,
            bytes_output: 64 * 1024,
            bytes_reception: 64 * 1024,
        };
        let (threadlet, mut client) =
            LoopDbus::fire(configuration, connection, &input_entry, |_| {})?;
        let mut stress = Stress {
            seen_items: vec![0; usize::try_from(TOTAL)?],
            ..Stress::default()
        };
        let startup_state = Instant::now();
        stress.run(&mut client, TOTAL)?;
        eprintln!(
            "estrés del lazo: {TOTAL} pedidos en {:?}",
            startup_state.elapsed()
        );
        assert_eq!(stress.failed_items, 0, "todos los pedidos debían responder");
        assert!(
            stress.seen_items.iter().all(|times| *times == 1),
            "cada pedido termina exactamente una vez"
        );
        assert_eq!(client.requests_in_flight(), 0);
        assert_eq!(client.gather(|_| {}).completed_jobs, 0, "no sobra ninguno");
        client.shut()?;
        assert_eq!(threadlet.wait_until_ready()?, ReasonEnd::Stopped);
        Ok(())
    }

    fn transmit_ping(
        client: &Client<'_>,
        serial: u32,
        destination: &str,
        upper_bound: Instant,
    ) -> Outcome<()> {
        let accessible_object = ObjectDiagnostic {
            destination: Some(destination),
            path: DirectoryPath::new(b"/org/freedesktop/DBus")?,
        };
        let mut buffer_data = [0_u8; 512];
        let bytes = accessible_object.ping(&mut buffer_data, OrderBytes::Small, serial)?;
        client.transmit_message(bytes, upper_bound)
    }

    fn send_hundred(
        client: &Client<'_>,
        table: &mut TableRequests<u64>,
        upper_bound: Instant,
    ) -> Outcome<()> {
        for context in 0..100_u64 {
            let serial = u32::try_from(context)? + 1;
            table
                .register_entry(serial, context, None)
                .map_err(|rejection| rejection.error)?;
            transmit_ping(client, serial, destination_of(context), upper_bound)?;
        }
        Ok(())
    }

    /// Receives one message, and tells which request it ended, if it ended one.
    fn next_answer(
        client: &mut Client<'_>,
        table: &mut TableRequests<u64>,
        upper_bound: Instant,
    ) -> Outcome<Option<(u64, Reason)>> {
        let (bytes, _) = client.receive(upper_bound)?;
        let message = MessageText::decode_message(&bytes)?;
        Ok(classify_response(&message).and_then(|(serial, end_point)| {
            let context = table.finish_work(serial)?;
            Some((context, reason_code(end_point, Some(&message))))
        }))
    }

    #[test]
    fn table_pairs_100_chained_requests_without_waiting_for_replies() -> Outcome<()> {
        let bus = BusPrivate::launch(Transport::DirectoryPath)?;
        let mut storage = vec![0_u8; 65536];
        let mut client = Client::establish_connection(&bus, &mut storage)?;
        greet(&mut client)?;
        let mut table = TableRequests::<u64>::new(128)?;
        let upper_bound = Instant::now() + TIMEOUT;
        // The hundred go out one after another; the 50th goes to a service that does not exist.
        send_hundred(&client, &mut table, upper_bound)?;
        assert_eq!(table.pending_items(), 100);
        let mut annotations_list = Vec::new();
        while table.pending_items() > 0 {
            annotations_list.extend(next_answer(&mut client, &mut table, upper_bound)?);
        }
        annotations_list.sort_by_key(|(context, _)| *context);
        verify_hundred(&annotations_list)?;
        // The connection stays healthy after a request's error.
        assert!(has_owner(&mut client, "org.freedesktop.DBus")?);
        Ok(())
    }

    #[test]
    fn rejects_guid_that_does_not_match_bus() -> Outcome<()> {
        let bus = BusPrivate::launch(Transport::DirectoryPath)?;
        // The last hexadecimal digit of the real guid is changed.
        let mut direction_value = bus.direction_value.clone();
        let last_item = direction_value.pop().ok_or("dirección vacía")?;
        direction_value.push(if last_item == '0' { '1' } else { '0' });
        let upper_bound = Instant::now() + TIMEOUT;
        let mut connection = connect_with_retry(&direction_value, upper_bound)?;
        let mut storage = [0_u8; 256];
        let mut reception = Reception::new(&mut storage);

        let outcome = authenticate_connection(
            &mut connection,
            BusPrivate::uid()?,
            true,
            &mut reception,
            upper_bound,
        );

        assert!(matches!(
            outcome,
            Err(ErrorAuthenticationConnection::GuidNoMatches)
        ));
        Ok(())
    }

    #[test]
    fn passes_real_descriptor_between_connections_over_bus_on_daemon() -> Outcome<()> {
        passes_real_descriptor_between_connections_over_bus(Transport::DirectoryPath)
    }

    #[test]
    fn passes_real_descriptor_between_connections_over_bus_on_broker() -> Outcome<()> {
        passes_real_descriptor_between_connections_over_bus(Transport::Broker)
    }

    /// Writes in the descriptor that arrived and reads it from the other end of the pipe.
    fn check_pipe(given: OwnedFd, reader: &mut io::PipeReader) -> Outcome<()> {
        File::from(given).write_all(b"hola por el bus")?;
        assert_eq!(read_whole(reader)?, b"hola por el bus");
        Ok(())
    }

    fn check_call_with_descriptor(message: &MessageText<'_>) {
        let masthead = message.masthead();
        assert_eq!(masthead.data_fields.amount_descriptors(), 1);
        assert_eq!(masthead.data_fields.signature_body().bytes(), b"h");
        assert_eq!(
            masthead
                .data_fields
                .member
                .map(infrastructure_dbus::StringValue::bytes),
            Some(&b"Pasar"[..])
        );
        assert!(matches!(
            message.input_values().next(),
            Some(Ok(Amount::Descriptor(0)))
        ));
    }

    /// Calls `Pasar` with one descriptor.
    fn send_descriptor(
        emitter: &mut Client<'_>,
        destination: &str,
        descriptor: BorrowedFd<'_>,
    ) -> Outcome<()> {
        let mut data_fields = DataFields::call_method(
            Some(destination),
            DirectoryPath::new(PATH_SERVICE)?,
            SERVICE,
            "Pasar",
            MethodSignature::new(b"h")?,
        );
        data_fields.descriptors = Some(1);
        let serial = emitter.next_serial();
        let mut buffer_data = [0_u8; 512];
        let mut message = WriterMessage::new(
            &mut buffer_data,
            OrderBytes::Small,
            (TypeMessage::CallMethod, Flags::WITHOUT_RESPONSE),
            serial,
            &data_fields,
        )?;
        message.message_body().write_descriptor(0)?;
        let bytes = message.complete()?;
        emitter.send_with_descriptor(bytes, descriptor, Instant::now() + TIMEOUT)
    }

    /// Waits for a call. The bus also sends its own signals (`NameAcquired`): they are ignored.
    fn receive_with_descriptors(receiver: &mut Client<'_>) -> Outcome<(Vec<u8>, Descriptors)> {
        let upper_bound = Instant::now() + TIMEOUT;
        loop {
            let (bytes, descriptors) = receiver.receive(upper_bound)?;
            let kind = MessageText::decode_message(&bytes)?
                .masthead()
                .fixed
                .value_type;
            if kind == TypeMessage::CallMethod {
                return Ok((bytes, descriptors));
            }
        }
    }

    fn greeted_client<'a>(
        bus: &BusPrivate,
        storage: &'a mut [u8],
    ) -> Outcome<(Client<'a>, String)> {
        let mut client = Client::establish_connection(bus, storage)?;
        let name = greet(&mut client)?;
        Ok((client, name))
    }

    fn passes_real_descriptor_between_connections_over_bus(transport: Transport) -> Outcome<()> {
        let bus = BusPrivate::launch(transport)?;
        let mut storage_to = vec![0_u8; 8192];
        let mut storage_b = vec![0_u8; 8192];
        let (mut emitter, _) = greeted_client(&bus, &mut storage_to)?;
        let (mut receiver, unique_receiver) = greeted_client(&bus, &mut storage_b)?;
        // The pipe is what travels: what goes in one end comes out here.
        let (mut reader, output_writer) = io::pipe()?;

        send_descriptor(&mut emitter, &unique_receiver, output_writer.as_fd())?;
        drop(output_writer);

        let (delivered_value, mut descriptors) = receive_with_descriptors(&mut receiver)?;
        check_call_with_descriptor(&MessageText::decode_message(&delivered_value)?);
        assert!(descriptors[1..].iter().all(Option::is_none));
        let given = descriptors[0].take();
        check_pipe(given.ok_or("el bus no entregó el descriptor")?, &mut reader)
    }

    fn list_strings(amount: Amount<'_>) -> Outcome<Vec<String>> {
        let Amount::List(listing) = amount else {
            return Err(io::Error::other("se esperaba una lista de cadenas").into());
        };
        listing
            .map(|element| match element? {
                Amount::StringValue(string) => Ok(string.text()?.to_owned()),
                _ => Err(io::Error::other("se esperaba una cadena en la lista").into()),
            })
            .collect()
    }

    fn boolean_property(bytes: &[u8]) -> Outcome<bool> {
        let correspondence = MessageText::decode_message(bytes)?;
        let variant = decode_response_get(&correspondence)?;
        assert_eq!(variant.value_type().bytes(), b"b");
        let Amount::Boolean(is_true) = variant.value()? else {
            return Err(io::Error::other("se esperaba una propiedad booleana").into());
        };
        Ok(is_true)
    }

    fn verify_properties_bus(client: &mut Client<'_>) -> Outcome<()> {
        let destination_bus = DestinationProperties {
            destination: "org.freedesktop.DBus",
            path: DirectoryPath::new(b"/org/freedesktop/DBus")?,
            interface: "org.freedesktop.DBus",
        };
        let response = client.call(|buffer, serial| {
            destination_bus.get(buffer, OrderBytes::Large, serial, "Features")
        })?;
        let correspondence = MessageText::decode_message(&response)?;
        let variant = decode_response_get(&correspondence)?;
        assert_eq!(variant.value_type().bytes(), b"as");
        let functions = list_strings(variant.value()?)?;

        let response = client
            .call(|buffer, serial| destination_bus.get_all(buffer, OrderBytes::Small, serial))?;
        let all = lists_of_properties(&MessageText::decode_message(&response)?)?;
        let list_of = |name: &str| {
            all.iter()
                .find(|(own, _)| own == name)
                .map(|(_, list)| list)
        };
        assert_eq!(list_of("Features"), Some(&functions));
        assert!(list_of("Interfaces").is_some_and(|list| !list.is_empty()));
        Ok(())
    }

    /// The properties of the bus that are lists of strings, with their names.
    fn lists_of_properties(message: &MessageText<'_>) -> Outcome<Vec<(String, Vec<String>)>> {
        let mut lists = Vec::new();
        for entry in decode_response_get_all(message)? {
            let (Amount::StringValue(name), Amount::Alternative(value)) = entry? else {
                return Err(io::Error::other("respuesta de propiedades inválida").into());
            };
            if value.value_type().bytes() == b"as" {
                let list = list_strings(value.value()?)?;
                lists.push((name.text()?.to_owned(), list));
            }
        }
        Ok(lists)
    }

    #[test]
    fn queries_bus_properties_and_updates_gio_service_on_daemon() -> Outcome<()> {
        queries_bus_properties_and_updates_gio_service(Transport::DirectoryPath)
    }

    #[test]
    fn queries_bus_properties_and_updates_gio_service_on_broker() -> Outcome<()> {
        queries_bus_properties_and_updates_gio_service(Transport::Broker)
    }

    fn queries_bus_properties_and_updates_gio_service(transport: Transport) -> Outcome<()> {
        let bus = BusPrivate::launch(transport)?;
        let _service = bus.service_properties()?;
        let mut storage = vec![0_u8; 65536];
        let mut client = Client::establish_connection(&bus, &mut storage)?;
        let _ = greet(&mut client)?;
        verify_properties_bus(&mut client)?;
        let destination = DestinationProperties {
            destination: SERVICE,
            path: DirectoryPath::new(PATH_SERVICE)?,
            interface: SERVICE,
        };
        assert!(!is_active(&mut client, &destination)?);
        let property = TypedProperty {
            name: "Activo",
            value_type: TypeUnique::new(b"b")?,
        };
        let response = client.call(|buffer, serial| {
            destination.set(buffer, OrderBytes::Large, serial, property, |writer| {
                writer.write_boolean(true)
            })
        })?;
        response_empties(&response)?;
        assert!(is_active(&mut client, &destination)?);
        Ok(())
    }

    fn is_active(client: &mut Client<'_>, service: &DestinationProperties<'_>) -> Outcome<bool> {
        let response = client
            .call(|buffer, serial| service.get(buffer, OrderBytes::Small, serial, "Activo"))?;
        boolean_property(&response)
    }

    /// Properties service with gio. Announces `ready_state` on its output once it has its name.
    const SERVICE_PYTHON: &str = r#"
import sys
import gi
gi.require_version('Gio', '2.0')
from gi.repository import Gio, GLib
conexion = Gio.DBusConnection.new_for_address_sync(
    sys.argv[1],
    Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION,
    None, None)
interfaz = Gio.DBusNodeInfo.new_for_xml('''
<node><interface name="org.blindtext.Test">
<property name="Activo" type="b" access="readwrite"/>
</interface></node>''').interfaces[0]
estado = {'activo': False}
def obtener(conexion, remitente, ruta, interfaz, propiedad):
    return GLib.Variant('b', estado['activo'])
def fijar(conexion, remitente, ruta, interfaz, propiedad, valor):
    estado['activo'] = valor.unpack()
    return True
registro = conexion.register_object('/org/blindtext/Test', interfaz, None, obtener, fijar)
respuesta = conexion.call_sync(
    'org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus', 'RequestName',
    GLib.Variant('(su)', ('org.blindtext.Test', 0)), GLib.VariantType.new('(u)'),
    Gio.DBusCallFlags.NONE, 2000, None)
if respuesta.unpack() != (1,):
    raise RuntimeError('no se pudo obtener el nombre del servicio de prueba')
print('listo', flush=True)
GLib.MainLoop().run()
"#;
}
