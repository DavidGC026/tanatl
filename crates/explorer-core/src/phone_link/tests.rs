use super::*;
use std::cell::RefCell;

thread_local! {
    /// The disposable sshd of the test that runs in this thread.
    static PLACE: RefCell<Option<(u16, String)>> = const { RefCell::new(None) };
}
pub(super) fn adjust(place: &mut Place) {
    PLACE.with_borrow(|own| {
        if let Some((port, program)) = own {
            place.port = *port;
            place.program = program.clone();
            place.local = "127.0.0.1".into();
            place.addresses = vec!["192.0.2.7".into()];
        }
    });
}

const PRIVATE: &str = "-----BEGIN OPENSSH PRIVATE KEY-----
b3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAMwAAAAtzc2gtZW
QyNTUxOQAAACADoQe/884Qvh1w3RjnS8CZZ+TWMJulDV8d3IZkElUxuAAAAIgBAgMEAQID
BAAAAAtzc2gtZWQyNTUxOQAAACADoQe/884Qvh1w3RjnS8CZZ+TWMJulDV8d3IZkElUxuA
AAAEAAAQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHwOhB7/zzhC+HXDdGOdLwJln
5NYwm6UNXx3chmQSVTG4AAAAAAECAwQF
-----END OPENSSH PRIVATE KEY-----
";
/// The public half of the key above, whose secret is the bytes 0 to 31.
const PUBLIC: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAOhB7/zzhC+HXDdGOdLwJln5NYwm6UNXx3chmQSVTG4";

#[test]
fn the_secret_of_a_key_is_what_a_phone_can_use() {
    let expected: Vec<u8> = (0..32).collect();
    assert_eq!(seed(PRIVATE).unwrap().as_slice(), expected);
    assert!(seed("").is_none());
    assert!(seed(&PRIVATE.replace("b3BlbnNzaC1rZXkt", "b3BlbnNzaC1rZXku")).is_none());
}

#[test]
fn both_screens_calculate_the_same_digits() {
    let blob = STANDARD.decode(PUBLIC.split(' ').nth(1).unwrap()).unwrap();
    // The same example is in the tests of Android and iPhone.
    assert_eq!(code("ejemplo123", &blob), "906493");
    assert_ne!(code("ejemplo124", &blob), code("ejemplo123", &blob));
}

#[test]
fn a_request_is_only_a_name_and_an_ed25519_key() {
    let read = |name: Value, key: &str| Phone::read("x", &json!({"v":1,"name":name,"key":key}));
    let phone = read(json!("Mi  Xiaomi\n14\u{202e} «ñ»\"$(id)"), PUBLIC).unwrap();
    assert_eq!(phone.name, "Mi Xiaomi 14 ñ(id)");
    assert_eq!(phone.key, PUBLIC);
    assert_eq!(read(json!("\u{200b}"), PUBLIC).unwrap().name, "Celular");
    assert!(read(Value::Null, PUBLIC).is_none());
    for bad in [
        "",
        "ssh-ed25519",
        "ssh-ed25519 AAAA",
        &PUBLIC.replace("ssh-ed25519", "ssh-rsa"),
        &format!("{PUBLIC} comentario"),
        &format!("{PUBLIC}\nssh-ed25519 AAAA"),
        &format!("command=\"x\" {PUBLIC}"),
        // One byte less.
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAHwOhB7/zzhC+HXDdGOdLwJln5NYwm6UNXx3chmQSVTE=",
    ] {
        assert!(read(json!("x"), bad).is_none(), "{bad}");
    }
    assert!(Phone::read("x", &json!({"v":2,"name":"x","key":PUBLIC})).is_none());
}

#[test]
fn other_lines_and_permissions_stay_as_they_are() {
    let dir = tempfile::tempdir().unwrap();
    let file = KeysFile::new(dir.path());
    let path = dir.path().join(".ssh/authorized_keys");
    // Nothing to do creates nothing.
    file.change(|lines| lines.retain(|_| false)).unwrap();
    assert!(!dir.path().join(".ssh").exists());
    file.change(|lines| lines.push("uno".into())).unwrap();
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode(path.parent().unwrap()), mode(&path)), (0o700, 0o600));

    // A shared folder of settings can be behind a link. Comments, blanks, carriage
    // returns and a last line without an end are not ours to correct.
    let real = dir.path().join("mis-llaves");
    let own = "# mías\r\n\n  ssh-rsa AAAA yo@casa  \nssh-ed25519 BBBB tanatl-otra";
    fs::write(&real, own).unwrap();
    fs::set_permissions(&real, fs::Permissions::from_mode(0o644)).unwrap();
    fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(&real, &path).unwrap();
    file.change(|lines| lines.push("tuyo".into())).unwrap();
    assert_eq!(fs::read_to_string(&real).unwrap(), format!("{own}\ntuyo\n"));
    assert!(fs::symlink_metadata(&path).unwrap().is_symlink());
    assert_eq!(mode(&real), 0o644);
    file.change(|lines| lines.retain(|line| line != "tuyo"))
        .unwrap();
    assert_eq!(fs::read_to_string(&real).unwrap(), format!("{own}\n"));

    fs::write(&real, b"ssh-rsa \xff\xfe").unwrap();
    assert!(file.change(|lines| lines.push("x".into())).is_err());
    assert_eq!(fs::read(&real).unwrap(), b"ssh-rsa \xff\xfe");
}

#[test]
fn only_the_lines_of_tanatl_are_phones() {
    let line = format!("{PUBLIC} tanatl:2026-12-24:Mi_Xiaomi_14");
    let phone = phone_line(&line).unwrap();
    assert_eq!(
        (&phone["name"], &phone["added"], &phone["key"]),
        (&json!("Mi Xiaomi 14"), &json!("2026-12-24"), &json!(PUBLIC))
    );
    assert!(has_key(&line, PUBLIC));
    for other in [
        PUBLIC.to_owned(),
        format!("{PUBLIC} yo@casa"),
        format!("restrict {line}"),
        format!("{PUBLIC} {TEMPORARY}abc"),
        format!("# {line}"),
    ] {
        assert!(phone_line(&other).is_none(), "{other}");
        assert!(!has_key(&other, PUBLIC));
    }
}

struct Daemon(std::process::Child);
impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A computer of its own: home, runtime folder and sshd are temporary.
struct Lab {
    dir: tempfile::TempDir,
    core: Arc<ExplorerCore>,
    port: u16,
    _daemon: Daemon,
}
const LAB: &str = "phone_link::tests::a_phone_enters_only_after_the_user_accepts";

impl Lab {
    /// The runtime folder is a variable of the process, so each run has its own process.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        let home = base.join("home");
        fs::create_dir_all(home.join(".ssh")).unwrap();
        fs::set_permissions(home.join(".ssh"), fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(home.join(".ssh/authorized_keys"), "# personal\n").unwrap();
        assert!(Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-f"])
            .arg(base.join("host"))
            .status()
            .unwrap()
            .success());
        // What the installed program does with `--link-phone`.
        let program = base.join("tanatl");
        fs::write(
            &program,
            format!(
                "#!/bin/sh\necho ruido del inicio de sesión\nTANATL_RELAY=\"$2\" exec '{}' --exact {LAB} --nocapture\n",
                std::env::current_exe().unwrap().display()
            ),
        )
        .unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let config = base.join("sshd_config");
        fs::write(
            &config,
            format!(
                "ListenAddress 127.0.0.1\nPort {port}\nHostKey {0}/host\nPidFile none\nAuthorizedKeysFile {0}/home/.ssh/authorized_keys\nStrictModes no\nUsePAM no\nPerSourcePenalties no\nPasswordAuthentication no\nPermitRootLogin yes\nSetEnv XDG_RUNTIME_DIR={1}\n",
                base.display(),
                std::env::var("XDG_RUNTIME_DIR").unwrap(),
            ),
        )
        .unwrap();
        if rustix::process::getuid().is_root() {
            fs::create_dir_all("/run/sshd").unwrap();
        }
        let daemon = Daemon(
            Command::new("/usr/sbin/sshd")
                .args(["-D", "-e", "-f"])
                .arg(&config)
                .stdout(Stdio::null())
                .stderr(fs::File::create(base.join("sshd.log")).unwrap())
                .spawn()
                .unwrap(),
        );
        let end = Instant::now() + Duration::from_secs(10);
        while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
            assert!(Instant::now() < end, "sshd");
            thread::sleep(Duration::from_millis(30));
        }
        PLACE.set(Some((port, program.to_string_lossy().into())));
        let core = ExplorerCore::with_dirs(home, base.join("config"), base.join("cache")).unwrap();
        Self {
            dir,
            core: Arc::new(core),
            port,
            _daemon: daemon,
        }
    }

    fn call(&self, method: &str, args: Value) -> Result<Value, String> {
        self.core.call(method, args)
    }

    fn authorized(&self) -> String {
        fs::read_to_string(self.dir.path().join("home/.ssh/authorized_keys")).unwrap()
    }

    fn start(&self) -> (String, Value) {
        let started = self.call("phoneStart", json!([])).unwrap();
        let text = started["text"].as_str().unwrap();
        let shown = serde_json::from_str(text.strip_prefix("tanatl-pc:").unwrap()).unwrap();
        (started["id"].as_str().unwrap().into(), shown)
    }

    /// Enters with a private key and runs what the server allows.
    fn enter(&self, private: &str, order: &str) -> std::process::Child {
        let folder = tempfile::tempdir_in(self.dir.path()).unwrap().keep();
        let key = folder.join("llave");
        fs::write(&key, private).unwrap();
        fs::set_permissions(&key, fs::Permissions::from_mode(0o600)).unwrap();
        Command::new("ssh")
            .args(["-F", "/dev/null", "-T", "-p", &self.port.to_string(), "-i"])
            .arg(key)
            .args(["-o", "IdentitiesOnly=yes", "-o", "IdentityAgent=none"])
            .args(["-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=no"])
            .args(["-o", "UserKnownHostsFile=/dev/null", "-o", "LogLevel=ERROR"])
            .args(["127.0.0.1", order])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    }

    /// A phone that asks to enter with the secret of the code.
    fn ask(&self, shown: &Value, key: &str) -> std::process::Child {
        let seed = URL_SAFE_NO_PAD
            .decode(shown["key"].as_str().unwrap())
            .unwrap();
        let mut phone = self.enter(&private_key(&seed), "lo que sea");
        let request = json!({"v":1,"name":"Xiaomi 14","key":key});
        let input = phone.stdin.as_mut().unwrap();
        input.write_all(format!("{request}\n").as_bytes()).unwrap();
        input.flush().unwrap();
        phone
    }

    fn until(&self, id: &str, wanted: &str) -> Value {
        let mut version = json!(0);
        loop {
            let now = self.call("phoneWait", json!([id, version])).unwrap();
            if now["state"] == wanted {
                return now;
            }
            version = now["version"].clone();
        }
    }
}

/// OpenSSH text of the key with these 32 secret bytes.
fn private_key(seed: &[u8]) -> String {
    let der = [&hex("302e020100300506032b657004220420")[..], seed].concat();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("k");
    fs::write(
        &path,
        format!(
            "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
            STANDARD.encode(der)
        ),
    )
    .unwrap();
    // ssh cannot read an Ed25519 key in this format, but it can derive the public half
    // through openssl. The body of an OpenSSH key is then put together here.
    let der = Command::new("openssl")
        .args(["pkey", "-pubout", "-outform", "DER", "-in"])
        .arg(&path)
        .output()
        .unwrap()
        .stdout;
    let public = &der[der.len() - 32..];
    let field = |value: &[u8]| [&(value.len() as u32).to_be_bytes()[..], value].concat();
    let blob = [field(b"ssh-ed25519"), field(public)].concat();
    let mut secret = [
        vec![1, 2, 3, 4, 1, 2, 3, 4],
        blob.clone(),
        field(&[seed, public].concat()),
        field(b""),
    ]
    .concat();
    for n in 1.. {
        if secret.len() % 8 == 0 {
            break;
        }
        secret.push(n);
    }
    let body = [
        b"openssh-key-v1\0".to_vec(),
        field(b"none"),
        field(b"none"),
        field(b""),
        vec![0, 0, 0, 1],
        field(&blob),
        field(&secret),
    ]
    .concat();
    format!(
        "-----BEGIN OPENSSH PRIVATE KEY-----\n{}\n-----END OPENSSH PRIVATE KEY-----\n",
        STANDARD.encode(body)
    )
}
fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect()
}
fn said(phone: std::process::Child) -> String {
    String::from_utf8(phone.wait_with_output().unwrap().stdout).unwrap()
}

#[test]
fn a_phone_enters_only_after_the_user_accepts() {
    if let Ok(id) = std::env::var("TANATL_RELAY") {
        let _ = relay(&id);
        std::process::exit(0);
    }
    if !crate::test_support::tools(
        LAB,
        &[
            "/usr/sbin/sshd",
            "ssh",
            "ssh-keygen",
            "ssh-keyscan",
            "openssl",
        ],
    ) {
        return;
    }
    if std::env::var_os("TANATL_LAB_CHILD").is_none() {
        let runtime = tempfile::tempdir().unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", LAB, "--nocapture"])
            .env("TANATL_LAB_CHILD", "1")
            .env("XDG_RUNTIME_DIR", runtime.path())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let lab = Lab::new();
    let own: Vec<u8> = (0..32).collect();
    let own = private_key(&own);

    // The code on the screen.
    let (id, shown) = lab.start();
    assert_eq!(shown["at"], json!(["192.0.2.7"]));
    assert_eq!(shown["port"], lab.port);
    let host = fs::read_to_string(lab.dir.path().join("host.pub")).unwrap();
    assert_eq!(
        shown["host"],
        json!(fingerprints(&[host[..].trim_end().to_owned()]))
    );
    let line = lab.authorized();
    assert!(
        line.starts_with("# personal\nrestrict,command=\""),
        "{line}"
    );
    assert!(line.contains("expiry-time=\"20"), "{line}");
    let folder = place::private_path();
    let left: Vec<_> = fs::read_dir(&folder).unwrap().flatten().collect();
    assert_eq!(left.len(), 1, "The private key does not stay: {left:?}");

    // A phone that leaves before the answer does not spend the code.
    let mut phone = lab.ask(&shown, PUBLIC);
    let asking = lab.until(&id, "asking");
    assert_eq!(asking["name"], "Xiaomi 14");
    // Someone else with a photo of the code waits outside.
    assert!(said(lab.ask(&shown, PUBLIC)).contains("\"state\":\"busy\""));
    phone.kill().unwrap();
    phone.wait().unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    while !matches!(find(&lab.core, &[json!(id)]).unwrap().now(), Now::Waiting) {
        assert!(Instant::now() < end, "the phone left");
        thread::sleep(Duration::from_millis(50));
    }
    assert!(lab
        .call("phoneAnswer", json!([id, "000000", true]))
        .is_err());

    // Accepted: the temporary key goes away and the real one enters.
    let phone = lab.ask(&shown, PUBLIC);
    let end = Instant::now() + Duration::from_secs(10);
    while !matches!(find(&lab.core, &[json!(id)]).unwrap().now(), Now::Asking(_)) {
        assert!(Instant::now() < end, "the phone asks again");
        thread::sleep(Duration::from_millis(50));
    }
    assert!(lab
        .call("phoneAnswer", json!([id, "000000", true]))
        .is_err());
    assert_eq!(lab.authorized(), line, "Nothing changes before the answer");
    let blob = STANDARD.decode(PUBLIC.split(' ').nth(1).unwrap()).unwrap();
    lab.call("phoneAnswer", json!([id, code(&id, &blob), true]))
        .unwrap();
    let text = said(phone);
    assert!(
        text.contains(MARK) && text.contains("\"state\":\"accepted\""),
        "{text}"
    );
    let after = lab.authorized();
    assert!(
        after.starts_with(&format!("# personal\n{PUBLIC} tanatl:20")),
        "{after}"
    );
    assert!(after.ends_with(":Xiaomi_14\n") && after.lines().count() == 2);
    assert!(
        !said(lab.ask(&shown, PUBLIC)).contains("state"),
        "The code works once"
    );
    assert!(said(lab.enter(&own, "echo dentro")).contains("dentro"));

    // Taking the access back.
    let status = lab.call("phoneStatus", json!([])).unwrap();
    assert_eq!(status["phones"][0]["name"], "Xiaomi 14");
    assert_eq!(status["ssh"], true);
    lab.call("phoneRemove", json!([PUBLIC])).unwrap();
    assert_eq!(lab.authorized(), "# personal\n");
    assert!(!said(lab.enter(&own, "echo dentro")).contains("dentro"));

    // Rejected, cancelled, replaced and left behind.
    let (id, shown) = lab.start();
    let phone = lab.ask(&shown, PUBLIC);
    let asking = lab.until(&id, "asking");
    lab.call("phoneAnswer", json!([id, asking["code"], false]))
        .unwrap();
    assert!(said(phone).contains("\"state\":\"rejected\""));
    assert_eq!(lab.authorized(), "# personal\n");
    let (first, shown) = lab.start();
    let (second, _) = lab.start();
    assert!(lab.call("phoneWait", json!([first, 0])).is_err());
    assert!(!said(lab.ask(&shown, PUBLIC)).contains("waiting"));
    assert_eq!(lab.authorized().lines().count(), 2);
    lab.call("phoneCancel", json!([second])).unwrap();
    assert_eq!(lab.authorized(), "# personal\n");
    lab.start();
    stop(&lab.core);
    assert_eq!(lab.authorized(), "# personal\n");
    fs::write(
        lab.dir.path().join("home/.ssh/authorized_keys"),
        format!("restrict {PUBLIC} {TEMPORARY}viejo\n# personal\n"),
    )
    .unwrap();
    // Dropping a listener leaves its file behind, as a sudden end does.
    let stale = place::private_path().join(format!("{}.sock", random_id().unwrap()));
    let live = place::private_path().join(format!("{}.sock", random_id().unwrap()));
    drop(UnixListener::bind(&stale).unwrap());
    let listening = UnixListener::bind(&live).unwrap();
    sweep(&lab.core);
    assert_eq!(lab.authorized(), "# personal\n");
    assert!(!stale.exists() && live.exists());
    drop(listening);
    fs::remove_file(live).unwrap();

    // sshd itself refuses a code that expired, even if Tanatl is no longer there.
    for (minutes, enters) in [(-1, false), (5, true)] {
        let until = chrono::Utc::now() + chrono::Duration::minutes(minutes);
        fs::write(
            lab.dir.path().join("home/.ssh/authorized_keys"),
            format!(
                "restrict,command=\"echo dentro\",expiry-time=\"{}\" {PUBLIC}\n",
                until.format("%Y%m%d%H%M%SZ")
            ),
        )
        .unwrap();
        let text = said(lab.enter(&own, "otra orden"));
        assert_eq!(text.contains("dentro"), enters, "{minutes}: {text}");
    }
}
