//! failures that the architecture test may find, with their text for whoever reads them.

use std::fmt;

use crate::layers::Layer;
use crate::model::TypeDependency;

/// where the superfluous arrow came from.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Provenance {
    /// declared in the `Cargo.toml`.
    Manifest(TypeDependency),
    /// named in the source code, in `file_path` and `text_line`.
    TextContent { file_path: String, text_line: usize },
}

/// why a dependency from the forbidden list is superfluous.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ReasonProhibition {
    /// the inner layer cannot pull in that technology.
    LayerInternal(Layer),
    /// decision d02: no async runtime in production.
    RuntimeAsynchronous,
}

/// crate attribute that the `unsafe` policy requires in the roots.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum AttributeRequired {
    /// `#![forbid(unsafe_code)]`, in the safe crates.
    ForbidUnsafeCode,
    /// `#![allow(unsafe_code)]`, in `concurrency` and the `ffi_*` crates.
    AllowUnsafeCode,
    /// `#![deny(unsafe_op_in_unsafe_fn)]`, in `concurrency` and the `ffi_*` crates.
    DenyUnsafeOpEnUnsafeFn,
}

impl AttributeRequired {
    /// the attribute as it is written in the code.
    #[must_use]
    pub fn spoken_text(self) -> &'static str {
        match self {
            Self::ForbidUnsafeCode => "#![forbid(unsafe_code)]",
            Self::AllowUnsafeCode => "#![allow(unsafe_code)]",
            Self::DenyUnsafeOpEnUnsafeFn => "#![deny(unsafe_op_in_unsafe_fn)]",
        }
    }

    fn reason_code(self, object_name: &str) -> String {
        match self {
            Self::ForbidUnsafeCode => {
                format!("el crate {object_name} no puede tener código unsafe")
            }
            Self::AllowUnsafeCode => {
                format!(
                    "el crate {object_name} es de los que pueden tener unsafe y debe declararlo"
                )
            }
            Self::DenyUnsafeOpEnUnsafeFn => format!(
                "en el crate {object_name} cada operación unsafe dentro de una función unsafe \
                 necesita su propio bloque"
            ),
        }
    }
}

/// a failure of the architecture test.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Violation {
    /// the crate is not in the layer table.
    CrateWithoutLayer { object_name: String },
    /// `origin_state` names `destination` and its layer does not allow it.
    LayerNoAllowed {
        origin_state: String,
        destination: String,
        layer_source: Layer,
        layer_destination: Layer,
        provenance: Provenance,
    },
    /// `origin_state` reaches `barred` through normal or build dependencies, direct or transitive.
    DependencyForbidden {
        origin_state: String,
        barred: String,
        /// from the origin to the forbidden one, both included.
        pathway: Vec<String>,
        explanation: ReasonProhibition,
    },
    /// the word `unsafe` appears as code in a crate that may not have it.
    UnsafeInCrateSafe {
        object_name: String,
        file_path: String,
        text_line: usize,
    },
    /// a crate's root lacks an attribute that the `unsafe` policy requires.
    MissingAttribute {
        object_name: String,
        file_path: String,
        attribute_field: AttributeRequired,
    },
}

/// why a layer cannot depend on another.
fn reason_code(layer_source: Layer, layer_destination: Layer) -> String {
    if layer_source != layer_destination {
        return format!("la capa {layer_source} no puede depender de la capa {layer_destination}");
    }
    if layer_source == Layer::Infrastructure {
        return "la capa infraestructura no puede depender de otra infraestructura, salvo \
                infraestructura_atspi e infraestructura_wayland sobre infraestructura_dbus"
            .to_owned();
    }
    format!("la capa {layer_source} no puede depender de otro crate de la capa {layer_source}")
}

/// a dependency that the layer does not allow, and where it was found.
fn write_layer(
    f: &mut fmt::Formatter<'_>,
    [origin_state, destination]: [&str; 2],
    reason_code: &str,
    provenance: &Provenance,
) -> fmt::Result {
    match provenance {
        Provenance::Manifest(TypeDependency::Normal) => {
            write!(
                f,
                "sobra la dependencia {destination} en {origin_state}: {reason_code}"
            )
        }
        Provenance::Manifest(value_type) => write!(
            f,
            "sobra la dependencia {} {destination} en {origin_state}: {reason_code}",
            value_type.explain()
        ),
        Provenance::TextContent {
            file_path,
            text_line,
        } => write!(
            f,
            "sobra la dependencia {destination} en {origin_state}: {reason_code} \
             (nombrado en {file_path}:{text_line})"
        ),
    }
}

/// a dependency of the forbidden list, with the path by which it arrives.
fn write_forbidden(
    f: &mut fmt::Formatter<'_>,
    [origin_state, barred]: [&str; 2],
    pathway: &[String],
    explanation: ReasonProhibition,
) -> fmt::Result {
    write!(f, "sobra la dependencia {barred} en {origin_state}: ")?;
    match explanation {
        ReasonProhibition::LayerInternal(layer) => write!(
            f,
            "la capa {layer} no puede depender de {barred}, que está en la lista prohibida"
        )?,
        ReasonProhibition::RuntimeAsynchronous => write!(
            f,
            "ningún crate de producción puede depender de {barred}, un runtime \
             asíncrono (decisión d02)"
        )?,
    }
    // if it is not direct, shows how it arrives
    if pathway.len() > 2 {
        write!(f, " (camino: {})", pathway.join(" -> "))?;
    }
    Ok(())
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CrateWithoutLayer { object_name } => write!(
                f,
                "el crate {object_name} no tiene capa asignada: agregalo a la tabla de capas de \
                 pruebas_arquitectura y decidí su capa antes de usarlo"
            ),
            Self::LayerNoAllowed {
                origin_state,
                destination,
                layer_source,
                layer_destination,
                provenance,
            } => write_layer(
                f,
                [origin_state, destination],
                &reason_code(*layer_source, *layer_destination),
                provenance,
            ),
            Self::DependencyForbidden {
                origin_state,
                barred,
                pathway,
                explanation,
            } => write_forbidden(f, [origin_state, barred], pathway, *explanation),
            Self::UnsafeInCrateSafe {
                object_name,
                file_path,
                text_line,
            } => write!(
                f,
                "sobra la palabra unsafe en {object_name} ({file_path}:{text_line}): solo concurrencia y los \
                 crates ffi_* pueden contener código unsafe"
            ),
            Self::MissingAttribute {
                object_name,
                file_path,
                attribute_field,
            } => write!(
                f,
                "falta {} en {file_path}: {}",
                attribute_field.spoken_text(),
                attribute_field.reason_code(object_name)
            ),
        }
    }
}

#[cfg(test)]
mod test_suite {
    use super::*;

    fn violation(provenance: Provenance) -> Violation {
        Violation::LayerNoAllowed {
            origin_state: "domain".to_owned(),
            destination: "infrastructure_speech".to_owned(),
            layer_source: Layer::Domain,
            layer_destination: Layer::Infrastructure,
            provenance,
        }
    }

    #[test]
    fn normal_dependency_reports_unused_layer_and_dependency_path() {
        assert_eq!(
            violation(Provenance::Manifest(TypeDependency::Normal)).to_string(),
            "sobra la dependencia infrastructure_speech en domain: la capa dominio no puede \
             depender de la capa infraestructura"
        );
    }

    #[test]
    fn build_dependency_explains_itself() {
        assert_eq!(
            violation(Provenance::Manifest(TypeDependency::Compilation)).to_string(),
            "sobra la dependencia de compilación infrastructure_speech en domain: la capa \
             dominio no puede depender de la capa infraestructura"
        );
    }

    #[test]
    fn code_reports_location_of_named_dependency() {
        let provenance = Provenance::TextContent {
            file_path: "crates/domain/src/lib.rs".to_owned(),
            text_line: 3,
        };
        assert_eq!(
            violation(provenance).to_string(),
            "sobra la dependencia infrastructure_speech en domain: la capa dominio no puede \
             depender de la capa infraestructura (nombrado en crates/domain/src/lib.rs:3)"
        );
    }

    #[test]
    fn same_layer_type_uses_its_own_reason() {
        let ffi = Violation::LayerNoAllowed {
            origin_state: "ffi_alsa".to_owned(),
            destination: "ffi_linux".to_owned(),
            layer_source: Layer::Ffi,
            layer_destination: Layer::Ffi,
            provenance: Provenance::Manifest(TypeDependency::Normal),
        };
        assert_eq!(
            ffi.to_string(),
            "sobra la dependencia ffi_linux en ffi_alsa: la capa ffi no puede depender de otro \
             crate de la capa ffi"
        );
    }

    #[test]
    fn rejects_direct_and_transitive_forbidden_dependencies() {
        let straight = Violation::DependencyForbidden {
            origin_state: "domain".to_owned(),
            barred: "tokio".to_owned(),
            pathway: vec!["domain".to_owned(), "tokio".to_owned()],
            explanation: ReasonProhibition::LayerInternal(Layer::Domain),
        };
        assert_eq!(
            straight.to_string(),
            "sobra la dependencia tokio en domain: la capa dominio no puede depender de tokio, \
             que está en la lista prohibida"
        );
        let transitive = Violation::DependencyForbidden {
            origin_state: "startup_layer".to_owned(),
            barred: "tokio".to_owned(),
            pathway: ["startup_layer", "zbus", "tokio"]
                .map(str::to_owned)
                .to_vec(),
            explanation: ReasonProhibition::RuntimeAsynchronous,
        };
        assert_eq!(
            transitive.to_string(),
            "sobra la dependencia tokio en startup_layer: ningún crate de producción puede depender \
             de tokio, un runtime asíncrono (decisión d02) (camino: startup_layer -> zbus -> tokio)"
        );
    }

    #[test]
    fn unsafe_in_safe_crate_reports_location() {
        let fails = Violation::UnsafeInCrateSafe {
            object_name: "domain".to_owned(),
            file_path: "crates/domain/src/lib.rs".to_owned(),
            text_line: 9,
        };
        assert_eq!(
            fails.to_string(),
            "sobra la palabra unsafe en domain (crates/domain/src/lib.rs:9): solo concurrencia \
             y los crates ffi_* pueden contener código unsafe"
        );
    }

    #[test]
    fn missing_attribute_error_names_which_and_why() {
        let fails = |attribute_field| Violation::MissingAttribute {
            object_name: "ffi_linux".to_owned(),
            file_path: "crates/ffi_linux/src/lib.rs".to_owned(),
            attribute_field,
        };
        assert_eq!(
            fails(AttributeRequired::ForbidUnsafeCode).to_string(),
            "falta #![forbid(unsafe_code)] en crates/ffi_linux/src/lib.rs: el crate ffi_linux no \
             puede tener código unsafe"
        );
        assert_eq!(
            fails(AttributeRequired::AllowUnsafeCode).to_string(),
            "falta #![allow(unsafe_code)] en crates/ffi_linux/src/lib.rs: el crate ffi_linux es \
             de los que pueden tener unsafe y debe declararlo"
        );
        assert_eq!(
            fails(AttributeRequired::DenyUnsafeOpEnUnsafeFn).to_string(),
            "falta #![deny(unsafe_op_in_unsafe_fn)] en crates/ffi_linux/src/lib.rs: en el crate \
             ffi_linux cada operación unsafe dentro de una función unsafe necesita su propio bloque"
        );
    }

    #[test]
    fn crate_without_layer_requires_explicit_choice() {
        let fails = Violation::CrateWithoutLayer {
            object_name: "sin_capa".to_owned(),
        };
        assert_eq!(
            fails.to_string(),
            "el crate sin_capa no tiene capa asignada: agregalo a la tabla de capas de \
             pruebas_arquitectura y decidí su capa antes de usarlo"
        );
    }
}
