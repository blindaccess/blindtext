"""agrega `// fin de <nombre>` en los cierres que el detector del estándar marca, en los crates pedidos.

uso: compilar antes el detector (cargo build --manifest-path scripts/estandar_global/detector/Cargo.toml
--target-dir target/estandar-global) y correr: python3 scripts/estandar_global/poner_guias.py . crate1,crate2
después: cargo fmt --all --check y python3 scripts/estandar_global/lista.py achicar.
"""
import re
import sys
from pathlib import Path

raiz = Path(sys.argv[1]).resolve()
crates = set(sys.argv[2].split(','))
sys.path.insert(0, str(raiz / 'scripts' / 'estandar_global'))
from comun import analizar, fuentes_actuales  # noqa: E402

hallazgos = analizar(raiz, fuentes_actuales(raiz))
por_archivo = {}
for item in hallazgos.values():
    if item['regla'] != 'guia_cierre':
        continue
    partes = item['archivo'].split('/')
    if len(partes) < 2 or partes[0] != 'crates' or partes[1] not in crates:
        continue
    nombre = re.match(r'.*cierre:(.+)@\d+$', item['sujeto']).group(1)
    por_archivo.setdefault(item['archivo'], []).append((item['linea'], nombre))

puestas, salteadas = 0, []
for archivo, lista in sorted(por_archivo.items()):
    ruta = raiz / archivo
    lineas = ruta.read_text().split('\n')
    # de abajo hacia arriba: una guía insertada no corre las líneas que faltan
    for linea, nombre in sorted(lista, reverse=True):
        texto = lineas[linea - 1]
        cuerpo = texto.rstrip()
        if '//' in cuerpo:
            salteadas.append(f'{archivo}:{linea}: {cuerpo.strip()[:60]} ({nombre})')
            continue
        # cuando la línea sigue con código después de la llave, la guía no puede ir detrás: va
        # adentro del bloque, en la línea anterior, que es donde rustfmt la deja
        resto = re.sub(r'^\s*\}', '', cuerpo)
        sigue = re.sub(r'^[;,)\]]*', '', resto).strip()
        if sigue and not resto.lstrip().startswith('//') and linea >= 2:
            # la guía va al final de la última línea adentro del bloque: sola en su renglón
            # sumaría una línea que los topes congelados ya no admiten
            anterior = lineas[linea - 2].rstrip()
            if not anterior.strip() or '//' in anterior:
                salteadas.append(f'{archivo}:{linea - 1}: {anterior.strip()[:60]} ({nombre})')
                continue
            lineas[linea - 2] = f'{anterior} // fin de {nombre}'
            puestas += 1
            continue
        if not re.search(r'\}[);,]*$', cuerpo):
            salteadas.append(f'{archivo}:{linea}: {cuerpo.strip()[:60]} ({nombre})')
            continue
        lineas[linea - 1] = f'{cuerpo} // fin de {nombre}'
        puestas += 1
    ruta.write_text('\n'.join(lineas))
print(f'guías puestas: {puestas}; salteadas: {len(salteadas)}')
for s in salteadas[:40]:
    print('  salteada', s)
