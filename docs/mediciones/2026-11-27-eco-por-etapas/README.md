# Etapas del eco confirmado de Daniela

Debian 13 en la VM 201, Rust 1.100.0, ONNX Runtime 1.31.1 y
Daniela High. La base fue `55b3558`, con la versión 1.02.44
del lector y la reutilización del área de decodificación.
La sonda imprimió en la copia privada las etapas del trabajador
con identidad de orden. La asignación a causa usa la marca que
registra la salida del lector al aceptar esa orden.

Se enviaron 12 letras por serie. El orden fue 83, 667, 667 y
83 ms entre teclas. El auditor existente emparejó la llegada
de la tecla con la inyección. Se obtuvieron cuatro cierres
sin marcas perdidas.

- A ritmo lento, las 24 teclas se confirmaron y se admitieron.
  Las 24 órdenes publicaron PCM y llegaron al callback.
  22 de 22 llegaron antes de la tecla siguiente.
- A ritmo rápido, se confirmaron y se admitieron 23 de 24.
  Una tecla tuvo marca de llegada y careció de confirmación.
  Diez órdenes publicaron PCM. Cinco llegaron a su primer
  callback y dos cumplieron el plazo de la tecla siguiente.
- De las 13 órdenes admitidas sin PCM a ritmo rápido, tres
  llegaron obsoletas al trabajador, una quedó obsoleta durante
  el codificador y nueve terminaron el codificador vigentes
  y se cortaron antes de publicar. Las medianas de duración
  del codificador por serie estuvieron entre 7,7 y 8,5 ms.

La mayor pérdida ocurrió antes de publicar PCM. Los cinco casos
con publicación y sin primera marca de callback dejan otra parte
del recorrido por explicar. Los tiempos parten de marcas de
laboratorio y no incluyen validación de una salida física.

Resultados por tecla.
[Guion que instrumenta y mide el lector](medir.sh).
[Traza y análisis del eco previo](../2026-11-23-corte-y-eco-daniela/README.md).

Para reproducir el cruce desde la raíz del repositorio:

```sh
d=docs/mediciones/2026-11-27-eco-por-etapas
python3 -B "$d/analizar-etapas.py" \
  docs/mediciones/2026-11-23-corte-y-eco-daniela/f12-040-auditar-marcas.py \
  "$d/trazas/rapido-1" "$d/trazas/lento-1" "$d/trazas/lento-2" "$d/trazas/rapido-2"
```

Las capturas completas quedaron en
`/home/blindtext/blindtext-1127-eco-repetir.s6Aoasee` en la VM.
Se limpió el target de la sonda.
