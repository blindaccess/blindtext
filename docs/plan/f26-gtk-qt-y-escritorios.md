# f26: gtk, qt y escritorios

objetivo: cubrir el escritorio completo en gnome y kde, y comprobar el resto.

crates: `aplicacion`.

depende de: f20.

terminado cuando: las aplicaciones estándar de gnome y kde se usan sin problemas, y hay lista de fallas por toolkit.

cantidad de puntos: 27.

## puntos

- f26.001: crear el adaptador por toolkit con reglas propias, elegido por `ToolkitName`.
- f26.002: portar `scripts/toolkits/gtk`.
- f26.003: portar `scripts/toolkits/Qt`.
- f26.004: portar `scripts/toolkits/WebKitGTK`.
- f26.005: portar `scripts/toolkits/Servo`.
- f26.006: portar `scripts/apps/gnome-shell`.
- f26.007: portar `scripts/apps/kwin`.
- f26.008: portar `scripts/apps/xfwm4`.
- f26.009: portar `scripts/apps/notification-daemon`.
- f26.010: portar `scripts/switcher`.
- f26.011: probar panel y vista general de gnome shell.
- f26.012: probar configuración de gnome.
- f26.013: probar nautilus y dolphin.
- f26.014: probar gnome text editor y kate.
- f26.015: probar diálogos de archivo del portal.
- f26.016: probar pantalla de bloqueo.
- f26.017: probar niri con su interfaz por accesskit.
- f26.018: probar cosmic.
- f26.019: probar xfce y mate.
- f26.020: probar aplicaciones flatpak.
- f26.021: probar aplicaciones snap.
- f26.022: probar aplicaciones java con `java-atk-wrapper`.
- f26.023: probar `GTK_A11Y=accesskit`.
- f26.024: documentar en una tabla de particularidades todo lo que difiere.
- f26.025: implementar el respaldo x11 con `DeviceEventController` solo si hace falta para algún usuario.
- f26.026: probar el respaldo x11 en xfce.
- f26.027: cerrar la fase: correr `scripts/verificar.sh`, autorrevisar con `engineering-principles.md`, correr `scripts/limpiar.sh`, y actualizar `CLAUDE.md` y `docs/plan/estado.md`.
