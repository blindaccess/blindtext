# Remuestreo de 22.050 a 48.000 Hz en PipeWire

Pruebas en Debian 13 en la VM 201, con PipeWire 1.6.11 y
las fuentes de `ab787b4f`. El lector monta su salida con la
frecuencia del motor. El flujo de cliente usa 22.050 Hz y
PipeWire adapta las muestras al reloj de 48.000 Hz del
grafo. El testigo usa el productor y el callback de audio
por cuadros con la misma duplicación mono a estéreo.

## Control de tono

El primer intento usó el enlazador del banco mono. Se
adaptó la copia privada para asociar FL con FL y FR con
FR. Cada repetición conectó el flujo al sumidero y comprobó
la tasa del grafo por el informe de tiempo de PipeWire.

- Entrada de 66.150 muestras con seno de 1 kHz y amplitud 0,5.
  El productor aceptó la totalidad y el callback copió la
  misma cantidad.
- Las tres capturas tuvieron 144.000 cuadros entre los
  extremos con señal sobre el umbral. La duración fue 3,000 segundos
  y el estimador por cruces dio 1.000,014 Hz en las tres.
- Los canales coincidieron muestra a muestra. Las capturas
  completas tienen el mismo SHA-256. El grabador registró
  el cierre estricto como error al terminarlo con TERM.
  Conservó 211.968 cuadros por serie y cero bytes de resto.
  El testigo y el auditor de señal terminaron con éxito.

Primera serie.
[Testigo](testigo.rs), [auditor](auditar.py) y
ajuste del enlace.

## PCM real de Daniela

El testigo sintetizó una frase completa con Daniela High
y ONNX Runtime 1.31.1. Guardó el PCM de origen antes de
abrir la salida. El flujo aceptó y copió 95.488 muestras
a 22.050 Hz, equivalentes a 4,330522 segundos.

El comparador creó una referencia por interpolación
lineal independiente, de 207.863 muestras a 48.000 Hz.
La captura total del monitor fue de 413.696 cuadros.
Se alineó el segmento con la referencia. La correlación
global fue **0,999317**, con cuatro ventanas de 0,999162
a 0,999482 y cero milisegundos de deriva entre ellas. La
diferencia máxima entre canales fue cero. Las lecturas
del grabador terminaron en cuadros completos y el cierre
estricto con TERM informó código 1.

El ensayo sintético del comparador alineó un desplazamiento
conocido de 317 cuadros y rechazó un corte de 20 ms. El
segmento real precargado permite verificar que se conserva
la forma de onda y el ritmo al remuestrear. f12.017 queda
acreditado en PipeWire. Los huecos al sintetizar por tramos
siguen en el trabajo de ritmo de generación y latencia del
lector. La evidencia acústica corresponde al monitor.

Comparación, flujo,
huellas del PCM y [comparador](comparar.py).

Para repetirlo en una copia Debian, aplicar
el enlace estéreo con
`git apply --unidiff-zero` y copiar
[testigo-voz](testigo-voz/) a
`crates/pruebas_extremo_a_extremo/examples/testigo_voz`.
Configurar `BLINDTEXT_ORT`, `BLINDTEXT_VOZ` y el prefijo
PipeWire privado de la prueba anterior. Compilar con
`cargo build --locked --release -p pruebas_extremo_a_extremo --example testigo_voz`.
Ejecutar `capturar.sh` bajo `scripts/audio-nulo.sh --`
con el prefijo de salida, el binario y `--voz fuente.pcm`.
Pasar el PCM fuente y la captura a `comparar.py`. Los
PCM completos quedaron en la VM, bajo
`/home/blindtext/blindtext-1128-remuestreo.JeaYJpLJ`.
