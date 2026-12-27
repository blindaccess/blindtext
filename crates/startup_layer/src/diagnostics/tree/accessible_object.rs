use infrastructure_atspi::mirror::{ViewObject, table::option_flags};

use crate::diagnostics::text_line::Data;

pub(super) fn fields_object<'a>(
    view: &'a ViewObject<'_>,
    bus: &'a str,
    file_path: &'a str,
) -> Vec<(&'a str, Data)> {
    vec![
        ("id", i64::from(view.id.input_value()).into()),
        ("bus", bus.into()),
        ("ruta", file_path.into()),
        ("rol", i64::from(view.role.input_value()).into()),
        ("nombre", view.object_name.unwrap_or("").into()),
        ("estados", format!("{:#x}", view.states.bits()).into()),
        (
            "padre",
            view.parent_node
                .map_or(0, |p| i64::from(p.input_value()))
                .into(),
        ),
        ("hijos", view.amount_children.map_or(-1, i64::from).into()),
        ("indice", view.index_in_parent.map_or(-1, i64::from).into()),
        (
            "interfaces",
            format!("{:#x}", view.interfaces.bits()).into(),
        ),
        ("obsoleto", view.with_data_obsolete().into()),
        ("defunct", view.defunct().into()),
        (
            "geometria_pendiente",
            view.obsolete(option_flags::OBSOLETE_GEOMETRY).into(),
        ),
        (
            "atributos_pendientes",
            view.obsolete(option_flags::OBSOLETE_ATTRIBUTES).into(),
        ),
    ]
}
