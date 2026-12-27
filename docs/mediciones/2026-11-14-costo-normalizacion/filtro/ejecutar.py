from pathlib import Path
import csv,hashlib,json,os,shutil,subprocess,sys,tarfile,time,tomllib
from datetime import datetime,timezone

if sys.flags.optimize:
    raise SystemExit('El analizador requiere Python sin -O')
raiz=Path(sys.argv[1]); target=Path(sys.argv[2]); resultados=raiz/'resultados';resultados.mkdir()
entorno=os.environ.copy(); retiradas=[]
for nombre in list(entorno):
    if nombre in {'RUSTFLAGS','CARGO_ENCODED_RUSTFLAGS','RUSTUP_TOOLCHAIN','PYTHONOPTIMIZE'} or nombre.startswith('CARGO_PROFILE_MEDICION_'):
        retiradas.append(nombre);entorno.pop(nombre)
entorno.update(PATH=str(Path.home()/'.cargo/bin')+':'+entorno['PATH'],CARGO_TARGET_DIR=str(target),CARGO_BUILD_JOBS='2',CARGO_INCREMENTAL='0',LC_ALL='C.UTF-8',RUSTUP_TOOLCHAIN='1.99.1')
meta=json.loads((raiz/'fuentes.json').read_text()); meta={'fuentes':meta,'entorno_retirado_solo_nombres':retiradas,'fecha_utc':datetime.now(timezone.utc).isoformat(),'perfil':'medicion','nice':os.nice(0),'jobs':2,'incremental':0}
meta['compilador']=subprocess.check_output(['rustc','-Vv'],env=entorno,text=True)
meta['sistema']=subprocess.check_output(['uname','-a'],text=True)
meta['cpu']=subprocess.check_output(['lscpu','-J'],text=True)
meta['carga_inicial']=Path('/proc/loadavg').read_text().strip()
for tag in ('v1.01.84','candidato-469d507'):
    destino=raiz/tag;destino.mkdir()
    with tarfile.open(raiz/(tag+'.tar.gz')) as archivo: archivo.extractall(destino,filter='data')
    perfil=tomllib.loads((destino/'Cargo.toml').read_text())['profile']['medicion']
    meta['fuentes'][tag]['perfil']=perfil
    for nombre in ('crates/pruebas_extremo_a_extremo/examples/costo_normalizacion.rs','crates/pruebas_extremo_a_extremo/examples/soporte/estadistica.rs','.cargo/config.toml','rust-toolchain.toml'):
        meta['fuentes'][tag].setdefault('fixture_y_configuracion',{})[nombre]=hashlib.sha256((destino/nombre).read_bytes()).hexdigest()
    with (raiz/('compilar-'+tag+'.log')).open('w') as registro:
        subprocess.run(['cargo','build','--locked','--offline','--profile','medicion','-p','pruebas_extremo_a_extremo','--example','costo_normalizacion'],cwd=destino,env=entorno,stdout=registro,stderr=subprocess.STDOUT,check=True)
    binario=resultados/('bin-'+tag);shutil.copy2(target/'medicion/examples/costo_normalizacion',binario)
    meta['fuentes'][tag]['binario_sha256']=hashlib.sha256(binario.read_bytes()).hexdigest()
assert meta['fuentes']['v1.01.84']['fixture_y_configuracion']==meta['fuentes']['candidato-469d507']['fixture_y_configuracion']
assert meta['fuentes']['v1.01.84']['perfil']==meta['fuentes']['candidato-469d507']['perfil']
orden=[('v1.01.84',1),('candidato-469d507',1),('candidato-469d507',2),('v1.01.84',2),('candidato-469d507',3),('v1.01.84',3),('v1.01.84',4),('candidato-469d507',4)]
meta['procesos']=[]
for posicion,(tag,numero) in enumerate(orden,1):
    salida=resultados/f'{tag}-{numero}.csv';comando=[str(resultados/('bin-'+tag)),str(salida)]
    inicio=datetime.now(timezone.utc).isoformat();tomado=time.monotonic_ns()
    p=subprocess.run(comando,env=entorno,capture_output=True,text=True,check=True)
    meta['procesos'].append({'posicion':posicion,'tag':tag,'proceso':numero,'csv':salida.name,'csv_sha256':hashlib.sha256(salida.read_bytes()).hexdigest(),'comando':comando,'inicio_utc':inicio,'duracion_externa_ns':time.monotonic_ns()-tomado,'stdout':p.stdout,'stderr':p.stderr})
analizador=raiz/'candidato-469d507/docs/revisiones/2026-11-05-costo-normalizacion/nativo/analisis.py'
meta['analizador_sha256']=hashlib.sha256(analizador.read_bytes()).hexdigest()
for tag in ('v1.01.84','candidato-469d507'):
    for bloque,(primero,segundo) in enumerate(((1,2),(3,4)),1):
        p=subprocess.run(['python3','-B',str(analizador),str(resultados/f'{tag}-{primero}.csv'),str(resultados/f'{tag}-{segundo}.csv')],env=entorno,capture_output=True,text=True,check=True)
        datos=json.loads(p.stdout);(resultados/f'analisis-{tag}-bloque{bloque}.json').write_text(json.dumps(datos,ensure_ascii=False,indent=2)+'\n')
referencia=None
for tag,n in orden:
    with (resultados/f'{tag}-{n}.csv').open() as archivo:
        filas=list(csv.DictReader(archivo))
    declaradas=[fila for fila in filas if fila['tipo'] in {'configuracion','resultado'}]
    if referencia is None:referencia=declaradas
    assert declaradas==referencia,('entradas/opciones/salidas distintas',tag,n)
meta['configuracion_y_salidas_identicas_entre_revisiones']=True
meta['carga_final']=Path('/proc/loadavg').read_text().strip()
(resultados/'procedencia.json').write_text(json.dumps(meta,ensure_ascii=False,indent=2)+'\n')
print(json.dumps({'resultado':'aprobado','directorio':str(resultados),'procesos':len(orden),'bloques':'ABBA y BAAB','salidas_identicas':True}))
