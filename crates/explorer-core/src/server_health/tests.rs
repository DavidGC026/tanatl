use super::*;
use std::{fs, os::unix::fs::PermissionsExt, process::Stdio};

const SAMPLE: &str = "motd ruidoso del perfil
@@tanatl:host
web01
@@tanatl:kernel
Linux 6.8.0-49-generic
@@tanatl:os
NAME=\"Ubuntu\"
PRETTY_NAME=\"Ubuntu 24.04.1 LTS\"
@@tanatl:dsm
@@tanatl:cpu
cpu  100 0 100 800 0 0 0 0 0 0
cpu  150 0 125 925 0 0 0 0 0 0
@@tanatl:cpus
4
@@tanatl:uptime
93784.52 300000.00
@@tanatl:load
0.52 0.40 0.31 1/300 4242
@@tanatl:memory
MemTotal:        8000000 kB
MemFree:          500000 kB
MemAvailable:    6000000 kB
SwapTotal:             0 kB
SwapFree:              0 kB
@@tanatl:disks
Filesystem     1024-blocks      Used Available Capacity Mounted on
tmpfs               812345      1234    811111       1% /run
/dev/sda2         98831908  88831908   5000000      95% /var/lib
/dev/sda2         98831908  88831908   5000000      95% /
/dev/loop3           65536     65536         0     100% /snap/core/1
/dev/sda1           523248      6220    517028       2% /boot/efi
Disco USB 1        1000000    250000    750000      25% /mnt/copia de seguridad
overlay           98831908  88831908   5000000      95% /var/lib/docker/overlay2/x/merged
/dev/sdb1          1000000    100000    900000      10% /development
/dev/sr0           1000000   1000000         0     100% /mnt/iso de prueba
@@tanatl:readonly
/sys/fs/cgroup
/mnt/iso\\040de\\040prueba
@@tanatl:raid
@@tanatl:pools
tank\tDEGRADED
@@tanatl:units
#systemd
nginx.service loaded failed failed A high performance web server
@@tanatl:containers
#docker
db|running|Up 3 days (healthy)|postgres:16
cola|restarting|Restarting (1) 5 seconds ago|redis|raro
@@tanatl:reboot
yes
@@tanatl:end
";

#[test]
fn report_reads_a_linux_server_and_ignores_shell_noise() {
    let r = report(SAMPLE);
    assert_eq!(r["hostname"], "web01");
    assert_eq!(r["os"], "Ubuntu 24.04.1 LTS");
    assert_eq!(r["cpu"], 37.5);
    assert_eq!(r["uptime"], 93784);
    assert_eq!(r["memory"]["used"], 2_000_000u64 * 1024);
    assert!(r["swap"].is_null(), "No swap is not 0 of 0");
    let mounts: Vec<_> = r["disks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| (d["mount"].as_str().unwrap(), d["percent"].as_u64().unwrap()))
        .collect();
    assert_eq!(
        mounts,
        [
            ("/", 95),
            ("/development", 10),
            ("/mnt/copia de seguridad", 25),
            ("/mnt/iso de prueba", 100)
        ]
    );
    let readonly = |i: usize| r["disks"][i]["readOnly"].as_bool().unwrap();
    assert!(readonly(3) && !readonly(0) && !readonly(2));
    assert_eq!(r["pools"][0]["health"], "DEGRADED");
    assert_eq!(r["units"][0]["name"], "nginx.service");
    assert_eq!(
        r["units"][0]["description"],
        "A high performance web server"
    );
    assert_eq!(r["containers"]["items"][1]["state"], "restarting");
    assert_eq!(r["containers"]["items"][1]["image"], "redis|raro");
    assert_eq!((&r["reboot"], &r["partial"]), (&json!(true), &json!(false)));
}

#[test]
fn missing_tools_are_unavailable_instead_of_healthy() {
    let r = report("@@tanatl:host\nnas\n@@tanatl:containers\n!docker\n");
    for field in ["cpu", "memory", "units", "uptime", "os"] {
        assert!(r[field].is_null(), "{field}");
    }
    assert_eq!(r["containers"]["denied"], true);
    assert_eq!(r["partial"], true);
}

#[test]
fn arrays_distinguish_failures_from_the_system_mirrors_of_a_nas() {
    let text = "Personalities : [raid1] [raid5]
md2 : active raid5 sda3[0] sdb3[1]
      7804376064 blocks super 1.2 level 5, 64k chunk, algorithm 2 [3/2] [UU_]
md3 : active raid1 sdc1[2] sdd1[0]
      976630464 blocks super 1.2 [2/1] [U_]
      [==>..................]  recovery = 12.6% (123/976) finish=82.1min speed=100K/sec
md4 : active raid1 sde1[0] sdf1[1]
      976630464 blocks super 1.2 [2/2] [UU]
      [==>..................]  resync = 40.0% (1/9) finish=8min speed=100K/sec
md0 : active raid1 sda1[0] sdb1[1]
      2490176 blocks [12/2] [UU__________]
unused devices: <none>";
    let lines: Vec<&str> = text.lines().collect();
    let states: Vec<_> = arrays(&lines)
        .iter()
        .map(|a| {
            format!(
                "{} {}",
                a["name"].as_str().unwrap(),
                a["state"].as_str().unwrap()
            )
        })
        .collect();
    assert_eq!(states, ["md2 degraded", "md3 recovering", "md4 checking"]);
    assert_eq!(arrays(&lines)[1]["progress"], "12.6%");
}

#[test]
fn names_never_become_shell_code() {
    for name in [
        "", "-rf", "a b", "a;id", "$(id)", "`id`", "a'b", "a\\x2d", "../x", "a\nb", "a\"b", "a|b",
        "ñ",
    ] {
        assert!(
            Target::parse(&[json!("id"), json!("unit"), json!(name)]).is_err(),
            "{name:?}"
        );
    }
    assert!(Target::parse(&[json!("id"), json!("sh"), json!("nginx")]).is_err());
    for name in ["nginx.service", "getty@tty1.service", "app_db-1"] {
        let target = Target::parse(&[json!("id"), json!("docker"), json!(name)]).unwrap();
        for script in [target.log(), target.restart()] {
            assert!(script.contains(name) && !script.contains(['\'', '\\']));
        }
    }
    assert!(!PROBE.contains(['\'', '\\']));
}

#[test]
fn restart_reports_the_server_answer() {
    assert_eq!(restarted("@@tanatl:0\n")["ok"], 1);
    let denied = restarted("@@tanatl:1\nsudo: a password is required\n");
    assert!(denied["error"].as_str().unwrap().contains("terminal"));
    let failed = restarted("@@tanatl:1\nUnit x.service not found.\n");
    assert!(failed["error"].as_str().unwrap().contains("not found"));
}

#[test]
fn only_connected_network_folders_report_space() {
    let dir = tempfile::tempdir().unwrap();
    let core = ExplorerCore::with_dirs(
        dir.path().join("home"),
        dir.path().join("config"),
        dir.path().join("cache"),
    )
    .unwrap();
    assert!(mount_space(&core, "/").is_err());
    let (total, used, free) = exec::space(dir.path()).unwrap();
    assert!(total > 0 && used <= total && free <= total);
}

struct Daemon(std::process::Child);
impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A disposable sshd for the current user, with fake tools first in its PATH.
#[test]
fn a_saved_server_answers_over_a_real_ssh_session() {
    let sshd = Path::new("/usr/sbin/sshd");
    if !crate::test_support::tools(
        "a_saved_server_answers_over_a_real_ssh_session",
        &["/usr/sbin/sshd", "ssh", "ssh-keygen", "ssh-keyscan"],
    ) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let home = base.join("home");
    fs::create_dir_all(home.join(".ssh")).unwrap();
    fs::set_permissions(home.join(".ssh"), fs::Permissions::from_mode(0o700)).unwrap();
    for key in [base.join("host"), home.join(".ssh/id_ed25519")] {
        assert!(std::process::Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-f"])
            .arg(key)
            .status()
            .unwrap()
            .success());
    }
    fs::copy(home.join(".ssh/id_ed25519.pub"), base.join("authorized")).unwrap();
    let tools = base.join("tools");
    fs::create_dir(&tools).unwrap();
    let tool = |name: &str, body: &str| {
        let path = tools.join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    };
    tool(
        "docker",
        "case $1 in ps) echo \"api|running|Up 2 hours|app:1\";; logs) echo \"línea de $4\"; echo aviso >&2;; restart) echo \"No such container: $2\" >&2; exit 1;; esac",
    );
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let config = base.join("sshd_config");
    fs::write(
        &config,
        format!(
            "ListenAddress 127.0.0.1\nPort {port}\nHostKey {0}/host\nPidFile none\nAuthorizedKeysFile {0}/authorized\nStrictModes no\nUsePAM no\nPasswordAuthentication no\nPermitRootLogin yes\nSetEnv PATH={0}/tools:/usr/bin:/bin\n",
            base.display()
        ),
    )
    .unwrap();
    // The privilege separation folder is missing on machines that never ran sshd.
    if rustix::process::getuid().is_root() {
        fs::create_dir_all("/run/sshd").unwrap();
    }
    let _daemon = Daemon(
        std::process::Command::new(sshd)
            .args(["-D", "-e", "-f"])
            .arg(&config)
            .stdout(Stdio::null())
            .stderr(fs::File::create(base.join("sshd.log")).unwrap())
            .spawn()
            .unwrap(),
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(
            std::time::Instant::now() < deadline,
            "{}",
            fs::read_to_string(base.join("sshd.log")).unwrap()
        );
        std::thread::sleep(Duration::from_millis(30));
    }
    let core =
        ExplorerCore::with_dirs(home.clone(), base.join("config"), base.join("cache")).unwrap();
    let user = std::process::Command::new("id")
        .arg("-un")
        .output()
        .unwrap();
    let user = String::from_utf8(user.stdout).unwrap().trim().to_owned();
    let saved = core
        .call(
            "netServerSave",
            json!([{"type":"sshfs","host":"127.0.0.1","port":port,"user":user,"name":"Prueba"}]),
        )
        .unwrap();
    let id = saved["server"]["id"].as_str().unwrap();

    // An unknown host is never trusted by a health check.
    let unknown = core.call("serverHealth", json!([id])).unwrap();
    assert_eq!(unknown["code"], "hostkey", "{unknown}");
    assert_eq!(
        core.call("serverTerminal", json!([id])).unwrap()["code"],
        "hostkey"
    );
    let trusted = core
        .call(
            "netTrustHost",
            json!([{"type":"sshfs","host":"127.0.0.1","port":port,"user":user,"trustToken":unknown["trustToken"]}]),
        )
        .unwrap();
    assert_eq!(trusted["ok"], 1);

    let health = core
        .call("serverHealth", json!([id, {"quiet":true}]))
        .unwrap();
    assert_eq!(health["ok"], 1, "{health}");
    assert_eq!(health["partial"], false);
    assert!(health["memory"]["total"].as_u64().unwrap() > 0);
    assert!(health["cpu"]
        .as_f64()
        .is_some_and(|n| (0.0..=100.0).contains(&n)));
    assert_eq!(health["containers"]["items"][0]["name"], "api");

    let log = core
        .call("serverLog", json!([id, "docker", "api"]))
        .unwrap();
    let text = log["log"].as_str().unwrap();
    assert!(
        text.contains("línea de api") && text.contains("aviso"),
        "{log}"
    );
    let restart = core
        .call("serverRestart", json!([id, "docker", "api"]))
        .unwrap();
    assert!(restart["error"]
        .as_str()
        .unwrap()
        .contains("No such container"));

    let argv = core.call("serverTerminal", json!([id])).unwrap();
    let argv: Vec<String> = serde_json::from_value(argv["argv"].clone()).unwrap();
    assert_eq!(argv[0], "ssh");
    assert!(argv.iter().any(|a| a == "StrictHostKeyChecking=yes"));
    assert_eq!(argv[argv.len() - 2..], ["--", "127.0.0.1"]);
    // A persistent one goes into tmux there, and says so when the server has none.
    let kept = core
        .call("serverTerminal", json!([id, "Prueba", {"persistent":true}]))
        .unwrap();
    assert_eq!(
        (&kept["persistent"], &kept["keyed"]),
        (&json!(true), &json!(false))
    );
    let kept: Vec<String> = serde_json::from_value(kept["argv"].clone()).unwrap();
    assert_eq!(kept[..argv.len()], argv[..]);
    // Here the account that runs the test has another home, so ssh is told which key to use.
    let open = || {
        let output = std::process::Command::new(&kept[0])
            .arg("-o")
            .arg(format!(
                "IdentityFile=\"{}\"",
                home.join(".ssh/id_ed25519").display()
            ))
            .args(["-o", "IdentitiesOnly=yes"])
            .args(&kept[1..])
            .stdin(Stdio::null())
            .output()
            .unwrap();
        format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    };
    if !Path::new("/usr/bin/tmux").exists() {
        let text = open();
        assert!(text.contains("Este servidor no tiene tmux"), "{text}");
    }
    // A fake one, first in the PATH of this sshd: the sessions of the account are not touched.
    tool("tmux", "echo \"tmux $*\"");
    let text = open();
    assert!(
        text.contains("tmux -u new-session -A -s tanatl ; set mouse on"),
        "{text}"
    );
    assert!(!text.contains("Este servidor no tiene tmux"), "{text}");

    // A replaced host key blocks the check instead of leaking anything to the new one.
    let known = base.join("config/sshfs/known_hosts");
    let other = fs::read_to_string(home.join(".ssh/id_ed25519.pub")).unwrap();
    let other: Vec<&str> = other.split_whitespace().take(2).collect();
    fs::write(&known, format!("[127.0.0.1]:{port} {}\n", other.join(" "))).unwrap();
    assert_eq!(
        core.call("serverHealth", json!([id])).unwrap()["code"],
        "hostkeychanged"
    );
}

/// `TANATL_SSH_PASSWORD_FIXTURE=port:user:password` names a disposable local sshd
/// that only accepts passwords. The test never touches real accounts by itself.
#[test]
#[ignore = "needs a disposable sshd account with a password"]
fn passwords_travel_through_the_private_terminal() {
    let fixture = std::env::var("TANATL_SSH_PASSWORD_FIXTURE").unwrap();
    let [port, user, password] = fixture.splitn(3, ':').collect::<Vec<_>>()[..] else {
        panic!("port:user:password");
    };
    let port: u16 = port.parse().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let core = ExplorerCore::with_dirs(
        dir.path().join("home"),
        dir.path().join("config"),
        dir.path().join("cache"),
    )
    .unwrap();
    let mut server = json!({"type":"sshfs","host":"127.0.0.1","port":port,"user":user});
    let run = |server: &Value| exec::run(&core, server, PROBE, Duration::from_secs(20));
    server["trustToken"] = run(&server).unwrap_err()["trustToken"].clone();
    assert_eq!(core.call("netTrustHost", json!([server])).unwrap()["ok"], 1);
    server["pass"] = json!(password);
    assert_eq!(report(&run(&server).unwrap())["partial"], false);
    server["pass"] = json!("incorrecta");
    assert_eq!(run(&server).unwrap_err()["code"], "auth");
}
