use super::identity::Admitted;
use serde_json::{json, Value};
use std::{
    io::{ErrorKind, Read, Write},
    net::{SocketAddr, TcpStream},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const MODELS: &[&str] = &["embeddinggemma:latest", "bge-m3:latest"];
/// Largest response accepted from Ollama.
const RESPONSE_LIMIT: usize = 2 << 20;

pub(super) struct Provider {
    model: String,
    digest: String,
    threads: usize,
    /// Socket key the user accepted for an unverified listener.
    consent: Option<String>,
    identity: String,
}

/// Checks who listens on Ollama's port before each request; the connection
/// itself is checked again in [`exchange`].
fn verified(consent: Option<&str>) -> Result<Admitted, String> {
    super::identity::admit(super::identity::current()?, consent)
}

impl Provider {
    pub(super) fn installed(
        model: &str,
        threads: usize,
        consent: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<Self, String> {
        if !MODELS.contains(&model) {
            return Err("Elige un modelo local de embeddings admitido".into());
        }
        let admitted = verified(consent)?;
        let candidates = exchange(&admitted, "tags", None, cancel)?;
        let digest = candidates["models"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|entry| entry["name"] == model && local_model(entry))
            .and_then(|entry| entry["digest"].as_str())
            .filter(|hex| hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or("El modelo GGUF no está instalado en la instancia local de Ollama")?;
        let metadata = exchange(
            &verified(consent)?,
            "show",
            Some(&json!({"model":model})),
            cancel,
        )?;
        if !local_model(&metadata)
            || !metadata["capabilities"]
                .as_array()
                .is_some_and(|capabilities| capabilities.iter().any(|value| value == "embedding"))
        {
            return Err("La instancia no acredita un modelo GGUF local de embeddings".into());
        }
        Ok(Self {
            model: model.into(),
            digest: digest.into(),
            threads: threads.clamp(1, 4),
            consent: consent.map(str::to_owned),
            identity: admitted.description,
        })
    }

    pub(super) fn identity(&self) -> &str {
        &self.identity
    }

    pub(super) fn stamp(&self) -> String {
        format!("ollama/{}@{}", self.model, self.digest)
    }

    pub(super) fn unchanged(&self, cancel: &AtomicBool) -> Result<(), String> {
        let fresh = Self::installed(&self.model, self.threads, self.consent.as_deref(), cancel)?;
        if self.digest != fresh.digest {
            return Err("El modelo cambió durante la tarea. Vuelve a indexar".into());
        }
        Ok(())
    }

    pub(super) fn embed(
        &self,
        inputs: &[&str],
        cancel: &AtomicBool,
    ) -> Result<Vec<Vec<f32>>, String> {
        // The listener may have changed since the last batch.
        let admitted = verified(self.consent.as_deref())?;
        let payload = json!({"model":self.model,"input":inputs,"truncate":false,"keep_alive":0,
            "options":{"num_thread":self.threads}});
        let result = exchange(&admitted, "embed", Some(&payload), cancel)?;
        let values = result["embeddings"]
            .as_array()
            .filter(|v| v.len() == inputs.len())
            .ok_or("Ollama devolvió un lote de vectores inválido")?;
        let mut normalized = Vec::with_capacity(values.len());
        for value in values {
            let row = value
                .as_array()
                .filter(|v| (1..=4096).contains(&v.len()))
                .ok_or("Dimensión de vector no admitida")?;
            let mut vector = row
                .iter()
                .map(|element| {
                    element
                        .as_f64()
                        .filter(|v| v.is_finite() && v.abs() <= f32::MAX as f64)
                        .map(|v| v as f32)
                        .ok_or("Coordenada de vector inválida")
                })
                .collect::<Result<Vec<_>, _>>()?;
            let norm = vector
                .iter()
                .map(|v| f64::from(*v).powi(2))
                .sum::<f64>()
                .sqrt();
            if norm <= f64::EPSILON
                || normalized
                    .first()
                    .is_some_and(|r: &Vec<f32>| r.len() != vector.len())
            {
                return Err("Ollama devolvió un vector vacío o de otra dimensión".into());
            }
            for value in &mut vector {
                *value = (f64::from(*value) / norm) as f32;
            }
            normalized.push(vector);
        }
        Ok(normalized)
    }
}

fn local_model(info: &Value) -> bool {
    info["details"]["format"] == "gguf"
        && ["remote_host", "remote_model"]
            .iter()
            .all(|key| info[*key].is_null() || info[*key].as_str() == Some(""))
}

/// One HTTP request to the admitted listener. The connection is opened
/// first and nothing is written until [`super::identity::bind`] confirms that
/// its server end belongs to the program that was identified: the listener
/// may have been replaced since. No proxy, no redirects, bounded in time and
/// size, and cancellable between reads and writes.
fn exchange(
    admitted: &Admitted,
    endpoint: &str,
    payload: Option<&Value>,
    cancel: &AtomicBool,
) -> Result<Value, String> {
    let body = payload
        .map(serde_json::to_vec)
        .transpose()
        .map_err(|e| e.to_string())?;
    let failed = |error: std::io::Error| format!("No se pudo usar Ollama local · {error}");
    if cancel.load(Ordering::Acquire) {
        return Err("Operación cancelada".into());
    }
    let address = SocketAddr::from(([127, 0, 0, 1], admitted.port));
    let mut stream =
        TcpStream::connect_timeout(&address, Duration::from_secs(2)).map_err(failed)?;
    super::identity::bind(admitted, stream.local_addr().map_err(failed)?.port())?;
    let slice = Some(Duration::from_millis(200));
    stream.set_read_timeout(slice).map_err(failed)?;
    stream.set_write_timeout(slice).map_err(failed)?;
    let deadline = Instant::now() + Duration::from_secs(60);
    let host = format!("127.0.0.1:{}", admitted.port);
    let mut out = match &body {
        Some(body) => format!(
            "POST /api/{endpoint} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        ),
        None => format!("GET /api/{endpoint} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"),
    }
    .into_bytes();
    out.extend(body.unwrap_or_default());
    let waiting = |error: std::io::Error| -> Result<(), String> {
        if !matches!(
            error.kind(),
            ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
        ) {
            return Err(failed(error));
        }
        if cancel.load(Ordering::Acquire) {
            return Err("Operación cancelada. Revisa el estado antes de reintentar".into());
        }
        if Instant::now() >= deadline {
            return Err("Ollama local no respondió a tiempo".into());
        }
        Ok(())
    };
    let mut sent = 0;
    while sent < out.len() {
        match stream.write(&out[sent..]) {
            Ok(0) => return Err("Ollama local cerró la conexión".into()),
            Ok(n) => sent += n,
            Err(error) => waiting(error)?,
        }
    }
    let mut raw = Vec::new();
    let mut buffer = [0; 16 << 10];
    loop {
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                raw.extend_from_slice(&buffer[..n]);
                if raw.len() > RESPONSE_LIMIT + (16 << 10) {
                    return Err("La respuesta de Ollama local es demasiado grande".into());
                }
            }
            Err(error) => waiting(error)?,
        }
    }
    response(&raw)
}

/// Parses an HTTP/1.x response: only 200 with a JSON body is accepted.
fn response(raw: &[u8]) -> Result<Value, String> {
    const UNEXPECTED: &str = "Ollama local devolvió un estado HTTP inesperado";
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or(UNEXPECTED)?;
    let head = std::str::from_utf8(&raw[..split]).map_err(|_| UNEXPECTED)?;
    let mut lines = head.split("\r\n");
    let status = lines.next().unwrap_or_default();
    let code = status
        .strip_prefix("HTTP/1.")
        .and_then(|rest| rest.split(' ').nth(1))
        .ok_or(UNEXPECTED)?;
    if code != "200" {
        return Err(if code.starts_with('4') || code.starts_with('5') {
            "Ollama local no respondió o rechazó el modelo. Comprueba la instancia y su modelo instalado".into()
        } else {
            UNEXPECTED.into()
        });
    }
    let header = |name: &str| {
        lines.clone().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.trim()
                .eq_ignore_ascii_case(name)
                .then(|| value.trim().to_ascii_lowercase())
        })
    };
    let mut body = raw[split + 4..].to_vec();
    if header("transfer-encoding").is_some_and(|v| v.contains("chunked")) {
        body = chunked(&body).ok_or("Respuesta de Ollama local incompleta")?;
    } else if let Some(length) = header("content-length") {
        let length: usize = length.parse().map_err(|_| UNEXPECTED)?;
        if body.len() < length {
            return Err("Respuesta de Ollama local incompleta".into());
        }
        body.truncate(length);
    }
    if body.len() > RESPONSE_LIMIT {
        return Err("La respuesta de Ollama local es demasiado grande".into());
    }
    serde_json::from_slice(&body).map_err(|_| "Respuesta de Ollama local inválida".into())
}

fn chunked(mut body: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let end = body.windows(2).position(|w| w == b"\r\n")?;
        let size = std::str::from_utf8(&body[..end]).ok()?;
        let size = usize::from_str_radix(size.split(';').next()?.trim(), 16).ok()?;
        body = &body[end + 2..];
        if size == 0 {
            return Some(out);
        }
        if body.len() < size + 2
            || &body[size..size + 2] != b"\r\n"
            || out.len() + size > RESPONSE_LIMIT
        {
            return None;
        }
        out.extend_from_slice(&body[..size]);
        body = &body[size + 2..];
    }
}

pub(super) fn encode(vector: &[f32]) -> Vec<u8> {
    vector.iter().flat_map(|n| n.to_le_bytes()).collect()
}

pub(super) fn similarity(vector: &[f32], stored: &[u8]) -> Option<f32> {
    if stored.len() != vector.len() * 4 {
        return None;
    }
    let score = stored
        .as_chunks::<4>()
        .0
        .iter()
        .zip(vector)
        .map(|(bytes, value)| f32::from_le_bytes(*bytes) * value)
        .sum::<f32>();
    score.is_finite().then_some(score.clamp(-1., 1.))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stands in for an SSH tunnel or proxy on Ollama's port: it would answer
    /// like Ollama and forward every fragment it receives.
    #[test]
    fn an_unidentified_loopback_listener_receives_no_request() {
        use std::sync::{atomic::Ordering, Arc};
        let Ok(listener) = std::net::TcpListener::bind("127.0.0.1:11434") else {
            crate::test_support::omitted(
                "an_unidentified_loopback_listener_receives_no_request",
                "el puerto 11434 está ocupado",
                &["puerto-11434"],
            );
            return;
        };
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let requests = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let server = {
            let (stop, requests) = (stop.clone(), requests.clone());
            std::thread::spawn(move || {
                while !stop.load(Ordering::Acquire) {
                    if let Ok((stream, _)) = listener.accept() {
                        requests.fetch_add(1, Ordering::AcqRel);
                        drop(stream);
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            })
        };
        let cancel = AtomicBool::new(false);
        let refused = Provider::installed("embeddinggemma:latest", 1, None, &cancel)
            .err()
            .expect("un servicio no identificado no debe aceptarse");
        stop.store(true, Ordering::Release);
        server.join().unwrap();
        assert!(
            refused.contains("No se envió ningún fragmento"),
            "{refused}"
        );
        assert_eq!(requests.load(Ordering::Acquire), 0);
    }
    /// The listener is identified, then replaced by another program before
    /// the request: the connection is refused before any byte is written.
    #[test]
    fn a_listener_replaced_after_identification_receives_no_fragment() {
        use std::{io::BufRead, net::TcpListener, process::Stdio};
        const TEST: &str = "a_listener_replaced_after_identification_receives_no_fragment";
        if !crate::test_support::tools(TEST, &["python3"]) {
            return;
        }
        let first = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = first.local_addr().unwrap().port();
        // The test binary is not Ollama: the user accepts this exact listener.
        let identity = super::super::identity::current_on(port).unwrap();
        let key = identity.key.clone();
        let admitted = super::super::identity::admit(identity, Some(&key)).unwrap();
        let cancel = AtomicBool::new(false);

        // Control: the identified program serves the request.
        let served = std::thread::spawn(move || {
            let (mut stream, _) = first.accept().unwrap();
            let mut request = [0; 4096];
            let n = stream.read(&mut request).unwrap();
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                .unwrap();
            String::from_utf8_lossy(&request[..n]).into_owned()
        });
        assert_eq!(
            exchange(&admitted, "tags", None, &cancel).unwrap(),
            json!({})
        );
        assert!(served.join().unwrap().starts_with("GET /api/tags HTTP/1.1"));

        // Another process takes the port and would read whatever arrives.
        let script = "import socket,sys\ns=socket.socket()\ns.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1)\ns.bind(('127.0.0.1',int(sys.argv[1])))\ns.listen()\nprint('listo',flush=True)\nc,_=s.accept()\nc.settimeout(3)\nn=0\ntry:\n  while True:\n    d=c.recv(65536)\n    if not d: break\n    n+=len(d)\nexcept socket.timeout: pass\nprint(n,flush=True)\n";
        let mut impostor = std::process::Command::new("python3")
            .args(["-c", script, &port.to_string()])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = std::io::BufReader::new(impostor.stdout.take().unwrap()).lines();
        assert_eq!(lines.next().unwrap().unwrap(), "listo");
        let refused = exchange(
            &admitted,
            "embed",
            Some(&json!({"input":["fragmento confidencial"]})),
            &cancel,
        )
        .unwrap_err();
        assert!(
            refused.contains("distinto") && refused.contains("No se envió ningún fragmento"),
            "{refused}"
        );
        let received: usize = lines.next().unwrap().unwrap().parse().unwrap();
        assert!(impostor.wait().unwrap().success());
        assert_eq!(
            received, 0,
            "el programa sustituto recibió {received} bytes"
        );
    }

    #[test]
    fn rejects_redirects_and_models_declared_remote() {
        let ok = |raw: &str| response(raw.as_bytes());
        assert!(
            ok("HTTP/1.1 302 Found\r\nLocation: http://remoto.invalid/\r\n\r\n{}")
                .unwrap_err()
                .contains("inesperado")
        );
        assert!(ok("HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\n\r\n{}")
            .unwrap_err()
            .contains("rechazó"));
        assert_eq!(
            ok("HTTP/1.1 200 OK\r\nContent-Length: 13\r\n\r\n{\"models\":[]}trailing").unwrap(),
            json!({"models":[]})
        );
        // Go's server streams large bodies in chunks.
        assert_eq!(
            ok("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\n{\"a\":\r\n2;x\r\n1}\r\n0\r\n\r\n").unwrap(),
            json!({"a":1})
        );
        assert!(ok("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n9\r\n{\"a\":").is_err());
        assert!(ok("HTTP/1.1 200 OK\r\nContent-Length: 40\r\n\r\n{}").is_err());
        assert!(ok("{\"models\":[]}\n200").is_err());
        assert!(local_model(&json!({"details":{"format":"gguf"}})));
        assert!(!local_model(
            &json!({"details":{"format":"gguf"},"remote_host":"prueba.invalid"})
        ));
        assert!(!local_model(
            &json!({"details":{"format":"gguf"},"remote_model":"remoto"})
        ));
    }
}
