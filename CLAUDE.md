# Instrucciones para Claude en BlindText

Lector de pantalla para Linux, en Rust. Lo primero es que nunca se quede callado, y después que responda
rápido. Se usa a diario sin ver la pantalla, así que todo cambio se prueba escuchando lo que dice.

## Reglas

- Código, comentarios, nombres y documentos nuevos en inglés. Commits en español. Los textos para el usuario
  van en el crate `messages`, en español y en inglés.
- Un comentario de una línea corta por función o bloque. Documentos con listas, sin tablas.
- Capas según [arquitectura](docs/arquitectura.md); la prueba de arquitectura manda. Skills `estandar-clean` y
  `rust-clean`, con las excepciones de [decisiones](docs/decisiones.md).
- `unsafe` solo en `concurrency` y en los crates `ffi_*`. Sin runtime asíncrono. Solo 64 bits.
- En el camino rápido no se reserva memoria, no se bloquea y no se escriben registros.
- No hay deuda congelada: `docs/estandar/congelado.json` y `docs/estandar/frozen-scripts.txt` están vacíos y así quedan.
- Los scripts pasan `python3 -B scripts/check-scripts.py`. Un script viejo no se reformatea sin ver quién lo lee
  como texto ([0134](docs/decisiones/0134-shell-and-python-have-a-gate.md)).
- Ninguna cifra de rendimiento sin su medición en [docs/mediciones](docs/mediciones/README.md).
- El código de Orca se lee y no se copia.
- El repositorio es para publicar: sin direcciones, usuarios, nombres de equipos ni notas de trabajo. Lo
  interno va fuera del árbol, en `~/Documents/documentacion/blindtext-interno/`.

## Cómo se trabaja

- Se trabaja en la rama `claude`, en su propio árbol. `main` no se edita a mano.
- Se verifica con `python3 -B scripts/estandar_global/verificar.py --modo topes`, clippy, las pruebas en Linux y
  las [pruebas con programas reales](scripts/acceptance/README.md).
- La compuerta corre en Linux sobre un árbol limpio: `BLINDTEXT_VM=usuario@equipo bash scripts/vm/vm.sh gate
  /tmp/NOMBRE.json`.
- Se integra con `BLINDTEXT_EVIDENCIA_LINUX=/tmp/NOMBRE.json scripts/integrate.sh "DESCRIPCIÓN" punto`. Al
  repositorio público cada versión sale como un solo commit, con el guion interno de publicación: nunca con
  `git push`, que llevaría el historial.
- Entre la compuerta y la integración solo pueden cambiar `docs/mediciones` y `docs/plan`.
- Al terminar, `cargo clean` en las dos máquinas.

## Dónde está cada cosa

- [Estado](docs/plan/estado.md): actualizarlo en cada integración, con el recuento de la
  [publicación mínima](docs/plan/publicacion-minima.md).
- [Decisiones](docs/decisiones.md) y [una por archivo](docs/decisiones/).
- [Riesgos](docs/riesgos.md) y [modelo de amenazas](docs/threat-model.md).
- [Rarezas de Firefox, Chromium, GTK y GNOME](docs/contributing/provider-quirks.md).
