use super::documents::memory_input;
use serde_json::{json, Value};
use std::{
    process::{Command, Stdio},
    sync::atomic::AtomicBool,
    time::Duration,
};

const MODELS: &[&str] = &["embeddinggemma:latest", "bge-m3:latest"];

pub(super) struct Provider {
    model: String,
    digest: String,
    threads: usize,
}

impl Provider {
    pub(super) fn installed(
        model: &str,
        threads: usize,
        cancel: &AtomicBool,
    ) -> Result<Self, String> {
        if !MODELS.contains(&model) {
            return Err("Elige un modelo local de embeddings admitido".into());
        }
        let candidates = request("tags", None, cancel)?;
        let digest = candidates["models"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|entry| entry["name"] == model && local_model(entry))
            .and_then(|entry| entry["digest"].as_str())
            .filter(|hex| hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or("El modelo GGUF no está instalado en la instancia local de Ollama")?;
        let metadata = request("show", Some(&json!({"model":model})), cancel)?;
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
        })
    }

    pub(super) fn stamp(&self) -> String {
        format!("ollama/{}@{}", self.model, self.digest)
    }

    pub(super) fn unchanged(&self, cancel: &AtomicBool) -> Result<(), String> {
        let fresh = Self::installed(&self.model, self.threads, cancel)?;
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
        let payload = json!({"model":self.model,"input":inputs,"truncate":false,"keep_alive":0,
            "options":{"num_thread":self.threads}});
        let result = request("embed", Some(&payload), cancel)?;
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

fn request(endpoint: &str, payload: Option<&Value>, cancel: &AtomicBool) -> Result<Value, String> {
    let mut command = Command::new("/usr/bin/curl");
    command.env_clear().args([
        "-q",
        "--silent",
        "--show-error",
        "--fail",
        "--max-redirs",
        "0",
        "--write-out",
        "\n%{http_code}",
        "--noproxy",
        "*",
        "--proto",
        "=http",
        "--connect-timeout",
        "2",
        "--max-time",
        "60",
    ]);
    let input = if let Some(payload) = payload {
        command.args([
            "--header",
            "Content-Type: application/json",
            "--data-binary",
            "@-",
        ]);
        memory_input(&serde_json::to_vec(payload).map_err(|e| e.to_string())?)?
    } else {
        Stdio::null()
    };
    command.arg(format!("http://127.0.0.1:11434/api/{endpoint}"));
    let output = crate::local_command::run_with_input(
        &mut command,
        Duration::from_secs(65),
        2 << 20,
        cancel,
        input,
    )
    .map_err(|e| format!("No se pudo usar Ollama local · {e}"))?;
    if !output.status.success() {
        return Err("Ollama local no respondió o rechazó el modelo. Comprueba la instancia y su modelo instalado".into());
    }
    response(&output.stdout)
}

fn response(bytes: &[u8]) -> Result<Value, String> {
    let body = bytes
        .strip_suffix(b"\n200")
        .ok_or("Ollama local devolvió un estado HTTP inesperado")?;
    serde_json::from_slice(body).map_err(|_| "Respuesta de Ollama local inválida".into())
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
    #[test]
    fn rejects_redirects_and_models_declared_remote() {
        assert!(response(b"{\"models\":[]}\n302").is_err());
        assert!(response(b"{\"models\":[]}\n200").is_ok());
        assert!(local_model(&json!({"details":{"format":"gguf"}})));
        assert!(!local_model(
            &json!({"details":{"format":"gguf"},"remote_host":"prueba.invalid"})
        ));
        assert!(!local_model(
            &json!({"details":{"format":"gguf"},"remote_model":"remoto"})
        ));
    }
}
