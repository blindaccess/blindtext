from pathlib import Path

ruta = Path("crates/infraestructura_atspi/src/canal_eventos.rs")
texto = ruta.read_text()
marca = "    productor: Productor<EventoCrudo>,"
assert texto.count(marca) == 1
texto = texto.replace(marca, marca + "\n    umbral_bajo: usize,")
marca = "        let publicado = EventoCrudo::copiar(mensaje.bytes())"
assert texto.count(marca) == 1
texto = texto.replace(marca, """        if self.productor.ocupacion() >= self.umbral_bajo
            && let Ok(evento) = crate::evento::decodificar_evento(mensaje)
            && crate::descarte_eventos::prioridad(&crate::descarte_eventos::ClaveEvento::from(&evento))
                <= crate::descarte_eventos::Prioridad::MasBaja
        {
            self.contadores.descartados.fetch_add(1, Ordering::Relaxed);
            return;
        }
""" + marca)
marca = "            productor,"
assert texto.count(marca) == 1
texto = texto.replace(marca, marca + "\n            umbral_bajo: capacidad - capacidad / 32,")
assert texto.count("assert_eq!(focos, 0);") == 1
texto = texto.replace("assert_eq!(focos, 0);", "assert_eq!(focos, 1);")
ruta.write_text(texto)
