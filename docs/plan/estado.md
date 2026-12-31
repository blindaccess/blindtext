# Estado

**1049 de 1068 puntos hechos, 19 pendientes** de la [publicación mínima](publicacion-minima.md), la lista propia
de lo que hace falta para el uso diario. No dice que no haya errores.

## Qué anda

- Foco, escritura, listas, tablas, terminales, avisos, notificaciones y lectura de corrido.
- Firefox, Chromium, Thunderbird, LibreOffice Writer y VS Code, en los casos de
  [las pruebas con programas reales](../../scripts/acceptance/README.md).
- GNOME, Plasma, Cinnamon y Xfce con instalador. Sway y Hyprland, solo el lector.
- eSpeak NG, la voz neuronal Daniela, que puede usar una placa Intel, y cualquier voz de RHVoice o de Piper que se
  deje en una carpeta. Insert+0 pasa de una a otra.
- La pantalla de ingreso de GDM, SDDM, greetd y Linux Mint.

## Qué falta

- Los 19 puntos pendientes esperan otros equipos, sobre todo placas de NVIDIA y AMD, o el uso real.
- Más horas con personas y computadoras distintas. Las que se usaron de verdad son dos notebooks viejas.
- Braille, matemática, más idiomas y el resto de la ofimática, que no están en la lista mínima.
- Paquetes para descargar de Fedora y Arch Linux. El de Debian, Ubuntu y Linux Mint ya está publicado.

## Lo próximo

- Elegir también las voces y variantes de eSpeak NG, que son muchas.

## Cómo se revisó

El código entero pasó por varias lecturas estrictas en diciembre de 2026, con más de mil hallazgos. Lo grave de todas
está corregido, y también lo medio del programa y de los instaladores. Quedan unos doscientos hallazgos medios y bajos,
casi todos de pruebas y mediciones que podían aprobar sin haber comprobado algo. La lectura de la 1.08.23 no terminó.
Las reglas que dejaron están en la [decisión 0133](../decisiones/0133-what-the-strict-audit-changed.md).

Ya no hay deuda congelada: ninguna función pasa los topes y ningún guion tiene avisos, según la
[decisión 0141](../decisiones/0141-no-frozen-debt.md).
