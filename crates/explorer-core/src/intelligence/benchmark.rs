//! Opt-in measurement against an isolated, preinstalled real Ollama model.
use super::*;

const DOCUMENTS: &[(&str, &str)] = &[
    ("cortafuegos", "El cortafuegos descarta paquetes no solicitados. UFW permite abrir solo el puerto 22 desde el segmento de administración. La política por defecto deniega ingresos. Se revisan los registros de tráfico bloqueado."),
    ("redes", "WireGuard establece un túnel cifrado entre las sedes. Cada par tiene una clave pública y una dirección privada. Las rutas permitidas se anuncian a través de la interfaz del túnel."),
    ("dns", "El resolvedor DNS traduce dominios a direcciones. Un caché reduce consultas repetidas. DNSSEC permite verificar firmas de registros y detectar respuestas falsificadas."),
    ("copias", "Después de perder una base de datos se restaura el respaldo nocturno y se reproducen los registros de transacciones. La prueba de recuperación se hace en una máquina independiente."),
    ("rust", "Cargo construye el binario y ejecuta las pruebas del proyecto Rust. El compilador verifica préstamos, vidas útiles y acceso concurrente a la memoria."),
    ("contenedores", "Docker Compose levanta la aplicación y su base de datos en contenedores. El archivo de configuración define servicios, volúmenes persistentes y puertos publicados."),
    ("miniaturas", "El explorador crea vistas previas de fotografías a partir de versiones pequeñas. El caché se invalida cuando cambia el archivo. La orientación EXIF se respeta."),
    ("tiempo", "NTP sincroniza los relojes de los servidores. Un reloj incorrecto invalida certificados y altera el orden de los registros. Chrony consulta fuentes de tiempo."),
    ("privacidad", "Los documentos privados se procesan en el propio equipo. El índice guarda fragmentos y puede eliminarse desde la configuración. Los archivos originales permanecen intactos."),
    ("discos", "Un volumen Btrfs tiene instantáneas de solo lectura. SMART vigila los errores del disco. Una unidad NVMe reduce la latencia de lecturas aleatorias."),
    ("cocina", "La masa de maíz se mezcla con agua tibia y sal. Las tortillas se cuecen sobre el comal caliente hasta que se inflan. Se sirven con verduras."),
    ("huerto", "En primavera se plantan tomates y albahaca en macetas. El riego debe llegar a las raíces. El compost se mezcla con la tierra del huerto."),
    ("ciclismo", "El cambio trasero de la bicicleta se ajusta tensando el cable. La cadena debe desplazarse sin rozar. Se limpia y lubrica después de las rutas."),
    ("historia", "La fotografía del puerto muestra los antiguos almacenes. Los barcos mercantes transportaban grano. El archivo municipal conserva planos de los muelles."),
    ("cables", "Para llevar la señal de una cámara se instala cable de red. Se prueban los pares del conector. El conmutador alimenta la cámara mediante PoE."),
    ("cifrado", "Los volúmenes cifrados protegen los datos cuando la máquina está apagada. LUKS gestiona ranuras de desbloqueo y cabeceras. Se guarda una copia de recuperación."),
];
const LITERAL: &[(&str, &str)] = &[
    ("UFW puerto", "cortafuegos"),
    ("WireGuard cifrado", "redes"),
    ("restaura respaldo", "copias"),
    ("Cargo Rust", "rust"),
    ("Docker Compose", "contenedores"),
    ("vistas previas fotografías", "miniaturas"),
    ("NTP Chrony", "tiempo"),
    ("DNSSEC firmas", "dns"),
    ("tomates albahaca", "huerto"),
];
const QUERIES: &[(&str, &str)] = &[
    ("rechazar conexiones entrantes no deseadas", "cortafuegos"),
    ("enlazar ordenadores distantes por un canal seguro", "redes"),
    ("recuperar datos borrados mediante un respaldo", "copias"),
    ("compilar y probar software escrito en Rust", "rust"),
    ("levantar servicios aislados con Docker", "contenedores"),
    (
        "generar pequeñas vistas previas de fotografías",
        "miniaturas",
    ),
    (
        "mantener los relojes de varios servidores sincronizados",
        "tiempo",
    ),
    ("traducir nombres de dominio a una dirección de red", "dns"),
    ("cultivar plantas comestibles en macetas", "huerto"),
];

fn call(
    core: &ExplorerCore,
    mode: &str,
    root: &Path,
    options: Value,
    cancel: &AtomicBool,
) -> Value {
    run(core, mode, root, &options, cancel, |_, _| {}).unwrap()
}

#[test]
#[ignore = "requires the real, isolated EmbeddingGemma measurement runner"]
fn real_ollama_spanish() {
    assert_eq!(std::env::var("TANATL_REAL_OLLAMA_QA").as_deref(), Ok("1"));
    let iface = fs::read_to_string("/proc/net/dev").unwrap();
    assert_eq!(iface.lines().skip(2).count(), 1);
    assert!(iface.contains("lo:"));
    let temp = tempfile::Builder::new()
        .prefix("tanatl-embeddings-")
        .tempdir()
        .unwrap();
    let core = ExplorerCore::with_dirs(
        temp.path().join("home"),
        temp.path().join("config"),
        temp.path().join("cache"),
    )
    .unwrap();
    let corpus = temp.path().join("espanol");
    fs::create_dir(&corpus).unwrap();
    for (name, body) in DOCUMENTS {
        fs::write(corpus.join(format!("{name}.txt")), body).unwrap();
    }
    storage::save(
        &core.config_dir,
        "tool-registry",
        &json!({"semanticIndex":true,"contentIndex":true}),
    )
    .unwrap();
    let model = "embeddinggemma:latest";
    let cancel = AtomicBool::new(false);
    let mut report =
        json!({"documents":DOCUMENTS.len(),"queries":QUERIES.len(),"k":3,"results":{}});
    for mode in ["contentIndex", "semanticIndex"] {
        let start = Instant::now();
        let build = call(
            &core,
            mode,
            &corpus,
            json!({"operation":"build","model":model}),
            &cancel,
        );
        assert_eq!(build["total"], DOCUMENTS.len());
        let indexing_ms = start.elapsed().as_millis() as u64;
        let mut evaluations = Vec::new();
        let mut correct = 0;
        let mut rr = 0.;
        for (query, name) in QUERIES {
            let now = Instant::now();
            let found = call(
                &core,
                mode,
                &corpus,
                json!({"operation":"search","model":model,"query":query}),
                &cancel,
            );
            let elapsed = now.elapsed().as_secs_f64() * 1000.;
            let expected = format!("{name}.txt");
            let file_names: Vec<_> = found["matches"]
                .as_array()
                .unwrap()
                .iter()
                .take(3)
                .map(|entry| {
                    let path = Path::new(entry["path"].as_str().unwrap());
                    assert!(path.starts_with(&corpus) && path.is_file());
                    path.file_name().unwrap().to_str().unwrap().to_owned()
                })
                .collect();
            let rank = file_names
                .iter()
                .position(|entry| entry == &expected)
                .map(|n| n + 1);
            if let Some(rank) = rank {
                correct += 1;
                rr += 1. / rank as f64;
            }
            evaluations.push(json!({"query":query,"expected":expected,"top3":file_names,"rank":rank,"milliseconds":elapsed}));
        }
        let mut latencies: Vec<_> = evaluations
            .iter()
            .map(|row| row["milliseconds"].as_f64().unwrap())
            .collect();
        latencies.sort_by(f64::total_cmp);
        let total = QUERIES.len() as f64;
        let path = fs::read_dir(core.cache_dir.join("intelligence"))
            .unwrap()
            .flatten()
            .find(|f| f.file_name().to_string_lossy().starts_with(mode))
            .unwrap()
            .path();
        let bytes = fs::metadata(path).unwrap().len();
        let now = Instant::now();
        let unchanged = call(
            &core,
            mode,
            &corpus,
            json!({"operation":"build","model":model}),
            &cancel,
        );
        assert_eq!(unchanged["updated"], 0);
        report["results"][mode] = json!({"indexMs":indexing_ms,"bytes":bytes,"medianQueryMs":latencies[latencies.len()/2],
            "recallAt3":correct as f64/total,"precisionAt3":correct as f64/(total*3.),"mrrAt3":rr/total,
            "incrementalNoChangeMs": now.elapsed().as_millis() as u64, "provider":build["provider"],"evaluation":evaluations});
    }
    let mut literal = 0;
    for (query, name) in LITERAL {
        let results = call(
            &core,
            "contentIndex",
            &corpus,
            json!({"operation":"search","query":query}),
            &cancel,
        );
        let expected = corpus.join(format!("{name}.txt"));
        literal += usize::from(
            results["matches"]
                .as_array()
                .unwrap()
                .iter()
                .take(3)
                .any(|row| row["path"] == json!(expected)),
        );
    }
    report["ftsLiteralAt3"] = json!({"hits":literal,"queries":LITERAL.len()});
    fs::write(
        corpus.join("rust.txt"),
        "Cargo compila módulos seguros con Rust.",
    )
    .unwrap();
    let now = Instant::now();
    let updated = call(
        &core,
        "semanticIndex",
        &corpus,
        json!({"operation":"build","model":model}),
        &cancel,
    );
    assert_eq!(updated["updated"], 1);
    report["incrementalOneChangedMs"] = json!(now.elapsed().as_millis() as u64);
    fs::write(
        corpus.join("extra.txt"),
        "Documento nuevo en un trabajo interrumpido.",
    )
    .unwrap();
    assert!(run(
        &core,
        "semanticIndex",
        &corpus,
        &json!({"operation":"build","model":model}),
        &cancel,
        |_, _| {
            cancel.store(true, Ordering::Release);
        }
    )
    .is_err());
    cancel.store(false, Ordering::Release);
    let restarted = call(
        &core,
        "semanticIndex",
        &corpus,
        json!({"operation":"build","model":model}),
        &cancel,
    );
    assert_eq!(restarted["updated"], 1);
    report["cancelAndResume"] = json!(true);
    for mode in ["contentIndex", "semanticIndex"] {
        call(
            &core,
            mode,
            &corpus,
            json!({"operation":"remove","model":model}),
            &cancel,
        );
    }
    assert_eq!(
        fs::read_dir(core.cache_dir.join("intelligence"))
            .unwrap()
            .count(),
        0
    );
    report["indicesRemoved"] = json!(true);
    println!("TANATL_EMBEDDINGS={report}");
}
