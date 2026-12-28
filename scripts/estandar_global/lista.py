#!/usr/bin/env python3
"""Operaciones explícitas del trinquete: congelar, achicar o aceptar una excepción."""
import argparse
import sys

from comun import (
    CONFIGURACION,
    LISTA,
    PROTOCOLO,
    REGLAS,
    Salteada,
    analizar,
    cargar,
    clave,
    fuentes_actuales,
    fuentes_head,
    git,
    guardar,
    migration_subject_aliases,
    pair_with_frozen,
    raiz_repositorio,
)


def congelar(raiz):
    if (raiz / LISTA).exists():
        raise ValueError('La lista ya existe: congelar solo se admite por primera vez')
    revision = git(raiz, 'rev-parse', 'HEAD').decode().strip()
    actuales = analizar(raiz, fuentes_head(raiz))
    guardar(raiz, {'protocolo': PROTOCOLO, 'reglas': REGLAS, 'configuracion': CONFIGURACION, 'origen_head': revision,
                  'entradas': [actuales[k] for k in sorted(actuales)]})
    return f'Congeladas {len(actuales)} infracciones exclusivamente de HEAD {revision}'


def achicar(raiz):
    contenido = cargar(raiz)
    actuales = analizar(raiz, fuentes_actuales(raiz))
    anteriores = contenido['entradas']
    frozen = {clave(item): item for item in anteriores}
    vigentes = pair_with_frozen(actuales, frozen, migration_subject_aliases(raiz))
    nuevas = []
    for item in anteriores:
        actual = vigentes.get(clave(item))
        if actual is not None:
            copia = dict(item)
            copia['medida'] = min(item['medida'], actual['medida'])
            nuevas.append(copia)
    contenido['entradas'] = nuevas
    guardar(raiz, contenido)
    return f'Lista reducida: {len(anteriores)} entradas anteriores, {len(nuevas)} vigentes'


def excepcion(raiz, argumentos):
    if not argumentos.motivo or len(argumentos.motivo.strip()) < 20:
        raise ValueError('La excepción requiere un motivo concreto de al menos 20 caracteres')
    decision = argumentos.decision
    if not decision or not decision.startswith('docs/decisiones/'):
        raise ValueError('La excepción requiere --decision docs/decisiones/archivo.md')
    archivo = (raiz / decision).resolve()
    if not archivo.is_relative_to((raiz / 'docs/decisiones').resolve()) or not archivo.is_file():
        raise ValueError('La decisión debe existir dentro de docs/decisiones')
    if len(archivo.read_text().strip()) < 80:
        raise ValueError('La decisión debe explicar regla, motivo, consecuencias y reversión')
    contenido = cargar(raiz)
    actuales = analizar(raiz, fuentes_actuales(raiz))
    identidad = argumentos.identidad
    if identidad not in actuales:
        raise ValueError('La identidad solicitada no es un incumplimiento vigente')
    item = dict(actuales[identidad], excepcion=True, motivo=argumentos.motivo.strip(),
                decision=decision)
    contenido['entradas'] = [e for e in contenido['entradas'] if clave(e) != identidad] + [item]
    contenido['entradas'].sort(key=clave)
    guardar(raiz, contenido)
    return 'Excepción registrada con motivo y decisión; revisar el diff antes de aceptar'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('operacion', choices=['congelar', 'achicar', 'excepcion'])
    parser.add_argument('--identidad', help='Identidad JSON [regla, archivo, sujeto] exacta')
    parser.add_argument('--motivo')
    parser.add_argument('--decision')
    argumentos = parser.parse_args()
    try:
        raiz = raiz_repositorio()
        if argumentos.operacion == 'congelar':
            mensaje = congelar(raiz)
        elif argumentos.operacion == 'achicar':
            mensaje = achicar(raiz)
        else:
            mensaje = excepcion(raiz, argumentos)
        print(f'estándar: {mensaje}')
        return 0
    except Salteada as error:
        print(f'estándar: salteada; {error}')
        return 2
    except (ValueError, OSError, KeyError, TypeError) as error:
        print(f'estándar: fallida; {error}')
        return 1


if __name__ == '__main__':
    sys.exit(main())
