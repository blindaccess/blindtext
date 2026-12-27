# contador y tiempos del arnés de doble toque

- sonda monitor_dobletoque en vm201/linuxx86_64/rust1.99.1. contador por hilo y control positivo, getter y procesar virtuales medidos separadamente. Escape, Caps press/release y letras con wrapper original intacto;0reservas en recorridos contados, no apertura/cierre ni hilos de bus/c/gtk.
- retardo500ms del perfil privado es dato de configuración para una prueba funcional, no medición de rendimiento. el controlador comprueba separación rápida bajo umbral con margen y lenta superior al umbral. la salida GTK A/a prueba el resultado; no reportar esos intervalos como latencia del lector o garantía bajo carga.
- evidencia en revisiones/2026-11-03-dobletoque;962 pruebas sin fallos/omisiones, seis escenarios y290 fuentes iguales.
