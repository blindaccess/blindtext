from pathlib import Path
import sys


def varint(valor):
    if valor < 128:
        return bytes([valor])
    return bytes([(valor & 127) | 128]) + varint(valor >> 7)


def entero(campo, valor):
    return varint(campo << 3) + varint(valor)


def mensaje(campo, datos):
    return varint(campo << 3 | 2) + varint(len(datos)) + datos


def informacion(nombre, lado):
    dimension = mensaje(1, entero(1, lado))
    tensor = entero(1, 1) + mensaje(2, dimension * 2)
    return mensaje(1, nombre) + mensaje(2, mensaje(1, tensor))


lado = int(sys.argv[1])
nodo = mensaje(1, b'a') + mensaje(1, b'b') + mensaje(2, b'c') + mensaje(4, b'MatMul')
grafo = mensaje(1, nodo) + mensaje(2, b'matmul')
grafo += mensaje(11, informacion(b'a', lado)) + mensaje(11, informacion(b'b', lado))
grafo += mensaje(12, informacion(b'c', lado))
Path(sys.argv[2]).write_bytes(entero(1, 8) + mensaje(7, grafo) + mensaje(8, entero(2, 13)))
