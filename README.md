<div align="center">

# BlindText

**Un lector de pantalla para Linux, rápido y liviano, hecho en Rust.**

![Linux](https://img.shields.io/badge/Linux-Wayland%20y%20X11-informational)
![Debian 13](https://img.shields.io/badge/Debian-13-a80030)
![Rust](https://img.shields.io/badge/Rust-1.101-orange)
![Licencia GPL 3](https://img.shields.io/badge/licencia-GPL--3.0--or--later-blue)
![Estado: en desarrollo](https://img.shields.io/badge/estado-en%20desarrollo-yellow)

[English](README.en.md) · [Instalar](#-instalar) · [Mediciones](#-mediciones) · [Contar un problema](https://github.com/blindaccess/blindtext/issues)

</div>

## 👋 De qué se trata

Soy un desarrollador junior de Argentina y soy no vidente. Hago BlindText solo, apoyándome en Claude con una
cuenta de 20 dólares. El proyecto empezó el 5 de agosto de 2026. Va lento, pero avanza, corrigiendo los errores
que se van detectando.

No busco competir con nadie. Quiero un lector que ande lo más rápido y fluido que se pueda, para que
las personas ciegas o con baja visión puedan usar Linux.

## 🧭 Con honestidad

- **Tiene errores.** Seguramente aparezcan más cuando lo use más gente.
- **Le falta pulir.** Se probó sobre todo en una máquina virtual y en dos notebooks viejas.
- **Casi todo el código lo escribió una IA**: Claude y, en parte, Codex, que además lo auditó. Tiene unas
  2.800 pruebas automáticas, pero eso no reemplaza el uso real.
- **Lo visual no lo puedo revisar.** Si algo se ve mal, acá o en el programa, te pido disculpas. Avisame y
  lo arreglo.
- **Si dependés de un lector, no desinstales Orca.** Tenelo siempre a mano.

Si algo falla o se queda callado, [contalo acá](https://github.com/blindaccess/blindtext/issues). Se va
a ir puliendo.

## ✨ Qué hace hoy

- Lee el foco, lo que escribís, menús, listas, tablas, terminales, avisos y notificaciones.
- Navega páginas en Firefox y Chromium por encabezados, enlaces, campos y tablas.
- Lee Thunderbird, LibreOffice Writer y VS Code en los casos probados.
- Control calla la voz, y Control otra vez sigue desde ahí.
- Voces: [eSpeak NG](https://github.com/espeak-ng/espeak-ng) y las de
  [RHVoice](https://github.com/RHVoice/RHVoice) y [Piper](https://github.com/OHF-Voice/piper1-gpl), que corren con
  [ONNX Runtime](https://github.com/microsoft/onnxruntime). Se bajan, se dejan en la carpeta `BlindText` y se
  eligen con Insert+0.
- Habla en la pantalla donde se pone la clave: GDM, SDDM, greetd y Linux Mint.
- Habla en español y en inglés, con Insert o Bloq Mayús como tecla del lector.

**Escritorios:** GNOME, Plasma, Cinnamon y Xfce. En Sway y Hyprland el lector anda, pero el instalador
todavía no los contempla.

**Falta:** braille, matemática, más idiomas, y más horas de uso con personas y equipos distintos.

## 📦 Instalar

[**Bajar BlindText**](https://github.com/blindaccess/blindtext/releases/latest), para Debian 13, Ubuntu 26.04 y Linux
Mint 27, de 64 bits.

1. Bajá el archivo que termina en `.tar.gz` y descomprimilo.
2. Abrí una terminal en esa carpeta, con Orca leyendo.
3. Escribí `./instalar.sh` y apretá Enter. Si falta algún paquete, te pide la contraseña.
4. En Cinnamon y en Xfce, reiniciá la computadora al final.

Para volver atrás, `./desinstalar.sh`: deja Orca como estaba antes de instalar. Si estaba encendido, no apaga
BlindText hasta que Orca arranque y siga abierto unos segundos. Si estaba apagado, no lo enciende, y te lo dice.
Si dependés de la voz, antes apretá Alt+F2, escribí `orca --replace` y comprobá que se oiga.

En Fedora 45 y en Arch Linux el paquete se arma en una máquina con ese sistema y Rust:

```bash
sh scripts/package-linux.sh --sin-voces
```

Así el paquete habla con eSpeak. Para que también traiga lo que necesitan las voces de RHVoice y de Piper, antes
hay que [preparar ONNX Runtime](docs/entorno/instalar-onnx-runtime.md) en `~/ort-1.31.1` y armar las bibliotecas,
que tarda unos cinco minutos:

```bash
sh scripts/prepare-voice-libraries.sh ~/voice-libraries
```

```bash
sh scripts/package-linux.sh
```

El paquete queda en `~/paquetes` y se instala igual.

- [Guía en español](project_data/debian/LEEME.txt)
- [Voces: cómo instalarlas y qué otras se pueden usar](docs/entorno/voces.md)
- [Atajos](project_data/debian/SHORTCUTS.txt)
- [Preferencias](docs/entorno/configuracion.md)

## 📊 Mediciones

Son milisegundos desde la tecla hasta el primer sonido. El valor es la mediana: la mitad de las veces
tarda menos. Las hicimos nosotros, con nuestras herramientas, así que tomalas como orientación.

**Contra Orca, en la misma máquina virtual con Debian 13** (noviembre y diciembre de 2026, con versiones
anteriores de BlindText):

- Cambio de foco: BlindText 33, Orca 89.
- Callar la voz: BlindText 9, Orca 14.
- Decir la letra escrita: BlindText 14, Orca 24.
- Flecha en una lista: BlindText 20, Orca 39.
- Encabezado siguiente en Firefox: BlindText 15, Orca 215. Son solo 12 saltos.
- Memoria: BlindText 40 MB. Orca 76 MB, o 124 MB con su servicio de voz.

**En equipos viejos o con pocos recursos**, con eSpeak:

- HP con Core 2 Duo y 3 GB: una letra 16, una fila 28, una línea en la terminal 16, una línea en
  Chromium 15, una ventana nueva 111 y una línea en VS Code 85. Ahí VS Code dejó algunas líneas mudas, que después se
  corrigieron.
- Lenovo con AMD E-450 y Linux Mint: el lector usa un 12 % de un núcleo y 54 MB. Con Mateo, 21 % y 70 MB.

**Con placas de video integradas**, para la voz neuronal Daniela:

- Intel Iris Xe: empieza a hablar en 38 ms, contra 100 en el procesador.
- AMD Radeon HD 6320: no sirve. Necesitaría unos 36 segundos por cada segundo de voz.

El detalle, los métodos y los límites están en [las mediciones](docs/mediciones/README.md).

## 🤝 De quiénes aprendimos

- **[Orca](https://gitlab.gnome.org/GNOME/orca)**: nos enseñó qué tiene que decir un lector en Linux. Se
  leyó, no se copió su código.
- **[NVDA](https://www.nvaccess.org/)**: el esquema de atajos.
- **VoiceOver**: pausar y seguir con la misma tecla.
- **[Odilia](https://github.com/odilia-app/odilia)**: otro lector para Linux en Rust, que vale la pena
  mirar.

Y habla gracias a **eSpeak NG**, **RHVoice**, **Piper** y **ONNX Runtime**. Sin esos proyectos no tendría voz.

Lo que quisimos sumar:

- Un solo programa, sin servicio de voz aparte, pensado desde el principio para responder rápido.
- Una copia propia de lo que hay en pantalla, para no preguntarle todo al programa en cada tecla.
- Las letras se dicen en orden aunque el navegador se trabe.
- El menú de Cinnamon habla también en los programas que ya visitaste.

## 🛠️ Para programar

Son 27 crates de Rust, sin runtime asíncrono. La compuerta completa corre en Linux:

```bash
bash scripts/verify_project.sh
```

- [Arquitectura](docs/arquitectura.md), [decisiones](docs/decisiones.md) y [estado](docs/plan/estado.md)
- [Cómo colaborar](CONTRIBUTING.md) y [pruebas con programas reales](scripts/acceptance/README.md)
- [Cómo nos tratamos](CODE_OF_CONDUCT.md) y [cómo avisar en privado de un problema de seguridad](SECURITY.md)

Toda ayuda sirve: código, traducciones y, sobre todo, contar cómo te va usándolo.

## 📄 Licencia

BlindText es [GPL 3 o posterior](LICENSE). Lo que lo hace hablar tiene su propia licencia:

- **eSpeak NG**: GPL 3 o posterior.
- **RHVoice**: LGPL 2.1 o posterior, con una parte GPL 2 o posterior. **Mateo**, de Mateo Cedillo: Unlicense.
- **Piper**: GPL 3 o posterior. **Daniela**, entrenada por larcanio: su base tiene condiciones de investigación, así
  que BlindText no la incluye.
- **ONNX Runtime**: MIT.

[Qué pide cada voz](docs/entorno/voces.md#licencias).
