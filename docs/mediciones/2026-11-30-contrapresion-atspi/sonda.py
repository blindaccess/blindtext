from pathlib import Path

ruta = Path("crates/infraestructura_atspi/src/canal_eventos.rs")
fuente = ruta.read_text()
marca = "    use crate::pruebas_comunes::socket_disponible;"
assert fuente.count(marca) == 1
sonda = r'''
    #[test]
    fn sonda_cien_mil_eventos_bajos_y_un_foco() {
        const CAPACIDAD: usize = 4096;
        const TORMENTA: u64 = 100_000;
        use crate::pruebas_comunes::evento;

        let (mut emisor, mut receptor) = crear_canal_eventos(CAPACIDAD).unwrap();
        let bajo = evento("Object", ":1.7", "/tabla", "RowInserted", "", 1, None);
        let foco = evento("Object", ":1.8", "/boton", "StateChanged", "focused", 1, None);
        let bajo = Mensaje::decodificar(&bajo).unwrap();
        let foco = Mensaje::decodificar(&foco).unwrap();
        for _ in 0..TORMENTA {
            emisor.publicar(&bajo);
        }
        emisor.publicar(&foco);

        let mut drenados = 0;
        let mut focos = 0;
        while let Some(crudo) = receptor.recibir() {
            drenados += 1;
            if crudo.bytes() == foco.bytes() {
                focos += 1;
            }
        }
        println!("capacidad={CAPACIDAD} tormenta={TORMENTA} recibidos={} descartados={} drenados={drenados} focos={focos}",
                 receptor.recibidos(), receptor.descartados());
        assert_eq!(receptor.recibidos(), TORMENTA + 1);
        assert_eq!(receptor.descartados() + drenados, TORMENTA + 1);
        assert_eq!(focos, 0);
    }
'''
ruta.write_text(fuente.replace(marca, marca + "\n" + sonda))
