# costo aislado de fonemizar palabra y oración

- fecha2026-11-04, vm201linux x86_64, espeak-ng1.52.0y rust1.99.1; entorno completo conservado con la captura. vm de3gib/4vcpucon límite2, qemu en e-cores8–15/nice19/ioidle; captura fijada al vcpu0. no compilación en paralelo. binario release y fuentes exactas preservados en evidencia.
- casos: palabra «hola» y oración «esta es una oración de prueba para las voces neuronales.». salida ipa7/117bytesconstantes. dos procesos con motor propio,100pares de calentamiento y1000pares por proceso, alternando orden. primera palabra se toma tras inicialización; primera oración se toma después de esa palabra, por lo que no se presenta como inicio frío independiente.
- intervalo de pared con Instantalrededor del wrapper síncrono completo: traducción c, validación utf8/progreso y copia al buffer preasignado. incluye costo de reloj y posibles desalojos del planificador, sin restar sobrecosto. no incluye inicialización, transporte/sondeo del servicio ni audio. resultados almacenados después de la captura; sin heaptrack.
- percentiles por rango más cercano, índice ceil(n*p/100)-1en orden ascendente; dos regresiones prueban1000muestras, cardinalidades pequeñas y entradas vacías/porcentajes inválidos. csvrecalculado independientemente y cotejado con stdout; no se eliminan valores atípicos.
- corrida1, palabra: p50=2391ns(2,391µs),p95=2505ns,p99=2791ns; mínimo2230ns,máximo38646ns, primera40956ns.
- corrida1, oración: p50=30308ns(30,308µs),p95=31358ns,p99=38296ns; mínimo29861ns,máximo339885ns, primera55339ns.
- corrida2, palabra: p50=2409ns,p95=2630ns,p99=3033ns; mínimo2223ns,máximo8634ns, primera43878ns.
- corrida2, oración: p50=29958ns,p95=32362ns,p99=38052ns; mínimo29357ns,máximo123577ns, primera55951ns.
- captura funcional y contextual, no objetivo universal ni comparación con orca. sólo dos textos, una voz y este entorno virtual; pausas del planificador y cachés influyen. no acredita tiempo al primer audio, costo de cola, salida física, velocidad máxima usable ni tiempos en una voz neuronal. f10.007/.008y f01siguen pendientes.
- verificación: dos regresiones del percentil y1042workspace linux sin fallos/omisiones, cinco controles completos;321archivos de crates/scripts coinciden. siete controles mac aprobados con864ejecutadas/tres omisiones cubiertas en linux; integrado main1.01.27,aacb90d.
