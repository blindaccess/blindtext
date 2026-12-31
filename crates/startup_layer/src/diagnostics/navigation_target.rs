//! `blindtext diagnostics focus`: finds the object that has focus and describes it, one datum per
//! line: application, role, name, description, states, interfaces, attributes and ancestors.
//!
//! builds the mirror like `diagnostics tree`, applies events for a few seconds and searches the
//! mirror for objects with the state `focused`, preferring the one in the active window. then
//! makes the focus batch for that object, to bring up to date what the cache does not carry
//! (attributes and ancestors). equivalent to orca's `dump-focused-object.py`, which was not copied:
//! only what it prints was looked at.

use std::error::Error;

use crate::order::FocusOptions;

type Outcome = Result<(), Box<dyn Error>>;

/// runs the command.
///
/// # Errors
/// could not connect to the accessibility bus, preparation failed, or no object has focus.
pub fn execute(options: &FocusOptions) -> Outcome {
    #[cfg(target_os = "linux")]
    {
        linux::execute(options)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = options;
        Err(crate::diagnostics::texts::ONLY_LINUX.into())
    }
}

#[cfg(target_os = "linux")]
mod geometry;

#[cfg(target_os = "linux")]
mod linux {
    use std::time::{Duration, Instant};

    use accessible_mirror::{
        Mirror, ViewObject,
        navigation_target::{ObjectFocused, ancestor_nodes, search_focused},
        option_flags,
    };
    use application_layer::queries::ResultBatch;
    use domain::State;
    use infrastructure_atspi::batch_events::BatchEvents;
    use infrastructure_atspi::service::{ServiceMirror, sort_batch};
    use infrastructure_atspi::{
        access_path::{AccessibleObject, TIMEOUT_DEREGISTRATION, read_data_application},
        interface_names::INTERFACE_NAMES,
    };
    use messages::text_role;

    use super::{Error, Outcome};
    use crate::diagnostics::bus::{Live, open_live};
    use crate::diagnostics::output_result::{
        Output, names_of_states, number, write_deregistration, write_notice_bus,
    };
    use crate::diagnostics::text_line::{Data, Format};
    use crate::diagnostics::texts;
    use crate::order::FocusOptions;

    /// how long it sleeps at most between checks.
    const WAIT_MAXIMUM: Duration = Duration::from_millis(100);
    /// how many objects are asked about until one confirms that it has the focus.
    const ATTEMPTS_FOCUS: usize = 3;
    /// root path of an application, if the mirror does not know it.
    const ROOT: &str = "/org/a11y/atspi/accessible/root";
    /// common prefix of the at-spi interface names.
    const PREFIX_INTERFACE: &str = "org.a11y.atspi.";

    pub(super) fn execute(options: &FocusOptions) -> Outcome {
        let standard_form = std::io::stdout();
        let mut output_result = Output::new(
            standard_form.lock(),
            if options.json {
                Format::Json
            } else {
                Format::TextContent
            },
        );
        let mut live = open_live()?;
        let outcome = describe_focus(&mut output_result, &mut live, options);
        // closes even if there is no focus; deregistering is a courtesy and does not change the
        // result
        let unregistration = live.close_unregistering(TIMEOUT_DEREGISTRATION)?;
        write_deregistration(&mut output_result, unregistration)?;
        outcome
    }

    fn describe_focus(
        output_result: &mut Output<'_>,
        live: &mut Live,
        options: &FocusOptions,
    ) -> Outcome {
        live.service().discover()?;
        apply_events(output_result, live, options.seconds)?;
        let service = live.service();
        let ConfirmedFocus {
            navigation_target,
            bus,
            file_path,
            batch,
        } = confirm_focus(service)?;
        let root = root_of_application(service.mirror(), navigation_target.id, &bus);
        let project_data = read_data_application(service.bus(), &root);
        output_result.text_line(
            texts::TYPE_FOCUS,
            &[
                ("objeto", format!("{bus}{file_path}").into()),
                ("ventana_activa", navigation_target.window_active.into()),
                ("candidatos", number(navigation_target.candidates)),
                ("lote_completo", batch.complete_item.into()),
                ("lote_vencio", batch.deadline_elapsed.into()),
            ],
        )?;
        output_result.text_line(
            texts::TYPE_APPLICATION,
            &[
                ("bus", bus.as_str().into()),
                ("nombre", name_of_application(service.mirror(), &root)),
                (
                    "toolkit",
                    project_data.name_toolkit.unwrap_or_default().into(),
                ),
                (
                    "version_toolkit",
                    project_data.version_toolkit.unwrap_or_default().into(),
                ),
            ],
        )?;
        dump_object(output_result, service.mirror(), navigation_target)?;
        super::geometry::dump_contents(output_result, service, navigation_target.id)?;
        Ok(())
    }

    /// the focus that its application confirms, with everything that was asked about it.
    struct ConfirmedFocus {
        navigation_target: ObjectFocused,
        bus: String,
        file_path: String,
        batch: ResultBatch,
    }

    /// asks for the focus of the cache what is missing: attributes, up-to-date interfaces and
    /// ancestors. an object that answers that it has no focus leaves its place to the next one.
    fn confirm_focus(service: &mut ServiceMirror) -> Result<ConfirmedFocus, Box<dyn Error>> {
        for _ in 0..ATTEMPTS_FOCUS {
            let candidate = search_focused(service.mirror()).ok_or(texts::WITHOUT_FOCUS)?;
            let (bus, file_path) = service
                .mirror()
                .reference(candidate.id)
                .map(|(bus, file_path)| (bus.to_owned(), file_path.to_owned()))
                .ok_or(texts::WITHOUT_FOCUS)?;
            let batch = service.batch_focus(&bus, &file_path)?;
            let confirmed = search_focused(service.mirror());
            if let Some(navigation_target) = confirmed.filter(|found| found.id == candidate.id) {
                return Ok(ConfirmedFocus {
                    navigation_target,
                    bus,
                    file_path,
                    batch,
                });
            }
        }
        Err(texts::WITHOUT_FOCUS.into())
    }

    /// the application root of the object: the last ancestor if it is an application, and otherwise
    /// the at-spi root path. an object without its whole chain ends in any other thing.
    fn root_of_application(mirror: &Mirror, id: domain::ObjectId, bus: &str) -> AccessibleObject {
        let path = ancestor_nodes(mirror, id)
            .last()
            .filter(|last| {
                let view = mirror.accessible_object(**last);
                view.is_some_and(|view| view.role == domain::Role::ApplicationInstance)
            })
            .and_then(|last_entry| mirror.reference(*last_entry))
            .map_or(ROOT, |(_, path)| path);
        AccessibleObject {
            sender: bus.to_owned(),
            file_path: path.to_owned(),
        }
    }

    /// the name of the application's root object, or empty text if it is not known.
    fn name_of_application(mirror: &Mirror, root: &AccessibleObject) -> Data {
        mirror
            .id_of(&root.sender, &root.file_path)
            .and_then(|id| mirror.accessible_object(id))
            .filter(|view| !view.obsolete(option_flags::OBSOLETE_NAME))
            .and_then(|view| view.object_name)
            .unwrap_or("")
            .into()
    }

    /// applies the events that arrive during `seconds`, so that the mirror is up to date. if the
    /// bus is lost or comes back, it leaves the notice line.
    fn apply_events(output_result: &mut Output<'_>, live: &mut Live, seconds: u64) -> Outcome {
        let upper_bound = Instant::now()
            .checked_add(Duration::from_secs(seconds))
            .unwrap_or_else(Instant::now);
        let mut verification_batch = BatchEvents::new();
        loop {
            // One batch in each turn: an application that never stops talking hides neither the end
            // nor the loss of the bus.
            let has_events = live.populate(&mut verification_batch) > 0;
            if has_events {
                // applied first: it may register a new application
                sort_batch(live.service(), &mut verification_batch, |_| {});
            }
            let currently = Instant::now();
            // the voice that announces this belongs to f11; here it is only recorded
            if let Some(notice) = live.manage(currently) {
                write_notice_bus(output_result, notice)?;
                continue;
            }
            if currently >= upper_bound {
                return Ok(());
            }
            if !has_events {
                live.wait_until_ready(upper_bound.min(currently + WAIT_MAXIMUM));
            }
        }
    }

    /// a text that may be missing or stale: with a value, absent, or pending a query.
    fn fields_text(input_value: Option<&str>, obsolete: bool) -> Vec<(&'static str, Data)> {
        match (input_value, obsolete) {
            (Some(spoken_text), false) => vec![("valor", spoken_text.into())],
            (_, true) => vec![("pendiente", true.into())],
            (None, false) => vec![("ausente", true.into())],
        }
    }

    fn dump_object(
        output_result: &mut Output<'_>,
        mirror: &Mirror,
        navigation_target: ObjectFocused,
    ) -> Outcome {
        let view = mirror
            .accessible_object(navigation_target.id)
            .ok_or(texts::WITHOUT_FOCUS)?;
        output_result.text_line(
            texts::TYPE_FOCUS_ROLE,
            &[
                ("texto", text_role(view.role).into()),
                ("numero", i64::from(view.role.number()).into()),
            ],
        )?;
        output_result.text_line(
            texts::TYPE_FOCUS_NAME,
            &fields_text(view.object_name, view.obsolete(option_flags::OBSOLETE_NAME)),
        )?;
        output_result.text_line(
            texts::TYPE_FOCUS_DESCRIPTION,
            &fields_text(
                view.details,
                view.obsolete(option_flags::OBSOLETE_DESCRIPTION),
            ),
        )?;
        output_result.text_line(
            texts::TYPE_FOCUS_POSITION,
            &[
                ("indice", view.index_in_parent.map_or(-1, i64::from).into()),
                ("hijos", view.amount_children.map_or(-1, i64::from).into()),
            ],
        )?;
        dump_states_and_interfaces(output_result, &view)?;
        dump_attributes(output_result, mirror, &view)?;
        dump_ancestors(output_result, mirror, navigation_target)
    }

    fn dump_states_and_interfaces(
        output_result: &mut Output<'_>,
        view: &ViewObject<'_>,
    ) -> Outcome {
        for object_name in names_of_states(view.states) {
            output_result.text_line(texts::TYPE_FOCUS_STATE, &[("nombre", object_name.into())])?;
        }
        for (_, object_name) in INTERFACE_NAMES
            .iter()
            .filter(|(interface, _)| view.interfaces.has(*interface))
        {
            let short_value = object_name
                .strip_prefix(PREFIX_INTERFACE)
                .unwrap_or(object_name);
            output_result.text_line(
                texts::TYPE_FOCUS_INTERFACE,
                &[("nombre", short_value.into())],
            )?;
        }
        Ok(())
    }

    fn dump_attributes(
        output_result: &mut Output<'_>,
        mirror: &Mirror,
        view: &ViewObject<'_>,
    ) -> Outcome {
        if view.obsolete(option_flags::OBSOLETE_ATTRIBUTES) {
            output_result.text_line(texts::TYPE_FOCUS_ATTRIBUTE, &[("pendiente", true.into())])?;
            return Ok(());
        }
        for (keycode, input_value) in mirror.attributes(view.id).into_iter().flatten() {
            output_result.text_line(
                texts::TYPE_FOCUS_ATTRIBUTE,
                &[("clave", keycode.into()), ("valor", input_value.into())],
            )?;
        }
        Ok(())
    }

    /// from the parent upward, up to the application root.
    fn dump_ancestors(
        output_result: &mut Output<'_>,
        mirror: &Mirror,
        navigation_target: ObjectFocused,
    ) -> Outcome {
        for (item_position, id) in ancestor_nodes(mirror, navigation_target.id)
            .into_iter()
            .enumerate()
        {
            let Some(view) = mirror.accessible_object(id) else {
                continue;
            };
            let (bus, file_path) = mirror.reference(id).unwrap_or(("", ""));
            // a name that changed and was not asked again is not the one of now
            let is_old = view.obsolete(option_flags::OBSOLETE_NAME);
            let name = view.object_name.filter(|_| !is_old).unwrap_or("");
            let mut fields = vec![
                ("nivel", number(item_position + 1)),
                ("rol", text_role(view.role).into()),
                ("nombre", name.into()),
                ("activo", view.states.includes(State::ActiveState).into()),
                ("objeto", format!("{bus}{file_path}").into()),
            ];
            if is_old {
                fields.push(("pendiente", true.into()));
            }
            output_result.text_line(texts::TYPE_FOCUS_ANCESTOR, &fields)?;
        }
        Ok(())
    }
}
