#!/usr/bin/env python3
"""Verifica sin modificar la lista: códigos 0 aprobada, 1 fallida, 2 salteada."""
import argparse
import sys

from comun import (
    Salteada,
    analizar,
    cargar,
    comparar,
    fuentes_actuales,
    imprimir,
    migration_subject_aliases,
    raiz_repositorio,
)


def ejecutar(argumentos):
    raiz = raiz_repositorio()
    actuales = analizar(raiz, fuentes_actuales(raiz))
    problemas = comparar(actuales, cargar(raiz), argumentos.modo, migration_subject_aliases(raiz))
    resultado = {'estado': 'fallida' if problemas else 'aprobada',
                 'detalle': f'{len(problemas)} incumplimientos nuevos, crecidos u obsoletos',
                 'problemas': [{'tipo': tipo, 'hallazgo': item} for tipo, item in problemas]}
    imprimir(resultado, argumentos.json)
    return 1 if problemas else 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--modo', choices=['topes', 'duplicacion', 'todos'], default='todos')
    parser.add_argument('--json', action='store_true')
    argumentos = parser.parse_args()
    try:
        return ejecutar(argumentos)
    except Salteada as error:
        imprimir({'estado': 'salteada', 'detalle': str(error)}, argumentos.json)
        return 2
    except (ValueError, OSError, KeyError, TypeError) as error:
        imprimir({'estado': 'fallida', 'detalle': str(error)}, argumentos.json)
        return 1


if __name__ == '__main__':
    sys.exit(main())
