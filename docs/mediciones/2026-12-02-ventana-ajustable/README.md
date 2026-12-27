# Tamaño de la ventana en el diagnóstico de foco

El proveedor aislado publicó cuatro escenarios por D-Bus en Debian.
El diagnóstico consultó el tamaño de la ventana ajustable y obtuvo
1280 por 720 píxeles. Omitió la consulta para una ventana fija y cuando
el estado redimensionable pertenecía a un control. Informó el tamaño
como no disponible cuando el proveedor devolvió una dimensión negativa.

[Banco](banco.py).
Traza.
Evidencia Linux.
