//! expected inputs and outputs to measure the normalizer.

use domain::{NumberStyle, PunctuationLevel};
use messages::NormalizationOptions;

#[derive(Clone, Copy)]
enum Format {
    Defaulted,
    Identifiers,
}

pub(super) struct Case {
    pub object_name: &'static str,
    pub input_entry: &'static str,
    pub output_result: &'static str,
    value_format: Format,
}

impl Case {
    pub fn options(&self) -> NormalizationOptions<'static> {
        match self.value_format {
            Format::Defaulted => NormalizationOptions::default(),
            Format::Identifiers => NormalizationOptions {
                numbers: NumberStyle::Words,
                score: PunctuationLevel::TheMajority,
                separate_identifiers: true,
                ..NormalizationOptions::default()
            },
        }
    }

    pub fn describe_options(&self) -> &'static str {
        match self.value_format {
            Format::Defaulted => {
                "palabras; puntuacion=ninguna; separar=false; umbral=0; texto; diccionarios vacios"
            }
            Format::Identifiers => {
                "palabras; puntuacion=la_mayoria; separar=true; umbral=0; texto; diccionarios vacios"
            }
        }
    }
}

pub(super) const CASES: [Case; 5] = [
    Case {
        object_name: "simple",
        input_entry: "esta es una oración breve para el lector.",
        output_result: "esta es una oración breve para el lector.",
        value_format: Format::Defaulted,
    },
    Case {
        object_name: "formatos",
        input_entry: "el dr. recibió 21 informes el 02/11/2026 a las 09:07 y USD21,50.",
        output_result: concat!(
            "el doctor recibió veintiún informes el dos de noviembre de dos mil veintiséis ",
            "a las nueve horas, siete minutos y veintiún dólares estadounidenses con cincuenta centavos."
        ),
        value_format: Format::Defaulted,
    },
    Case {
        object_name: "identificadores",
        input_entry: "la función obtenerNombre_usuario2 llama a HTTPServer_id42.",
        output_result: "la función obtener Nombre _ usuario 2 llama a HTTP Server _ id 42 punto",
        value_format: Format::Identifiers,
    },
    Case {
        object_name: "unidades",
        input_entry: "1m² 21 m³ 1,00 km/h",
        output_result: "un metro cuadrado veintiún metros cúbicos uno coma cero cero kilómetro por hora",
        value_format: Format::Defaulted,
    },
    Case {
        object_name: "importes",
        input_entry: "USD 21 EUR 1,50",
        output_result: "veintiún dólares estadounidenses un euro con cincuenta céntimos",
        value_format: Format::Defaulted,
    },
];
