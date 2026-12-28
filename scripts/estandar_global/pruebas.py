#!/usr/bin/env python3
"""Árbol trampa y garantías del trinquete. No compila código Rust."""
import copy
import json
import os
import runpy
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import comun
import lista


def infraccion(medida=60):
    return {'regla': 'lineas_funcion', 'archivo': 'crates/ejemplo/src/lib.rs',
            'sujeto': '::ejemplo@1', 'medida': medida, 'tope': 50, 'linea': 1}


def contenido(entradas):
    return {'protocolo': comun.PROTOCOLO, 'reglas': comun.REGLAS,
            'configuracion': comun.CONFIGURACION, 'entradas': entradas}


class Glosario(unittest.TestCase):
    # The names of the frozen debt and every stage of the migration are read from it.
    def test_the_bundled_glossary_can_be_used(self):
        folder = Path(__file__).resolve().parents[1] / 'ingles'
        glossary = runpy.run_path(str(folder / 'glossary.py'))
        self.assertEqual(list(glossary['problems'](glossary['read_glossary']())), [])


class Trinquete(unittest.TestCase):
    def test_deuda_nueva_crecimiento_obsoleta_y_linea_movida(self):
        item = infraccion()
        identidad = comun.clave(item)
        self.assertEqual(comun.comparar({identidad: item}, contenido([item])), [])
        movida = dict(item, linea=80)
        self.assertEqual(comun.comparar({identidad: movida}, contenido([item])), [])
        self.assertEqual(comun.comparar({identidad: item}, contenido([]))[0][0], 'nuevo')
        self.assertEqual(comun.comparar({identidad: infraccion(61)}, contenido([item]))[0][0], 'crecio')
        self.assertEqual(comun.comparar({}, contenido([item]))[0][0], 'obsoleto')

    def test_modos_no_ocultan_obsoletos_de_su_regla(self):
        item = infraccion()
        self.assertEqual(comun.comparar({}, contenido([item]), 'duplicacion'), [])
        self.assertEqual(comun.comparar({}, contenido([item]), 'topes')[0][0], 'obsoleto')

    def test_renamed_subject_keeps_its_frozen_limit(self):
        original = infraccion()
        renamed = dict(original, sujeto='::example@1')
        aliases = {'example': 'ejemplo'}
        current = {comun.clave(renamed): renamed}
        self.assertEqual(comun.comparar(current, contenido([original]), migration_aliases=aliases), [])
        renamed['medida'] += 1
        issues = comun.comparar(current, contenido([original]), migration_aliases=aliases)
        self.assertEqual([kind for kind, _ in issues], ['crecio'])
        current[comun.clave(original)] = original
        issues = comun.comparar(current, contenido([original]), migration_aliases=aliases)
        self.assertEqual([kind for kind, _ in issues], ['nuevo'])

    def test_closing_comments_are_optional(self):
        issue = dict(infraccion(), regla='guia_cierre', medida=1, tope=0)
        self.assertEqual(comun.comparar({comun.clave(issue): issue}, contenido([])), [])
        self.assertEqual(comun.comparar({}, contenido([issue])), [])

    def test_achicar_no_agrega_ni_aumenta_y_conserva_motivo(self):
        item = dict(infraccion(), excepcion=True, motivo='Contrato externo estable', decision='docs/decisiones/x.md')
        original = contenido([item])
        with patch.object(lista, 'cargar', return_value=copy.deepcopy(original)), \
                patch.object(lista, 'analizar', return_value={comun.clave(item): infraccion(61)}), \
                patch.object(lista, 'fuentes_actuales', return_value=[]), \
                patch.object(lista, 'guardar') as guardar:
            lista.achicar(Path('/tmp'))
        self.assertEqual(guardar.call_args.args[1]['entradas'], [item])

    # An entry with the names of before the migration is still the same debt.
    def test_achicar_conserva_la_deuda_con_nombres_anteriores(self):
        original = infraccion()
        renamed = dict(original, sujeto='::example@1', medida=55)
        gone = dict(infraccion(), sujeto='::otro@1')
        with patch.object(lista, 'cargar', return_value=contenido([original, gone])), \
                patch.object(lista, 'analizar', return_value={comun.clave(renamed): renamed}), \
                patch.object(lista, 'fuentes_actuales', return_value=[]), \
                patch.object(lista, 'migration_subject_aliases', return_value={'example': 'ejemplo'}), \
                patch.object(lista, 'guardar') as guardar:
            lista.achicar(Path('/tmp'))
        self.assertEqual(guardar.call_args.args[1]['entradas'], [dict(original, medida=55)])

    def test_duplicacion_identifica_copias_y_crecimiento_sin_texto_en_claves(self):
        funcion = {'archivo': 'a.rs', 'sujeto': '::a', 'linea': 1, 'cuerpo': 'dato_secreto ' * 80, 'tokens': 80}
        self.assertEqual(comun.duplicaciones([funcion]), [])
        copias = comun.duplicaciones([funcion, dict(funcion, sujeto='::b')])
        self.assertEqual(len(copias), 2)
        self.assertEqual(copias[0]['medida'], 2)
        self.assertNotIn('dato_secreto', comun.clave(copias[0]))

    def test_head_no_congela_archivos_nuevos_o_modificaciones(self):
        with tempfile.TemporaryDirectory() as carpeta:
            raiz = Path(carpeta)
            comun.git(raiz, 'init', '-q')
            archivo = raiz / 'crates/ejemplo/src/lib.rs'
            archivo.parent.mkdir(parents=True)
            archivo.write_text('fn anterior() {}')
            comun.git(raiz, 'add', '.')
            comun.git(raiz, '-c', 'user.name=Prueba', '-c', 'user.email=prueba@example.invalid',
                      'commit', '-qm', 'Árbol inicial')
            archivo.write_text('fn modificada() {}')
            archivo.with_name('nueva.rs').write_text('fn nueva() {}')
            anteriores = comun.fuentes_head(raiz)
            self.assertEqual([f['codigo'] for f in anteriores], ['fn anterior() {}'])
            self.assertEqual(len(comun.fuentes_actuales(raiz)), 2)

    def test_edicion_manual_de_lista_no_agrega_ni_aumenta_deuda(self):
        item = infraccion()
        anteriores = {comun.clave(item): item}
        comun.validar_reduccion(contenido([infraccion(55)]), anteriores)
        with self.assertRaisesRegex(ValueError, 'sin excepción'):
            comun.validar_reduccion(contenido([infraccion(61)]), anteriores)
        otro = dict(item, sujeto='::otra@1')
        with self.assertRaisesRegex(ValueError, 'sin excepción'):
            comun.validar_reduccion(contenido([otro]), anteriores)
        comun.validar_reduccion(contenido([dict(otro, excepcion=True)]), anteriores)

    def test_cargar_no_acepta_excepciones_manuales_sin_motivo_o_decision(self):
        with tempfile.TemporaryDirectory() as carpeta:
            raiz = Path(carpeta)
            for metadatos, mensaje in [({}, 'motivo'),
                                       ({'motivo': 'Cambio de contrato externo estable'}, 'decisión')]:
                with self.subTest(metadatos=metadatos):
                    item = dict(infraccion(61), excepcion=True, **metadatos)
                    comun.guardar(raiz, contenido([item]))
                    with self.assertRaisesRegex(ValueError, mensaje):
                        comun.cargar(raiz)

    def test_ausencia_de_detector_salteada_con_codigo_dos(self):
        with tempfile.TemporaryDirectory() as carpeta:
            entorno = dict(os.environ, CARGO_TARGET_DIR=carpeta,
                           PYTHONDONTWRITEBYTECODE='1')
            comando = [sys.executable, str(Path(__file__).with_name('verificar.py')), '--json']
            proceso = subprocess.run(comando, env=entorno, text=True,
                                     capture_output=True, check=False)
            self.assertEqual(proceso.returncode, 2)
            resultado = json.loads(proceso.stdout)
            self.assertEqual(resultado['estado'], 'salteada')
            self.assertIn('Falta', resultado['detalle'])

    def test_no_se_puede_recongelar(self):
        with tempfile.TemporaryDirectory() as carpeta:
            raiz = Path(carpeta)
            archivo = raiz / comun.LISTA
            archivo.parent.mkdir(parents=True)
            archivo.write_text('{}')
            with self.assertRaisesRegex(ValueError, 'ya existe'):
                lista.congelar(raiz)

    def test_excepcion_rechaza_falta_de_motivo_o_decision(self):
        argumentos = type('Argumentos', (), {'motivo': 'Atajo'})()
        with self.assertRaisesRegex(ValueError, 'motivo'):
            lista.excepcion(Path('/tmp'), argumentos)


class ArbolTrampa(unittest.TestCase):
    def analizar(self, codigo, productivo=True):
        raiz = comun.raiz_repositorio()
        return list(comun.analizar(raiz, [dict(comun.fuente('crates/trampa/src/lib.rs', codigo),
                                            productivo=productivo)]).values())

    def reglas(self, codigo, productivo=True):
        return {item['regla'] for item in self.analizar(codigo, productivo)}

    def test_todas_las_medidas_se_disparan_en_arbol_trampa(self):
        parametros = ', '.join(f'p{i}: usize' for i in range(8))
        cuerpo = '\n'.join('    let dato = 1;' for _ in range(52))
        decisiones = '\n'.join('    if true {}' for _ in range(11))
        metodos = '\n'.join(f'pub fn m{i}() {{}}' for i in range(11))
        codigo = (f'struct TrampaManager;\nimpl TrampaManager {{\n{metodos}\n}}\n'
                  f'fn nuevo({parametros}) {{\n{cuerpo}\n{decisiones}\n}}\n' + '\n' * 401)
        esperadas = set(comun.REGLAS) - {'duplicacion'}
        self.assertEqual(self.reglas(codigo), esperadas)

    def test_pruebas_excluidas_solo_del_tamano_productivo(self):
        codigo = '#[cfg(test)]\nmod pruebas {\n' + '\n' * 450 + '}\n'
        reglas = self.reglas(codigo)
        self.assertNotIn('lineas_archivo', reglas)
        self.assertIn('guia_cierre', reglas)

    def test_atributo_interno_test_solo_excluye_tamano_del_archivo(self):
        cuerpo = '\n'.join('let dato = 1;' for _ in range(52))
        codigo = '#![cfg(test)]\nfn ejemploManager() {\n' + cuerpo + '\n}\n' + '\n' * 401
        reglas = self.reglas(codigo)
        self.assertNotIn('lineas_archivo', reglas)
        self.assertTrue({'lineas_funcion', 'guia_cierre', 'glosario'} <= reglas)

    def test_atributo_interno_test_no_se_deduce_de_comentarios_o_literales(self):
        variantes = ['// #![cfg(test)]\n', '#![cfg(not(test))]\n',
                     '#![cfg(any(test, feature = "opcional"))]\n',
                     'const DATO: &str = "#![cfg(test)]";\n']
        for prefijo in variantes:
            with self.subTest(prefijo=prefijo):
                self.assertIn('lineas_archivo', self.reglas(prefijo + '\n' * 401))

    def test_nombre_pruebas_no_excluye_archivo_productivo(self):
        fuente = comun.fuente('crates/ejemplo/src/pruebas.rs', '\n' * 401)
        self.assertTrue(fuente['productivo'])
        actuales = comun.analizar(comun.raiz_repositorio(), [fuente])
        self.assertIn('lineas_archivo', {item['regla'] for item in actuales.values()})

    def test_literales_comentarios_imports_y_contrato_externo_no_son_declaraciones(self):
        codigo = ('use externo::Service;\n'
                  'impl Service for Tipo { fn Service() {} }\n'
                  'fn breve() { let dato = "if match while fn Manager"; /* if */ }')
        self.assertEqual(self.reglas(codigo), set())

    def test_cierre_exacto_por_funcion_y_control(self):
        cuerpo = '\n'.join('let dato = 1;' for _ in range(11))
        codigo = f'fn ejemplo() {{\nif true {{\n{cuerpo}\n}} // fin de if\n}} // fin de ejemplo\n'
        self.assertNotIn('guia_cierre', self.reglas(codigo))
        self.assertIn('guia_cierre', self.reglas(codigo.replace('fin de ejemplo', 'fin de otro')))

    def test_funciones_de_trait_y_closures_no_escapan(self):
        parametros = ', '.join(f'p{i}: usize' for i in range(6))
        codigo = f'trait Puerto {{ fn ejemplo({parametros}) {{}} }}'
        self.assertIn('parametros', self.reglas(codigo))
        closure = '|a,b,c,d,e,f| { if true {} }'
        self.assertIn('parametros', self.reglas(f'fn breve() {{ let cierre = {closure}; }}'))

    def test_contrato_entrada_rechaza_campos_invalidos_ausentes_y_desconocidos(self):
        fuente = comun.fuente('crates/trampa/src/lib.rs', 'fn breve() {}')
        variantes = [dict(fuente, productivo='si'), dict(fuente, glosario=[5]),
                     dict(fuente, desconocido=True)]
        for campo in ('file_path', 'codigo', 'productivo', 'glosario'):
            incompleta = dict(fuente)
            incompleta.pop(campo)
            variantes.append(incompleta)
        for invalida in variantes:
            with self.subTest(fuente=invalida):
                proceso = subprocess.run([str(comun.binario(comun.raiz_repositorio()))],
                                         input=json.dumps([invalida]), text=True,
                                         capture_output=True, check=False)
                self.assertEqual(proceso.returncode, 1)
                self.assertEqual(proceso.stdout, '')
                self.assertIn('error:', proceso.stderr)

    def test_guia_closure_admite_punto_y_coma_y_control_else(self):
        cuerpo = '\n'.join('let dato = 1;' for _ in range(11))
        codigo = (f'fn ejemplo() {{\nlet cierre = || {{\n{cuerpo}\n'
                  f'}}; // fin de closure\n}} // fin de ejemplo')
        self.assertNotIn('guia_cierre', self.reglas(codigo))
        codigo = (f'fn ejemplo() {{\nif true {{}} else {{\n{cuerpo}\n'
                  f'}} // fin de else\n}} // fin de ejemplo')
        self.assertNotIn('guia_cierre', self.reglas(codigo))

    def test_guia_admite_la_linea_anterior_solo_en_una_rama_con_else(self):
        cuerpo = '\n'.join('let dato = 1;' for _ in range(11))
        con_guia = (f'fn ejemplo() {{\nif true {{\n{cuerpo}\n// fin de if\n'
                    '} else {\n}\n} // fin de ejemplo')
        self.assertNotIn('guia_cierre', self.reglas(con_guia))
        # sin la guía, el bloque largo sigue fallando
        self.assertIn('guia_cierre', self.reglas(con_guia.replace('// fin de if\n', '')))
        # el nombre tiene que ser el de esa rama
        self.assertIn('guia_cierre', self.reglas(con_guia.replace('// fin de if', '// fin de while')))
        # fuera de una rama con `else`, la línea anterior no cuenta
        suelta = (f'fn ejemplo() {{\nif true {{\n{cuerpo}\n// fin de if\n'
                  '}\n} // fin de ejemplo')
        self.assertIn('guia_cierre', self.reglas(suelta))
        # un cierre que sigue con código tampoco admite la guía detrás
        closure = (f'fn ejemplo() {{\nmatch esperar(|limite| {{\n{cuerpo}\n// fin de closure\n'
                  '}) {\n_ => {}\n} // fin de match\n} // fin de ejemplo')
        self.assertNotIn('guia_cierre', self.reglas(closure))
        self.assertIn('guia_cierre', self.reglas(closure.replace('// fin de closure\n', '')))

    def test_async_y_firma_trait_sin_cuerpo_no_escapan(self):
        decisiones = '\n'.join('if true {}' for _ in range(11))
        codigo = f'fn ejemplo() {{ let futuro = async {{\n{decisiones}\n}}; }}'
        self.assertIn('complejidad', self.reglas(codigo))
        parametros = ', '.join(f'p{i}: usize' for i in range(6))
        self.assertIn('parametros', self.reglas(f'trait Puerto {{ fn ejemplo({parametros}); }}'))

    def test_una_cadena_larga_es_un_solo_token(self):
        literal = 'palabra ' * 200
        cuerpo = f'let texto = "{literal}";'
        codigo = f'fn primera() {{ {cuerpo} }} fn segunda() {{ {cuerpo} }}'
        self.assertNotIn('duplicacion', self.reglas(codigo))

    def test_duplicacion_usa_tokens_ast_sin_comentarios_ni_espacios(self):
        cuerpo = '\n'.join(f'let dato{i} = {i};' for i in range(25))
        codigo = f'fn primera() {{ {cuerpo} }}\nfn segunda() {{ /* ruido */ {cuerpo} }}'
        self.assertIn('duplicacion', self.reglas(codigo))

    def test_sintaxis_invalida_no_pasa_por_vacia(self):
        with self.assertRaises(ValueError):
            self.analizar('fn incompleta(')

    def test_match_booleanos_y_try_cuentan_decisiones_ast(self):
        decisiones = '\n'.join('let dato = a && b || c;' for _ in range(5))
        codigo = f'fn ejemplo() {{\n{decisiones}\n}} // fin de ejemplo'
        self.assertIn('complejidad', self.reglas(codigo))
        self.assertNotIn('complejidad', self.reglas('fn breve() { let x = "&& || ? if match"; }'))

    def test_publicos_sumados_entre_impls(self):
        primero = '\n'.join(f'pub fn a{i}() {{}}' for i in range(6))
        segundo = '\n'.join(f'pub fn b{i}() {{}}' for i in range(5))
        codigo = f'struct Tipo;\nimpl Tipo {{\n{primero}\n}}\nimpl Tipo {{\n{segundo}\n}}'
        self.assertIn('metodos_publicos', self.reglas(codigo))


if __name__ == '__main__':
    if not comun.binario(comun.raiz_repositorio()).is_file():
        suite = unittest.defaultTestLoader.loadTestsFromTestCase(Trinquete)
        resultado = unittest.TextTestRunner().run(suite)
        print('estándar: salteada la prueba del árbol trampa; falta compilar el detector AST')
        sys.exit(2 if resultado.wasSuccessful() else 1)
    unittest.main()
