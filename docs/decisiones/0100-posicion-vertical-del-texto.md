# 0100. Posición vertical del texto

Fecha: 2026-12-06. Estado: vigente.

`rise` y `text-position` se guardan por separado. El lector anuncia
el desplazamiento en píxeles y, cuando la aplicación lo informa,
la posición de subíndice, superíndice o línea base. Un atributo
ausente se distingue de un desplazamiento de cero.

ATK define `rise` en píxeles. GTK entrega el valor de su etiqueta
en unidades Pango. El adaptador convierte esas unidades solo
cuando la aplicación está identificada como GTK.
[Atributos de ATK](https://gnome.pages.gitlab.gnome.org/at-spi2-core/atk/enum.TextAttribute.html) ·
[Propiedad de GTK](https://docs.gtk.org/gtk4/property.TextTag.rise.html) ·
[Adaptador Aura Linux de Chromium](https://chromium.googlesource.com/chromium/src/+/refs/heads/main/ui/accessibility/platform/ax_platform_node_auralinux.cc).

La prohibición del usuario de escribir comentarios en el código
se aplica también a esta tanda. Se registran excepciones de
`guia_cierre` para los símbolos que el detector identifica en
los cambios de `f19.044` y `f19.051`.
