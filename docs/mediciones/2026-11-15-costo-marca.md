# costo de una marca de latencia

Fecha: 2026-11-15 Córdoba. Punto f01.026. Mide cuánto cuesta escribir una marca en el anillo de `concurrencia::marcas`, para confirmar que instrumentar cada etapa no altera lo que se mide.

## cómo se midió

- Ejemplo `costo_marca` de `banco_latencia`, compilado con el perfil `release`: 10 millones de llamadas a `EscritorMarcas::marcar` en un solo hilo, con el lector vaciando el anillo cada 2048 marcas. El tiempo total se toma con `std::time::Instant` y se divide por la cantidad de llamadas.
- Máquina virtual 201, Debian 13, kernel 7.2.12+deb13-cloud-amd64, 4 procesadores virtuales sobre núcleos de eficiencia, con `nice 19`. Tres corridas seguidas.
- Comando: `cargo run --release -p banco_latencia --example costo_marca`.

## resultado

- Máquina virtual: 2,1 ns, 2,0 ns y 2,6 ns por marca. Ninguna marca perdida.
- Mac (arm64, solo como referencia): 3,0 ns por marca.

El objetivo del punto era menos de 50 ns. Con siete marcas por frase el costo total queda por debajo de 20 ns, despreciable frente al presupuesto de 0,1 ms de la etapa más corta.

## límites

- Es un solo hilo: no mide el costo con el lector corriendo a la vez en otro núcleo, donde la línea de caché del índice viaja entre núcleos.
- No incluye el costo de leer el reloj (`clock_gettime`), que paga el llamador.
- La cifra de la máquina virtual no es definitiva (riesgo r08); falta repetirla en hardware físico (f01.033).
