//! Heuristic privacy filter for the local indexes.
//!
//! It lowers the chance that credentials reach the SQLite index or the
//! embedding provider. It is not a guarantee: a secret in an unknown format, or
//! split across lines, can still be indexed. The user can review these criteria
//! in the index tools and exclude names of their own.
use serde_json::{json, Value};

/// Bumped whenever the rules become stricter. Text and semantic indexes written
/// under an older filter are purged before they can be searched again.
pub(super) const FILTER_VERSION: i32 = 2;

/// Whole names (files or folders) that are never read.
const NAMES: &[&str] = &[
    "authorized_keys",
    "known_hosts",
    "node_modules",
    "target",
    "kubeconfig",
    "htpasswd",
    "shadow",
];
/// Name fragments that exclude a file or a whole folder.
const NAME_PARTS: &[&str] = &[
    "credential",
    "secret",
    "password",
    "passwd",
    "token",
    "apikey",
    "api_key",
    "api-key",
    "private_key",
    "privatekey",
    "keystore",
    "keychain",
    "vault",
    "wallet",
    "tfstate",
    "tfvars",
    "service-account",
    "service_account",
    "serviceaccount",
];
const NAME_PREFIXES: &[&str] = &["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519", "id_xmss"];
/// Key material and password stores. They are also outside the readable
/// families, so this list documents them and protects renamed copies.
const EXTENSIONS: &[&str] = &[
    "env", "pem", "key", "p8", "p12", "pfx", "jks", "kdbx", "kdb", "ppk", "gpg", "pgp", "age",
    "ovpn", "keytab", "psafe3", "1pif", "opvault",
];

/// Whether a file or folder name must stay out of every index. Hidden names
/// (`.env`, `.ssh`, `.git`, `.netrc`, `.pgpass`, `.npmrc`…) are always excluded.
pub(super) fn sensitive_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with('.')
        || NAMES.contains(&lower.as_str())
        || NAME_PARTS.iter().any(|part| lower.contains(part))
        || NAME_PREFIXES.iter().any(|prefix| lower.starts_with(prefix))
        || lower
            .rsplit_once('.')
            .is_some_and(|(_, ext)| EXTENSIONS.contains(&ext))
}

/// Whether extracted text looks like it contains a credential.
pub(super) fn sensitive_text(text: &str) -> bool {
    text.lines().any(|line| sensitive_line(line.trim()))
}

/// Criteria shown to the user next to the index tools.
pub(crate) fn criteria() -> Value {
    json!({
        "version": FILTER_VERSION,
        "guarantee": "La detección es heurística: reduce el riesgo, pero no garantiza que un documento indexado no contenga secretos. Excluye las carpetas que no quieras indexar.",
        "hidden": "Archivos y carpetas ocultos (.env, .ssh, .git, .netrc, .pgpass, .npmrc…)",
        "names": NAMES,
        "nameParts": NAME_PARTS,
        "namePrefixes": NAME_PREFIXES,
        "extensions": EXTENSIONS,
        "content": [
            "Claves privadas PEM, OpenSSH, PGP y PuTTY",
            "Asignaciones de contraseñas, tokens, secretos y claves de API en variables de entorno, shell, Docker, JSON, YAML, TOML, INI y código",
            "Cabeceras Authorization, Proxy-Authorization y X-API-Key",
            "Direcciones con usuario y contraseña (postgres://, mysql://, mongodb://, https://…)",
            "Cadenas de conexión con Password o AccountKey",
            "Opciones de línea de órdenes con contraseña (--password, curl -u, mysql -p, sshpass -p)",
            "Tokens con formato conocido (GitHub, GitLab, Slack, AWS, Google, OpenAI, Anthropic, npm, Hugging Face, JWT)",
            "Exportaciones de gestores de contraseñas, .netrc y hashes de contraseñas",
        ],
        "action": "Un archivo que coincide se omite completo: no se guarda en SQLite ni se envía al proveedor de embeddings.",
    })
}

fn sensitive_line(line: &str) -> bool {
    !line.is_empty()
        && (private_key(line)
            || known_token(line)
            || authorization(line)
            || credential_url(line)
            || password_hash(line)
            || export_header(line)
            || command_option(line)
            || line
                .split([';', '&', '?', ',', '{', '}'])
                .any(|segment| assignment(segment.trim())))
}

fn private_key(line: &str) -> bool {
    (line.contains("-----BEGIN") && line.contains("PRIVATE KEY"))
        || line.starts_with("PuTTY-User-Key-File-")
}

fn known_token(line: &str) -> bool {
    if line.contains("hooks.slack.com/services/T") || line.contains("discord.com/api/webhooks/") {
        return true;
    }
    line.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')))
        .any(|word| {
            let len = word.len();
            let tail = |prefix: &str| word.strip_prefix(prefix).unwrap_or("");
            let alnum = |s: &str| s.chars().all(|c| c.is_ascii_alphanumeric());
            (["ghp_", "gho_", "ghu_", "ghs_", "ghr_"]
                .iter()
                .any(|p| word.starts_with(p))
                && len >= 36)
                || (word.starts_with("github_pat_") && len >= 40)
                || (word.starts_with("glpat-") && len >= 20)
                || (["xoxa-", "xoxb-", "xoxp-", "xoxr-", "xoxs-"]
                    .iter()
                    .any(|p| word.starts_with(p))
                    && len >= 15)
                || ((word.starts_with("AKIA") || word.starts_with("ASIA"))
                    && len == 20
                    && word
                        .chars()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()))
                || (word.starts_with("AIza") && len >= 39)
                || (word.starts_with("sk-") && len >= 32)
                || ((word.starts_with("sk_live_") || word.starts_with("rk_live_")) && len >= 24)
                || (word.starts_with("npm_") && len >= 40 && alnum(tail("npm_")))
                || (word.starts_with("hf_") && len >= 37 && alnum(tail("hf_")))
                || (word.starts_with("SG.") && len >= 60)
                || (word.starts_with("eyJ") && len >= 40 && word.matches('.').count() == 2)
        })
}

/// A literal secret value, not a reference, placeholder or expression.
fn literal(value: &str) -> Option<&str> {
    let value = value
        .trim()
        .trim_start_matches(['>', '='])
        .trim()
        .trim_end_matches([',', ';', ')'])
        .trim();
    let inner = match value.chars().next()? {
        quote @ ('"' | '\'' | '`') => {
            let rest = &value[1..];
            rest.find(quote).map_or(rest, |end| &rest[..end])
        }
        _ if value.contains(|c: char| c.is_whitespace() || "()[]{}<>".contains(c)) => return None,
        _ => value,
    };
    let lower = inner.to_ascii_lowercase();
    let first = inner.chars().next()?;
    (inner.chars().count() >= 4
        && !inner.chars().all(|c| c.is_ascii_digit())
        && !inner.chars().all(|c| c == first)
        && !matches!(first, '$' | '<' | '*' | '&')
        && !inner.starts_with("{{")
        && !inner.starts_with("%(")
        && !matches!(
            lower.as_str(),
            "true" | "false" | "null" | "none" | "nil" | "undefined" | "yes" | "no"
        ))
    .then_some(inner)
}

fn tokens(key: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut previous_lower = false;
    for c in key.chars() {
        if !c.is_ascii_alphanumeric() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            previous_lower = false;
            continue;
        }
        if c.is_ascii_uppercase() && previous_lower && !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
        previous_lower = c.is_ascii_lowercase() || c.is_ascii_digit();
        current.push(c.to_ascii_lowercase());
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

fn sensitive_key(key: &str) -> bool {
    let words = tokens(key);
    if words.is_empty() || key == "PWD" || key.eq_ignore_ascii_case("pwd") {
        return false;
    }
    if words.len() == 1 && words[0] == "auth" {
        return true;
    }
    const WORDS: &[&str] = &[
        "password",
        "passwords",
        "passwd",
        "passphrase",
        "pass",
        "pwd",
        "secret",
        "secrets",
        "token",
        "apikey",
        "credential",
        "credentials",
        "pgpassword",
        "authorization",
        "privatekey",
        "accesskey",
        "secretkey",
        "sessionkey",
    ];
    const PAIRS: &[(&str, &str)] = &[
        ("api", "key"),
        ("access", "key"),
        ("secret", "key"),
        ("private", "key"),
        ("client", "key"),
        ("session", "key"),
        ("signing", "key"),
        ("encryption", "key"),
        ("master", "key"),
        ("account", "key"),
        ("app", "key"),
        ("connection", "string"),
    ];
    words.iter().any(|w| WORDS.contains(&w.as_str()))
        || words
            .windows(2)
            .any(|pair| PAIRS.contains(&(pair[0].as_str(), pair[1].as_str())))
}

fn assignment(segment: &str) -> bool {
    let mut line = segment.trim_start_matches("- ").trim();
    for prefix in [
        "export ",
        "set ",
        "setx ",
        "ENV ",
        "ARG ",
        "local ",
        "readonly ",
        "declare ",
        "var ",
        "let ",
        "const ",
    ] {
        if let Some(rest) = line.strip_prefix(prefix) {
            line = rest.trim_start();
        }
    }
    let separator = line.find(['=', ':']);
    let (key, value) = match separator {
        Some(at) => (&line[..at], &line[at + 1..]),
        // Dockerfile `ENV KEY value` and similar.
        None => match line.split_once(char::is_whitespace) {
            Some((key, value)) if segment.trim_start().starts_with("ENV ") => (key, value),
            _ => return false,
        },
    };
    let key = key
        .trim()
        .trim_matches(['"', '\'', '`', '[', ']'])
        .trim_start_matches('-')
        .trim_start_matches('$');
    let key = key.rsplit('.').next().unwrap_or(key);
    if key.is_empty()
        || key.len() > 64
        || !key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        || !sensitive_key(key)
    {
        return false;
    }
    literal(value).is_some()
}

fn authorization(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    ["authorization", "x-api-key", "x-auth-token"]
        .iter()
        .any(|header| {
            lower.match_indices(header).any(|(at, _)| {
                let rest = lower[at + header.len()..].trim_start_matches(['"', '\'']);
                let Some(rest) = rest.trim_start().strip_prefix(':') else {
                    return false;
                };
                let rest = rest.trim_start().trim_start_matches(['"', '\'']);
                let value = ["bearer ", "basic ", "token ", "digest "]
                    .iter()
                    .find_map(|scheme| rest.strip_prefix(scheme))
                    .unwrap_or(rest);
                let word = value
                    .split(|c: char| c.is_whitespace() || matches!(c, '"' | '\''))
                    .next()
                    .unwrap_or("");
                word.len() >= 8 && literal(word).is_some()
            })
        })
}

fn credential_url(line: &str) -> bool {
    line.match_indices("://").any(|(at, _)| {
        let authority = line[at + 3..]
            .split(|c: char| c.is_whitespace() || matches!(c, '/' | '?' | '#' | '"' | '\''))
            .next()
            .unwrap_or("");
        authority
            .rsplit_once('@')
            .and_then(|(userinfo, _)| userinfo.split_once(':'))
            .is_some_and(|(_, password)| {
                !password.is_empty()
                    && !password.starts_with(['$', '{', '<', '%', '*'])
                    && !password.chars().all(|c| c.is_ascii_digit())
            })
    })
}

fn password_hash(line: &str) -> bool {
    [
        "$1$", "$2a$", "$2b$", "$2y$", "$5$", "$6$", "$y$", "$argon2", "$apr1$",
    ]
    .iter()
    .any(|scheme| line.contains(&format!(":{scheme}")))
}

/// Header row of a password manager or browser export.
fn export_header(line: &str) -> bool {
    let fields: Vec<String> = line
        .split(',')
        .map(|f| f.trim().trim_matches('"').to_ascii_lowercase())
        .collect();
    fields.len() >= 3
        && fields
            .iter()
            .any(|f| f == "password" || f == "login_password")
        && fields.iter().any(|f| {
            matches!(
                f.as_str(),
                "username" | "login" | "login_username" | "url" | "email" | "login_uri"
            )
        })
}

fn command_option(line: &str) -> bool {
    let words: Vec<&str> = line.split_whitespace().collect();
    let lower = line.to_ascii_lowercase();
    let netrc = words.iter().any(|w| matches!(*w, "machine" | "login"));
    let secret = |option: &str| {
        let option = option.trim_matches(['"', '\'']).to_ascii_lowercase();
        matches!(
            option.as_str(),
            "--password"
                | "--passwd"
                | "--pass"
                | "--token"
                | "--api-key"
                | "--apikey"
                | "--secret"
                | "--client-secret"
                | "--access-key"
                | "--secret-key"
        ) || (option == "-p" && lower.contains("sshpass"))
            || (netrc && matches!(option.as_str(), "password" | "passwd"))
    };
    // `--password=valor`
    words.iter().any(|word| {
        word.starts_with("--")
            && word
                .split_once('=')
                .is_some_and(|(option, value)| secret(option) && literal(value).is_some())
    }) || words.windows(2).any(|pair| {
        let option = pair[0].trim_matches(['"', '\'']).to_ascii_lowercase();
        let value = pair[1];
        let secret_option = secret(&option);
        let user_password = matches!(option.as_str(), "-u" | "--user")
            && value
                .trim_matches(['"', '\''])
                .split_once(':')
                .is_some_and(|(user, password)| !user.is_empty() && literal(password).is_some());
        (secret_option && literal(value).is_some()) || user_password
    }) || (lower.contains("mysql")
        && words
            .iter()
            .any(|w| w.len() > 4 && w.starts_with("-p") && literal(&w[2..]).is_some()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRETS: &[&str] = &[
        "export API_KEY=abc123def",
        "DB_PASSWORD=hunter22",
        "password: hunter22",
        "\"password\": \"hunter22\",",
        "  POSTGRES_PASSWORD: hunter22",
        "token = \"ghp_0123456789abcdefghijklmnopqrstuvwxyz\"",
        "Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2lnbmF0dXJl",
        "curl -H \"Authorization: Bearer abcdef123456\" https://api.example.com",
        "-----BEGIN PGP PRIVATE KEY BLOCK-----",
        "-----BEGIN OPENSSH PRIVATE KEY-----",
        "\"private_key\": \"-----BEGIN PRIVATE KEY-----\\nMIIEvQIBADANBg\",",
        "DATABASE_URL=postgres://app:s3cr3t@db:5432/app",
        "uri = mongodb+srv://admin:pa55word@cluster0.example.net/test",
        "ENV AWS_SECRET_ACCESS_KEY wJalrXUtnFEMI/K7MDENG",
        "aws_access_key_id = AKIAIOSFODNN7EXAMPLE",
        "Server=db;Database=app;User Id=sa;Password=Pa55w0rd!;",
        "mysql -u root -pS3cret app",
        "sshpass -p 'S3cret' ssh admin@host",
        "machine example.com login user password S3cretPass",
        "name,url,username,password,note",
        "\"auth\": \"dXNlcjpwYXNzd29yZA==\"",
        "    client-key-data: LS0tLS1CRUdJTiBSU0EgUFJJVkFURSBLRVktLS0tLQ==",
        "$password = 'hunter22';",
        "'password' => 'hunter22',",
        "db = connect(host=\"db\", password=\"hunter22\")",
        "{\"user\":\"a\",\"password\":\"hunter22\"}",
        "SLACK=xoxb-123456789012-abcdefghijkl",
        "glpat-abcdefghijklmnopqrst",
        "key: sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789",
        "root:$6$saltsalt$hashhashhash:19000:0:99999:7:::",
        "apiKey: \"AIzaSyD-abcdefghijklmnopqrstuvwxyz12345\"",
        "curl -u admin:S3cretPass https://example.com",
        "PuTTY-User-Key-File-3: ssh-ed25519",
        "url = \"https://hooks.slack.com/services/T000/B000/XXXX\"",
        "app.secret_key = \"s3cr3t-value\"",
        "./deploy --password=S3cretPass",
        "deploy --token 0123456789abcdef",
        "spring.datasource.password=hunter22",
        "AccountName=demo;AccountKey=bWlzZWNyZXRvYmFzZTY0;EndpointSuffix=core.windows.net",
        "x-api-key: 9f8e7d6c5b4a3210",
    ];
    const ORDINARY: &[&str] = &[
        "let token = lexer.next();",
        "password = request.form['password']",
        "max_tokens: 4096",
        "password: ${DB_PASSWORD}",
        "token: \"{{ csrf_token() }}\"",
        "PWD=/home/user",
        "# Introduce tu contraseña en el formulario",
        "The password policy requires 12 characters.",
        "https://example.com/path?page=2",
        "git clone https://user@example.com/repo.git",
        "tokenizer: bert-base",
        "author: Jane Doe",
        "-----BEGIN PUBLIC KEY-----",
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIExample user@host",
        "if password == expected:",
        "mkdir -p build/out",
        "password_min_length: 12",
        "secret: true",
        "def check_password(password):",
        "\"passwordHint\": \"\"",
        "api_key: <your-api-key>",
        "password: \"****\"",
        "Content-Type: application/json",
        "pass_through: false",
        "ssh -p 2222 admin@host",
        "Authorization: Bearer ${TOKEN}",
        "postgres://localhost:5432/app",
    ];

    #[test]
    fn common_secret_formats_are_detected() {
        let missed: Vec<_> = SECRETS
            .iter()
            .filter(|line| !sensitive_text(line))
            .collect();
        assert!(missed.is_empty(), "no detectados: {missed:#?}");
    }

    #[test]
    fn ordinary_text_and_code_stay_indexable() {
        let flagged: Vec<_> = ORDINARY
            .iter()
            .filter(|line| sensitive_text(line))
            .collect();
        assert!(flagged.is_empty(), "falsos positivos: {flagged:#?}");
    }

    #[test]
    fn sensitive_names_cover_keys_stores_and_hidden_files() {
        for name in [
            ".env",
            ".env.production",
            ".netrc",
            ".pgpass",
            "id_ed25519",
            "server.pem",
            "tls.key",
            "Passwords.kdbx",
            "client.p12",
            "terraform.tfstate",
            "prod.tfvars",
            "credentials.json",
            "my-secrets.yaml",
            "service-account.json",
            "kubeconfig",
            "vault",
            "prod.env",
        ] {
            assert!(sensitive_name(name), "{name}");
        }
        for name in ["informe.md", "main.rs", "config.toml", "docker-compose.yml"] {
            assert!(!sensitive_name(name), "{name}");
        }
        assert_eq!(criteria()["version"], FILTER_VERSION);
    }
}
