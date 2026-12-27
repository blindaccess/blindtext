# Velocidad del modelo y duración del PCM de Daniela

El lector y `diagnostico hablar-foco` exponen dos ajustes
optativos. `--velocidad-daniela` selecciona de 50 a 300
por ciento de velocidad nominal del codificador. La
escala del modelo produce velocidades efectivas distintas
según la frase. `--duracion-daniela` selecciona de 55 a 150
por ciento de duración del PCM ya generado.

El trabajador de Daniela combina duración y tono en la
misma instancia de Rubber Band. Con tono y duración a
100 usa el PCM original del modelo. La escala del
codificador alcanza el texto sintetizado. La duración y
el tono también alcanzan el eco tomado del paquete.

Durante la orden, el adaptador solo publica cuadros
completos de 256 muestras. Al terminar redondea la
cantidad objetivo al cuadro más cercano, con al menos
un cuadro para una entrada con audio. Compensa la
demora inicial y añade margen de entrada para vaciar la
cola. La salida se limita al objetivo. El anillo conserva
el corte por generación. Si falla la preparación se aplica
la política de respaldo de Daniela.

El usuario elige ambos ajustes. El umbral optativo de
eSpeak se describe en la [decisión 0078](0078-umbral-espeak-daniela.md).

[Instalación y uso](../entorno/instalar-daniela.md#velocidad-y-duración).
