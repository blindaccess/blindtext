# 0030: alternativas InputCapture y libei

Fecha: 2026-11-13. Alcance: evaluación de f08.042 y f08.043; no implementación ni aceptación funcional de portales.

## InputCapture

La especificación vigente describe versión 2: CreateSession2, Start, ConnectToEIS y configuración de zonas/barreras antes de Enable. Start solicita consentimiento; capacidades concedidas pueden ser menores que las pedidas. KEYBOARD=1 permite solicitar solo teclado. Enable arma la sesión; el compositor decide cuándo activarla y puede suspenderla o filtrar eventos. El único disparador definido actualmente es cruzar una barrera de puntero; la aplicación no puede exigir activación inmediata.

Decisión para Blindtext: conservarlo como alternativa evaluada, sin elegirlo como monitor global. Inferencia de producto: esas condiciones no garantizan acceso al teclado desde el arranque para un lector manejado sin ratón. No sustituye KeyboardMonitor ni cierra el traspaso evdev. Si se implementa, requerirá un recorrido explícito de consentimiento, estados Activated/Deactivated y receptor EIS; no basta con que el portal esté instalado.

Fuente primaria consultada: [InputCapture, versión 2](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.InputCapture.html).

## libei como salida

libei distingue cliente EI y servidor EIS; libeis implementa el segundo. Su modo sender emite, mientras receiver recibe. La vía mediada para inyección es RemoteDesktop: CreateSession, SelectDevices, Start y ConnectToEIS. Start concede dispositivos mediante diálogo. El FD EIS alimenta el sender; después no se mezclan métodos Notify del portal con ese transporte. liboeffis facilita RemoteDesktop, no equivale al portal InputCapture.

Decisión: libei es candidato a una segunda salida de reinyección condicionada al compositor y al permiso del usuario. No concede acceso al dispositivo físico ni implementa captura exclusiva: cambiar uinput por EIS no resuelve qué eventos anteriores vio el compositor. Se mantiene el motor uinput probado; no se agrega una dependencia ni un cambio automático de vía en esta evaluación.

El protocolo usa códigos evdev, no texto ni keysyms. El keymap es opcional y constante durante la vida del dispositivo; el emisor debe traducir contra ese mapa y atender grupo/modificadores actualizados. No resuelve f08.035/.036. Se deben liberar teclas antes de stop_emulating, mantener estado explícito y tratar pausas/revocación como transiciones. Una prueba con servidor libeis propio solo demostraría ese protocolo, no autorización ni funcionamiento en una aplicación del compositor real.

Fuentes primarias consultadas: [arquitectura EI/EIS](https://libinput.pages.freedesktop.org/libei/), [RemoteDesktop, versión 2](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.RemoteDesktop.html), [protocolo de teclado](https://libinput.pages.freedesktop.org/libei/interfaces/ei_keyboard/index.html), [API sender](https://libinput.pages.freedesktop.org/libei/api/group__libei-sender.html).

## Evidencia local y pruebas futuras

Consulta de paquetes en VM201: frontend xdg-desktop-portal 1.20.3+ds-1, sin paquete backend KDE ni libei1; no había bus de usuario en /run/user/1000/bus. No se creó una sesión ni se mostró consentimiento. Esto describe el entorno consultado, no incompatibilidad de GNOME/KWin ni capacidad efectiva del frontend.

Para reconsiderar la decisión: consultar interfaz/version/capacidades en sesión gráfica real; probar consentimiento concedido, denegado y revocado; recepción/captura solo tras Activated; inyección con testigo GTK y layouts explícitos; pausa, retirada y cierre con teclas retenidas. Instalar paquetes o completar esos ensayos queda fuera de esta evaluación.
