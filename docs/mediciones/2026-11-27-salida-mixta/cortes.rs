
    fn siguiente_pcm(
        dueno: &mut Dueno<Reales>,
        salida: &mut [f32],
    ) -> Result<super::cola::Trozo, Box<dyn std::error::Error>> {
        let fin = Instant::now() + Duration::from_secs(10);
        while Instant::now() < fin {
            let trozo = dueno.drenar(salida).map_err(|e| format!("{e:?}"))?;
            if trozo.muestras > 0 {
                return Ok(trozo);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Err("la orden no entregó PCM".into())
    }

    fn probar_corte_y_audio(dueno: &mut Dueno<Reales>) -> Result<(), Box<dyn std::error::Error>> {
        use aplicacion::SalidaAudio;
        use infraestructura_audio::crear_flujo_audio;

        let (control, mut productor, mut callback) = crear_flujo_audio::<64>(2)?;
        productor.preparar_generacion(&control.actual().unwrap())?;
        let frase = "La ventana está abierta y el siguiente documento queda listo para leer. ".repeat(6);
        let neuronal = dueno.encolar(Indole::Neuronal, &frase, Prioridad::Encolar)
            .map_err(|e| format!("{e:?}"))?;
        let mut pcm = [0.0; 512];
        let trozo = siguiente_pcm(dueno, &mut pcm)?;
        assert_eq!(trozo.inicio, Some(neuronal));
        let escrito = productor.escribir(&pcm[..trozo.muestras])?;
        assert_eq!(escrito, 128);
        assert!(escrito < trozo.muestras);

        let pendiente = dueno.encolar(Indole::Neuronal, "pendiente", Prioridad::Encolar)
            .map_err(|e| format!("{e:?}"))?;
        let rapido = dueno.encolar(Indole::Rapida, "eco", Prioridad::Interrumpir)
            .map_err(|e| format!("{e:?}"))?;
        let nueva = control.cortar()?;
        productor.preparar_generacion(&nueva)?;
        let mut salida = [1.0; 512];
        callback.procesar(&mut salida);
        assert!(salida.iter().all(|&muestra| muestra == 0.0));

        let trozo = siguiente_pcm(dueno, &mut pcm)?;
        assert_eq!(trozo.inicio, Some(rapido));
        let escrito_nuevo = productor.escribir(&pcm[..trozo.muestras])?;
        assert!(escrito_nuevo > 0);
        callback.procesar(&mut salida);
        assert!(salida[..escrito_nuevo].iter().zip(&pcm).all(|(a, b)| a.to_bits() == b.to_bits()));
        println!("salida común: neuronal={neuronal}, descartada={pendiente}, rápida={rapido}, muestras nuevas={escrito_nuevo}");

        dueno.cortar().map_err(|e| format!("{e:?}"))?;
        let anterior = dueno.encolar(Indole::Neuronal, &frase, Prioridad::Encolar)
            .map_err(|e| format!("{e:?}"))?;
        assert_eq!(dueno.drenar(&mut []).map_err(|e| format!("{e:?}"))?.muestras, 0);
        let nueva = dueno.encolar(Indole::Rapida, "siguiente", Prioridad::Interrumpir)
            .map_err(|e| format!("{e:?}"))?;
        assert_eq!(siguiente_pcm(dueno, &mut pcm)?.inicio, Some(nueva));
        println!("corte antes del PCM: neuronal={anterior}, rápida={nueva}");
        Ok(())
    }
