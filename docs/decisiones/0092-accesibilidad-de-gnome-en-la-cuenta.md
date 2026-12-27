# 0092: mantener activo el lector de pantalla de GNOME

GNOME Shell necesita `screen-reader-enabled` para publicar todos los
eventos de accesibilidad que usa el lector. El mismo valor activa la entrada
de Orca en el gestor de sesión de Debian 13. El instalador deja ambas claves
de accesibilidad en verdadero y crea una entrada personal
`orca-autostart.desktop` con `Hidden=true`. La entrada del sistema sigue
disponible para la cuenta de la pantalla de ingreso.
[XDG Autostart](https://specifications.freedesktop.org/autostart-spec/latest/).

El instalador conserva cualquier entrada personal preexistente y el valor
original de `screen-reader-enabled`. Reinstalar conserva el primer respaldo.
Si falla el arranque, detiene el servicio, restaura la entrada y recupera
Orca. Al desinstalar devuelve el autoarranque y el valor anterior. Si GNOME
ya tenía registrada la entrada de Orca en esa sesión, puede seguir
ejecutándola. El usuario conserva voz y BlindText toma el teclado al volver
a ingresar. Alt+F2 y `orca --replace` permiten iniciar Orca en el escritorio.

Las pruebas en Debian usaron GSettings y un bus aislado, con un doble de
`systemctl`. Comprobaron instalación nueva, migración desde la clave en falso,
reinstalación, restauración de una entrada personal y recuperación ante un
fallo del arranque. El archivo de Orca del sistema conservó su huella.
El generador real de autoarranque de systemd produjo la unidad de Orca
para un perfil independiente y la omitió para el perfil con BlindText.
Queda la comprobación con un ingreso completo en GDM.

[Guía de instalación](../entorno/instalar-en-debian.md).
