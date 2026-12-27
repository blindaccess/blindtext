"""Compara un constructor por proceso, con fuente de sonda idéntica y sin publicar audio."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tomllib


def sha(ruta):
    return hashlib.sha256(ruta.read_bytes()).hexdigest()


def medir(binario, entorno):
    p = subprocess.run([str(binario)], env=entorno, capture_output=True, text=True,
                       check=True, timeout=10)
    tiempos = re.findall(r'^preparacion_ns=(\d+)$', p.stdout, re.MULTILINE)
    if len(tiempos) != 1 or not 0 < int(tiempos[0]) < 2**64:
        raise ValueError('Duración inicial ausente o inválida')
    pcm = re.search(r'^sintesis=Ok\(Terminada\) muestras=(\d+) energia_cuadrados=(\d+)$',
                    p.stdout, re.MULTILINE)
    if not pcm or not all(int(x) > 0 for x in pcm.groups()):
        raise ValueError('La sonda posterior no produjo PCM con señal')
    if 'preparacion=ok\n' not in p.stdout or 'segunda=ciclo_reclamado\n' not in p.stdout:
        raise ValueError('Ciclo de preparación inesperado')
    bibliotecas = sorted({linea.split('=', 1)[1] for linea in p.stdout.splitlines()
                          if linea.startswith('biblioteca_cargada=')})
    if len(bibliotecas) != 1:
        raise ValueError('Biblioteca efectiva ausente o ambigua')
    return {'preparacion_ns': int(tiempos[0]), 'stdout': p.stdout, 'stderr': p.stderr,
            'biblioteca_efectiva': bibliotecas[0], 'biblioteca_sha256': sha(Path(bibliotecas[0]))}


def crear_entorno(target, datos):
    entorno = os.environ.copy()
    retiradas = []
    for nombre in list(entorno):
        if nombre in {'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'LD_PRELOAD', 'RUSTUP_TOOLCHAIN'} or nombre.startswith(('BLINDTEXT_ESPEAK_', 'CARGO_PROFILE_MEDICION_')):
            retiradas.append(nombre)
            entorno.pop(nombre)
    entorno.update(PATH=str(Path.home()/'.cargo/bin')+':'+entorno['PATH'],
                   CARGO_TARGET_DIR=str(target), CARGO_BUILD_JOBS='2', CARGO_INCREMENTAL='0',
                   RUSTUP_TOOLCHAIN='1.99.1', LC_ALL='C.UTF-8', ESPEAK_DATA_PATH=str(datos),
                   LD_LIBRARY_PATH='/usr/lib/x86_64-linux-gnu')
    return entorno


def main():
    parser = argparse.ArgumentParser()
    for nombre in ('viejo', 'nuevo', 'target', 'datos', 'salida'):
        parser.add_argument(nombre, type=Path)
    a = parser.parse_args()
    a.salida.mkdir()
    entorno = crear_entorno(a.target, a.datos)
    fuentes = {}
    for nombre, raiz in [('v1.01.86', a.viejo), ('candidato-44b9474', a.nuevo)]:
        fixture = raiz/'crates/ffi_espeak/examples/sonda_guardia.rs'
        archivos = [*sorted((raiz/'crates/ffi_espeak/src').rglob('*.rs')),
                    raiz/'Cargo.toml', raiz/'Cargo.lock', raiz/'.cargo/config.toml', fixture]
        fuentes[nombre] = {'perfil': tomllib.loads((raiz/'Cargo.toml').read_text())['profile']['medicion'],
                           'archivos': {str(p.relative_to(raiz)): sha(p) for p in archivos},
                           'sonda_sha256': sha(fixture)}
        with (a.salida/('compilar-'+nombre+'.log')).open('w') as registro:
            subprocess.run(['cargo', 'build', '--locked', '--offline', '--profile', 'medicion',
                            '-p', 'ffi_espeak', '--example', 'sonda_guardia'], cwd=raiz,
                           env=entorno, stdout=registro, stderr=subprocess.STDOUT, check=True)
        binario = a.salida/('bin-'+nombre)
        shutil.copy2(a.target/'medicion/examples/sonda_guardia', binario)
        fuentes[nombre]['binario_sha256'] = sha(binario)
    primero, segundo = fuentes.values()
    if primero['perfil'] != segundo['perfil'] or primero['sonda_sha256'] != segundo['sonda_sha256']:
        raise ValueError('Perfil o sonda diferentes')
    for ruta in ('Cargo.toml', 'Cargo.lock', '.cargo/config.toml'):
        if primero['archivos'][ruta] != segundo['archivos'][ruta]:
            raise ValueError('Configuración distinta: '+ruta)
    orden = ['v1.01.86', 'candidato-44b9474', 'candidato-44b9474', 'v1.01.86',
             'candidato-44b9474', 'v1.01.86', 'v1.01.86', 'candidato-44b9474']
    meta = {'fecha_utc': datetime.now(timezone.utc).isoformat(), 'fuentes': fuentes,
            'entorno_retirado_solo_nombres': retiradas, 'nice': os.nice(0),
            'compilador': subprocess.check_output(['rustc', '-Vv'], env=entorno, text=True),
            'sistema': subprocess.check_output(['uname', '-a'], text=True),
            'carga_inicial': Path('/proc/loadavg').read_text().strip(),
            'datos_archivos_sha256': {str(p.relative_to(a.datos)): sha(p)
                                     for p in sorted(a.datos.rglob('*')) if p.is_file()},
            'procesos': []}
    for i, nombre in enumerate(orden, 1):
        datos = medir(a.salida/('bin-'+nombre), entorno)
        meta['procesos'].append({'posicion': i, 'revision': nombre, **datos})
    meta['carga_final'] = Path('/proc/loadavg').read_text().strip()
    (a.salida/'procedencia.json').write_text(json.dumps(meta, ensure_ascii=False, indent=2)+'\n')
    print(json.dumps({nombre: [p['preparacion_ns'] for p in meta['procesos'] if p['revision'] == nombre]
                      for nombre in fuentes}))


if __name__ == '__main__':
    main()
