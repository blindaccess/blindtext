# soporte de pruebas kwin

- inject-kwin.c es cliente propio de prueba, limitado al socket descartable del wrapper. no se instala con el lector. requiere libwayland-client, compilador c y wayland-scanner.
- fake-input.xml se conserva sin modificar del [protocolo oficial kde](https://raw.githubusercontent.com/KDE/plasma-wayland-protocols/master/src/protocols/fake-input.xml), descargado2026-11-03; sha25689f4ada4a1f09168a4528f47c0495e3f89dc2a25e8b23f4539ed3f5110eff708. licencia original LGPL-2.1-or-later y copyright de Martin Gräßlin conservados en xml.
- wrapper genera bindings y ejecutable en runtime privado, borrados al terminar sesión. no son fuentes rust productivas ni interfaz d-bus del generador. no copiar implementación del servidor kwin.
