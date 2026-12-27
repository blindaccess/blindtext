# Paquete de audio de Daniela

El primer paquete se generó con Daniela High y ONNX Runtime 1.31.1
en Debian 13. Las locuciones se tomaron de las API de mensajes del
lector. Se sintetizó una vez cada texto distinto y se compartió su
segmento entre las claves equivalentes.

| Clase | Claves |
| --- | ---: |
| Letras con sus variantes de caja y diacríticos | 66 |
| Dígitos | 10 |
| Signos reconocidos por el léxico | 55 |
| Roles del protocolo | 131 |
| Estados presentes o ausentes concordados por rol | 3144 |
| **Total** | **3406** |

La auditoría independiente confirmó 296 segmentos únicos de una sola
pista f32 little-endian a 22.050 Hz, con 4.784.128 muestras. El índice
tiene claves distintas, todos los intervalos tienen señal finita y los
segmentos cubren el archivo de audio completo. Los archivos quedaron
con permisos de dueño. El paquete se conserva en la VM y la escucha
queda pendiente. Los pesos de ONNX son insumos locales.

Auditoría, [verificador independiente](auditar.py)
y huellas de insumos.

Paquete local del primer ensayo en `/home/blindtext/blindtext-1127-paquete.0FDr0I2i/paquete`.

La revisión final `generar_paquete_daniela` produjo un manifiesto
versionado para `es_AR-daniela-high`, publicado después de completar
el índice y el PCM. La auditoría volvió a confirmar las mismas
3.406 claves y 296 segmentos, esta vez con 4.797.696 muestras.
Al repetir el comando con el mismo directorio salió `AlreadyExists`
y los hashes de los tres archivos permanecieron idénticos. Los ruidos
del modelo fueron los de la voz instalada en ambas generaciones y
las huellas de audio de paquetes distintos pueden diferir.

Auditoría del formato 1,
manifiesto y SHA-256.

Paquete del formato 1 en `/home/blindtext/blindtext-1127-paquete-final.8hUzcirf/paquete`. Se limpió su target.

## Lectura experimental del paquete

El ejemplo de laboratorio aplicado sobre `d966d2f` abrió el
paquete real en Debian. Comprobó las 3.406 claves, los 296
rangos contiguos y el contenido PCM. Obtuvo la vista de
`letra/U+0061` y leyó sus ocho primeras muestras. Rechazó
una copia con el PCM reducido a cuatro bytes y otra con la
clave de esa letra repetida.

El dueño del mapa usa la región anónima de solo lectura que
ya emplea ONNX. La vista presta bytes al lector mientras vive
el dueño y convierte cada muestra little-endian. La prueba
valida antes de ofrecer un clip. Quedan integrar el paquete
en el lector, ligar sus claves a los anuncios y verificar
corte y generaciones con PCM cacheado. f12.031 sigue parcial.

Parche experimental.

Registros y copias negativas en `/home/blindtext/blindtext-1127-leer-paquete.M1Du2ZWN` de la VM, con target limpio.
