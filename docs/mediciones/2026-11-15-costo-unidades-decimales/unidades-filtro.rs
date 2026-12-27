//! Quantities with explicit unit symbols, joined or spaced.

use std::fmt::{self, Write};

use crate::numeros::{escribir_cantidad_masculina, escribir_cardinal};

#[derive(Clone, Copy)]
enum Signo {
    Ausente,
    Positivo,
    Negativo,
}

struct Unidad {
    singular: &'static str,
    plural: &'static str,
}

struct Cantidad<'a> {
    signo: Signo,
    magnitud: u64,
    unidad: Unidad,
    fraccion: Option<&'a str>,
}

/// Recognizes the complete core before writing; does not reserve memory.
pub(crate) fn escribir_unidad(token: &str, destino: &mut impl Write) -> Option<fmt::Result> {
    let cantidad = analizar(token)?;
    Some(escribir_cantidad(&cantidad, " ", destino))
}

/// Pair validated before writing its external signs or its result.
pub(crate) struct UnidadEspaciada<'a> {
    cantidad: Cantidad<'a>,
    separador: &'a str,
}

impl UnidadEspaciada<'_> {
    pub(crate) fn escribir(&self, destino: &mut impl Write) -> fmt::Result {
        escribir_cantidad(&self.cantidad, self.separador, destino)
    }
}

pub(crate) fn unidad_espaciada<'a>(
    cantidad: &'a str,
    separador: &'a str,
    simbolo: &str,
) -> Option<UnidadEspaciada<'a>> {
    if separador.is_empty() || !separador.chars().all(es_espacio_de_unidad) {
        return None;
    }
    Some(UnidadEspaciada {
        cantidad: analizar_partes(cantidad, simbolo)?,
        separador,
    })
}

fn es_espacio_de_unidad(caracter: char) -> bool {
    matches!(caracter, ' ' | '\u{a0}' | '\u{202f}')
}

fn analizar(token: &str) -> Option<Cantidad<'_>> {
    let sin_signo = token.strip_prefix(['+', '-']).unwrap_or(token);
    let longitud = sin_signo
        .bytes()
        .take_while(|byte| byte.is_ascii_digit() || *byte == b',')
        .count();
    let indice = token.len() - sin_signo.len() + longitud;
    if longitud == 0 || indice == token.len() {
        return None;
    }
    analizar_partes(&token[..indice], &token[indice..])
}

fn analizar_partes<'a>(cantidad: &'a str, simbolo: &str) -> Option<Cantidad<'a>> {
    let unidad = nombre_unidad(simbolo)?;
    let (signo, digitos) = if let Some(resto) = cantidad.strip_prefix('+') {
        (Signo::Positivo, resto)
    } else if let Some(resto) = cantidad.strip_prefix('-') {
        (Signo::Negativo, resto)
    } else {
        (Signo::Ausente, cantidad)
    };
    let (digitos, fraccion) = separar_fraccion(digitos)?;
    let magnitud = analizar_magnitud(digitos)?;
    Some(Cantidad {
        signo,
        magnitud,
        unidad,
        fraccion,
    })
}

fn analizar_magnitud(digitos: &str) -> Option<u64> {
    if digitos.is_empty()
        || (digitos.len() > 1 && digitos.starts_with('0'))
        || !digitos.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let magnitud = digitos.parse::<u64>().ok()?;
    i64::try_from(magnitud).is_ok().then_some(magnitud)
}

fn separar_fraccion(digitos: &str) -> Option<(&str, Option<&str>)> {
    match digitos.split_once(',') {
        Some((entero, fraccion))
            if !fraccion.is_empty() && fraccion.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            Some((entero, Some(fraccion)))
        }
        Some(_) => None,
        None => Some((digitos, None)),
    }
}

fn nombre_unidad(simbolo: &str) -> Option<Unidad> {
    let (singular, plural) = match simbolo {
        "kg" => ("kilogramo", "kilogramos"),
        "g" => ("gramo", "gramos"),
        "km" => ("kilómetro", "kilómetros"),
        "m" => ("metro", "metros"),
        "cm" => ("centímetro", "centímetros"),
        "mm" => ("milímetro", "milímetros"),
        _ => return None,
    };
    Some(Unidad { singular, plural })
}

fn escribir_cantidad(
    cantidad: &Cantidad<'_>,
    separador: &str,
    destino: &mut impl Write,
) -> fmt::Result {
    escribir_signo(cantidad.signo, destino)?;
    escribir_magnitud(cantidad, destino)?;
    destino.write_str(separador)?;
    destino.write_str(if es_singular(cantidad) {
        cantidad.unidad.singular
    } else {
        cantidad.unidad.plural
    })
}

fn escribir_magnitud(cantidad: &Cantidad<'_>, destino: &mut impl Write) -> fmt::Result {
    if let Some(fraccion) = cantidad.fraccion {
        let entero = i64::try_from(cantidad.magnitud).map_err(|_| fmt::Error)?;
        escribir_cardinal(entero, destino)?;
        return escribir_fraccion(fraccion, destino);
    }
    escribir_cantidad_masculina(cantidad.magnitud, destino)?;
    if cantidad.magnitud != 0 && cantidad.magnitud.is_multiple_of(1_000_000) {
        destino.write_str(" de")?;
    }
    Ok(())
}

fn es_singular(cantidad: &Cantidad<'_>) -> bool {
    cantidad.magnitud == 1
        && cantidad
            .fraccion
            .is_none_or(|fraccion| fraccion.bytes().all(|digito| digito == b'0'))
}

fn escribir_fraccion(fraccion: &str, destino: &mut impl Write) -> fmt::Result {
    destino.write_str(" coma")?;
    for digito in fraccion.bytes() {
        destino.write_char(' ')?;
        escribir_cardinal(i64::from(digito - b'0'), destino)?;
    }
    Ok(())
}

fn escribir_signo(signo: Signo, destino: &mut impl Write) -> fmt::Result {
    match signo {
        Signo::Ausente => Ok(()),
        Signo::Positivo => destino.write_str("más "),
        Signo::Negativo => destino.write_str("menos "),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod pruebas {
    use super::escribir_unidad;
    use std::fmt::{self, Write};

    fn texto(token: &str) -> Option<String> {
        let mut salida = String::new();
        escribir_unidad(token, &mut salida)?.ok()?;
        Some(salida)
    }

    #[test]
    fn unidades_y_cantidades_concuerdan() {
        for (token, esperado) in [
            ("1kg", "un kilogramo"),
            ("2kg", "dos kilogramos"),
            ("1g", "un gramo"),
            ("2g", "dos gramos"),
            ("1km", "un kilómetro"),
            ("2km", "dos kilómetros"),
            ("1m", "un metro"),
            ("2m", "dos metros"),
            ("1cm", "un centímetro"),
            ("2cm", "dos centímetros"),
            ("1mm", "un milímetro"),
            ("2mm", "dos milímetros"),
            ("0m", "cero metros"),
            ("+0m", "más cero metros"),
            ("-0m", "menos cero metros"),
            ("-1m", "menos un metro"),
            ("21km", "veintiún kilómetros"),
            ("101g", "ciento un gramos"),
            ("1000000m", "un millón de metros"),
            ("-2000000kg", "menos dos millones de kilogramos"),
            ("1000001m", "un millón un metros"),
        ] {
            assert_eq!(texto(token).as_deref(), Some(esperado), "{token}");
        }
    }

    #[test]
    fn limites_y_formas_no_admitidas_no_escriben() {
        assert!(texto("9223372036854775807m").is_some());
        assert!(texto("-9223372036854775807m").is_some());
        for token in [
            "",
            "+",
            "m",
            "00kg",
            "+01m",
            "-01m",
            "9223372036854775808m",
            "-9223372036854775808m",
            "1.5m",
            "1 000m",
            "1e3m",
            "1 m",
            "1m/s",
            "1mg",
            "1KM",
            "1Kg",
            "x1m",
            "1mmx",
            "١m",
            "1ｍ",
        ] {
            let mut salida = String::from("antes");
            assert!(escribir_unidad(token, &mut salida).is_none(), "{token}");
            assert_eq!(salida, "antes", "{token}");
        }
    }

    #[test]
    fn propaga_primer_error_sin_reintentar_con_prefijo_parcial() {
        struct Destino {
            llamadas: usize,
            falla: usize,
            texto: String,
        }
        impl Write for Destino {
            fn write_str(&mut self, texto: &str) -> fmt::Result {
                self.llamadas += 1;
                if self.llamadas == self.falla {
                    return Err(fmt::Error);
                }
                self.texto.push_str(texto);
                Ok(())
            }
        }
        let mut cuenta = Destino {
            llamadas: 0,
            falla: usize::MAX,
            texto: String::new(),
        };
        assert_eq!(escribir_unidad("-1000001kg", &mut cuenta), Some(Ok(())));
        for falla in 1..=cuenta.llamadas {
            let mut destino = Destino {
                llamadas: 0,
                falla,
                texto: String::new(),
            };
            assert_eq!(
                escribir_unidad("-1000001kg", &mut destino),
                Some(Err(fmt::Error))
            );
            assert_eq!(destino.llamadas, falla);
            assert!(cuenta.texto.starts_with(&destino.texto));
            if falla > 1 {
                assert_ne!(destino.texto, "");
            }
        }
    }
}
