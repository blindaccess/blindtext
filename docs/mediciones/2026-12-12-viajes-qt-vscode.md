# Viajes por foco en Qt y VS Code (f06.030)

Debian 13, VM 201 de Proxmox, 4 núcleos, límite de 2 CPU y afinidad
0–7. Se usó BlindText `2767a775`, GNOME Wayland y los binarios de
Debian para Qt 6.8.2 y VS Code 1.150.0. El diagnóstico hizo
doce pulsaciones por recorrido, separadas por 5 s. Los focos y viajes
totales incluyen el arranque del lector y el compositor cuando
aparece un foco de escritorio.

- Qt con Tab. Doce botones anunciados y el regreso al primero, con
  14 viajes en 13 focos (1,08). Uno de los focos de Qt se resolvió
  sin viaje. Diagnóstico.
- Qt con flecha abajo. Se anunciaron las filas 2 a 13, con
  17 viajes en 14 focos (1,21). Trece focos fueron de Qt y ninguno
  de ellos se resolvió sin viaje. Diagnóstico.
- VS Code con Tab. El perfil limpio llevó el foco al panel de chat
  y a los controles de ingreso y enlaces de la interfaz. Fueron
  48 viajes en 20 focos (2,40). Electron se identificó como Chromium
  y resolvió tres de sus 19 focos sin viaje.
  Diagnóstico.

La aplicación Qt permaneció viva hasta el plazo en ambos recorridos.
VS Code se midió como aplicación independiente. La navegación del
texto de un editor pertenece a f24. Los datos completan la
[matriz anterior](2026-11-20-viajes-por-toolkit.md), que ya cubría
GTK3, GTK4, Firefox y Chromium. Se comparan conteos de viajes.

El guion de ensayo
recibe la raíz del árbol, la carpeta de salida y opcionalmente el
binario. Ejecutarlo en la VM bajo el cerrojo. Pasó la
compuerta de Debian del árbol usado
y `cargo clean` retiró target.
