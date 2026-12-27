# Centro del foco cubierto por un objeto opaco

El diagnóstico consultó la caja del foco y el componente que el
contenedor encontró en su centro. Informó cobertura cuando ese
componente era un hermano opaco y visible de capa superior. Omitió
el aviso ante transparencia, capa igual, centro libre, referencia
ajena o una caja sin superficie válida.

Las seis variantes pasaron en Debian por un bus AT-SPI privado.
La transparencia se descartó con los datos del espejo, sin viajes
D-Bus para buscar geometría. La cobertura se limita al centro del
control dentro de su ventana y la decisión vive en el diagnóstico.

[Banco](banco.py).
Traza de Debian.
Evidencia Linux.
