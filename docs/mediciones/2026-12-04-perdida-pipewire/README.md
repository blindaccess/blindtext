# Recuperación del lector después de perder PipeWire

Prueba en Debian 13, con PipeWire 1.6.11 y dos servidores privados
con sumidero nulo. La unidad temporal reprodujo `Restart=always`,
`RestartSec=100ms` y `RestartPreventExitStatus=0`.

- El lector de control seguía vivo 3.014 ms después de cerrar el servidor,
  después de que el grabador había recibido voz.
- Con la comprobación del flujo, el primer sondeo que encontró al
  lector cerrado llegó 101 ms después de enviar SIGTERM al servidor.
  El proceso guardó la bitácora y terminó con código 1.
- En una prueba separada con systemd, el PID inicial fue 278767 y el
  recuperado fue 278807. La unidad registró un reinicio y volvió a
  estado activo.

Systemd registró la salida anterior en 118628,796766 segundos del reloj
monotónico. El primer tramo con señal del sumidero nuevo empezó en
118629,025351991 segundos del mismo reloj. La diferencia fue 228,6 ms.
La cifra corresponde a una observación en la VM.

El banco de Debian quedó en `blindtext-codex-1204.xJulSrX0`.
El registro de systemd está en `reinicio-servicio/servicio.log`, los
tramos están en `reinicio-servicio/recuperado.tramos` y la comparación
de procesos está en `perdida-audio/`.
