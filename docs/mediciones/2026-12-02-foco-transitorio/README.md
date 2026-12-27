# Vigencia de un foco transitorio

Un objeto con estado `TRANSIENT` puede conservar datos en caché aunque
la aplicación haya cambiado. Al enfocarlo se vuelve a consultar nombre,
descripción, padre, rol y estados en el lote de foco. La frase sale con
la respuesta vigente. El foco estable conserva su primer anuncio desde
el espejo.

El proveedor AT-SPI cambió el nombre transitorio después de entregar
el caché inicial. En Debian, el lector dijo el nombre actualizado y
nunca el anterior. Con el objeto destruido o sin respuesta de estados,
dijo únicamente el botón estable. En los tres casos la consulta
`GetState` correspondió al transitorio.

- [Banco](proveedor.py)
- Traza de Debian
- Evidencia Linux
