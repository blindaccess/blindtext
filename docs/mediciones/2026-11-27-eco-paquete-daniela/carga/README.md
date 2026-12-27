# Eco de Daniela con carga adicional de CPU

Se repitió la secuencia base, paquete, paquete y base
con fuentes `03fe936e`, en Debian 13 en la VM 201.
Durante las cuatro series, un proceso `yes` concurrente
consumió 92,23 segundos de CPU. La entrada programó
12 teclas por serie, separadas por 83 ms. Daniela fue
el motor efectivo y se perdieron cero marcas en cada serie.

| Serie | Confirmadas | Primeros callbacks | A tiempo | p50 | Residuo de alineación |
| --- | ---: | ---: | ---: | ---: | ---: |
| Base a | | | | | Sin alineación inequívoca |
| Paquete a | 11 | 10 | 0/11 | 101,84 ms | 17,13 ms |
| Paquete b | 11 | 8 | 0/11 | 100,62 ms | 1,33 ms |
| Base b | 11 | 1 | 0/11 | 226,98 ms | 16,40 ms |

En las tres series alineadas, la duodécima llegada al lector
fijó el plazo del último eco confirmado.
La comparación de plazos excluye Base a. El auditor
no pudo asociar inequívocamente sus 12 teclas entre 16
llegadas internas dentro de la tolerancia máxima de 25 ms.
Con carga, el paquete produjo más callbacks observables
en las series alineadas y ninguno alcanzó el plazo.

Resumen, trazas y [guion](medir.sh).
`../resumir.py` se aplica a cada serie en una carpeta propia.
Las capturas completas quedan en
`/home/blindtext/blindtext-1127-carga-clips.uXEt3hEJ` de la VM.
