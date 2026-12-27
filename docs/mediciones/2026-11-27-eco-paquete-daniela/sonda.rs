
    fn sacar_pcm(motor: &mut infraestructura_voz::MotorLector) -> (Vec<f32>, Vec<u64>) {
        use infraestructura_voz::motor_lector::tomar_inicio_orden;
        use std::time::{Duration, Instant};

        let plazo = Instant::now() + Duration::from_secs(20);
        let mut muestras = Vec::new();
        let mut inicios = Vec::new();
        let mut bloque = [0.0; 513];
        while Instant::now() < plazo {
            let trozo = motor.sintetizar_por_orden(&mut bloque).unwrap();
            muestras.extend_from_slice(&bloque[..trozo.muestras]);
            inicios.extend(tomar_inicio_orden(motor));
            if trozo.terminado {
                return (muestras, inicios);
            }
            if trozo.muestras == 0 {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        panic!("plazo de PCM agotado");
    }

    fn mismo_pcm(actual: &[f32], esperado: &[f32]) {
        assert!(!actual.is_empty());
        assert_eq!(actual.len(), esperado.len());
        assert!(actual.iter().zip(esperado).all(|(a, b)| a.to_bits() == b.to_bits()));
    }

    #[test]
    fn paquete_real_publica_el_clip_y_descarta_pcm_anterior_al_cortar() {
        use dominio::ClaveClipCaracter::{Letra, Signo};
        use infraestructura_voz::MotorLector;
        use infraestructura_voz::motor_lector::{iniciar_eco, tomar_inicio_orden};
        use infraestructura_voz::paquete_daniela::PaqueteDaniela;
        use std::time::{Duration, Instant};

        let ruta = PathBuf::from(std::env::var_os("BLINDTEXT_PAQUETE_PRUEBA").unwrap());
        let paquete = PaqueteDaniela::abrir(&ruta).unwrap();
        let a: Vec<f32> = paquete.buscar_clave("letra/U+0061").unwrap().muestras().collect();
        let b: Vec<f32> = paquete.buscar_clave("letra/U+0062").unwrap().muestras().collect();
        assert!(a != b);
        let preparacion = ffi_espeak::PreparacionEspeak::nueva_con_trozo(60).unwrap();
        let piper = Piper::crear_con_respaldo_y_paquete(preparacion, modelos().unwrap(), Some(ruta))
            .map_err(|(error, _)| error).unwrap();
        let mut motor = MotorLector::Daniela(piper);

        iniciar_eco(&mut motor, "a", Letra('a')).unwrap();
        let id = motor.ultima_orden();
        let (pcm, inicios) = sacar_pcm(&mut motor);
        mismo_pcm(&pcm, &a);
        assert_eq!(inicios, [id]);

        iniciar_eco(&mut motor, "a", Letra('a')).unwrap();
        let plazo = Instant::now() + Duration::from_secs(8);
        let mut primera = [0.0; 1];
        loop {
            assert!(Instant::now() < plazo);
            if motor.sintetizar_por_orden(&mut primera).unwrap().muestras == 1 {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        mismo_pcm(&primera, &a[..1]);
        assert_eq!(tomar_inicio_orden(&mut motor), Some(motor.ultima_orden()));
        motor.control().cortar().unwrap();

        iniciar_eco(&mut motor, "b", Letra('b')).unwrap();
        let id = motor.ultima_orden();
        let (pcm, inicios) = sacar_pcm(&mut motor);
        mismo_pcm(&pcm, &b);
        assert_eq!(inicios, [id]);

        iniciar_eco(&mut motor, "espacio", Signo(' ')).unwrap();
        let id = motor.ultima_orden();
        let (pcm, inicios) = sacar_pcm(&mut motor);
        assert!(pcm.iter().any(|m| *m != 0.0) && pcm.iter().all(|m| m.is_finite()));
        assert_eq!(inicios, [id]);
        eprintln!("Clips exactos: a={} b={}; respaldo por síntesis={} muestras.", a.len(), b.len(), pcm.len());
    }
