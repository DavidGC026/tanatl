#!/usr/bin/env python3
"""Trace a native production build to a clean checkout or pinned Arch source."""
import hashlib
import json
import os
import platform
import re
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
RELEASE = ROOT / "src-tauri/target/release"
BIN = RELEASE / "tanatl"
RECORD = RELEASE / "provenance.json"
LOCKS = ("package-lock.json", "src-tauri/Cargo.lock", "crates/explorer-core/Cargo.lock")
EXCLUDED = {".git", ".artifacts", "node_modules", "src-tauri/target",
            "src-tauri/gen", "crates/explorer-core/target"}
QA = (b"FLUENT_SMOKE_ROOT", b"smoke_report", b"qa-duration",
      b"Explorer initialization finishes with the effective native profile")


def require(ok, message):
    if not ok:
        raise SystemExit("Procedencia no verificable. " + message)


def output(*args):
    return subprocess.check_output(args, text=True, env=dict(os.environ, LC_ALL="C")).strip()


def sha(path):
    with open(path, "rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def tree():
    digest = hashlib.sha256()
    for base, dirs, files in os.walk("."):
        dirs[:] = sorted(d for d in dirs if str(Path(base, d)) not in EXCLUDED)
        for name in sorted(dirs + files):
            path = Path(base, name)
            require(not path.is_symlink(), f"Enlace inesperado en {path}")
            # A linked worktree records its external Git directory in a root file.
            if path == Path(".git"):
                continue
            if name in files:
                digest.update(os.fsencode(path) + b"\0" + bytes.fromhex(sha(path)))
    return digest.hexdigest()


def source():
    if Path(".git").exists():
        require(not output("git", "status", "--porcelain", "--untracked-files=all"),
                "Hay cambios locales. Confirma los cambios antes de compilar.")
        # Ignored files in the frontend would also be embedded by Tauri.
        ignored = output("git", "ls-files", "--others", "--ignored", "--exclude-standard", "--directory")
        require(all(p.rstrip("/") in EXCLUDED for p in ignored.splitlines()),
                "Hay archivos ignorados entre las fuentes.")
        commit = output("git", "rev-parse", "--verify", "HEAD")
        digest = tree()
    else:
        commit = os.getenv("TANATL_SOURCE_COMMIT", "")
        digest = tree()
        require(digest == os.getenv("TANATL_SOURCE_SHA256"), "Fuentes de Arch alteradas.")
    require(re.fullmatch(r"[0-9a-f]{40}", commit), "Falta la revisión de Git.")
    version = json.loads(Path("package.json").read_text())["version"]
    tauri = json.loads(Path("src-tauri/tauri.conf.json").read_text())
    cargo = tomllib.loads(Path("src-tauri/Cargo.toml").read_text())
    node = json.loads(Path(LOCKS[0]).read_text())
    locked = tomllib.loads(Path(LOCKS[1]).read_text())
    require(version == tauri["version"] == cargo["package"]["version"] ==
            node["version"] == node["packages"][""]["version"] and
            [p["version"] for p in locked["package"] if p["name"] == "tanatl"] == [version],
            "Versiones incompatibles.")
    return dict(commit=commit, version=version, source_sha256=digest, dirty=False,
                locks={lock: sha(lock) for lock in LOCKS})


def inspect(path, src):
    require(path.is_file() and not path.is_symlink(), "Falta el ejecutable de producción.")
    data = path.read_bytes()
    require(not any(marker in data for marker in QA), "Se detectó el arnés QA.")
    require(src["commit"].encode() in data and src["version"].encode() in data,
            "No coincide la revisión o versión incrustada.")
    elf = output("readelf", "-h", "-d", path)
    machine = re.search(r"Machine:\s*(.+)", elf).group(1)
    arch = platform.machine()
    require((arch, machine) in {("x86_64", "Advanced Micro Devices X86-64"), ("aarch64", "AArch64")},
            "Arquitectura incorrecta.")
    deps = sorted(re.findall(r"Shared library: \[(.*?)\]", elf))
    require("libarchive.so.13" in deps and "electron" not in str(deps).lower(),
            "Dependencias del ELF inesperadas.")
    return dict(architecture=arch, sha256=hashlib.sha256(data).hexdigest(),
                needed=deps, qa_markers=False, profile="release")


def build(src):
    RECORD.unlink(missing_ok=True)
    tools = {t: output(t, "--version").splitlines()[0]
             for t in ("cargo", "rustc", "cc", "ld", "node", "npm", "readelf")}
    tools["tauri"] = output("node_modules/.bin/tauri", "--version")
    env = dict(os.environ, TANATL_BUILD_COMMIT=src["commit"], CARGO_NET_OFFLINE="true")
    subprocess.run(["npm", "run", "build", "--", "--", "--locked"], check=True, env=env)
    require(source() == src, "Las fuentes cambiaron durante la compilación.")
    record = {**src, **inspect(BIN, src), "tools": tools}
    require(output(BIN, "--version") == f'Tanatl {src["version"]} ({src["commit"]})',
            "La versión declarada por el ejecutable difiere.")
    with tempfile.NamedTemporaryFile("w", dir=RELEASE, delete=False) as f:
        json.dump(record, f, indent=2, sort_keys=True)
        f.write("\n")
    os.replace(f.name, RECORD)


def stage(dest, src):
    require(RECORD.is_file() and not RECORD.is_symlink(), "Usa python3 packaging/production.py build.")
    raw = RECORD.read_bytes()
    record = json.loads(raw)
    require(all(record.get(k) == v for k, v in src.items()) and record.get("tools"),
            "El manifiesto corresponde a otra revisión.")
    require(record.get("sha256") == sha(BIN), "El SHA-256 del ejecutable ha cambiado.")
    actual = inspect(BIN, src)
    require(all(record.get(k) == v for k, v in actual.items()), "ELF distinto del registrado.")
    target = dest / "usr/bin/tanatl"
    subprocess.run(["install", "-Dm755", BIN, target], check=True)
    require(sha(target) == actual["sha256"] and source() == src, "Cambio durante el empaquetado.")
    receipt = dest / "usr/share/doc/tanatl/provenance.json"
    receipt.parent.mkdir(parents=True, exist_ok=True)
    receipt.write_bytes(raw)
    receipt.chmod(0o644)


if __name__ == "__main__":
    os.chdir(ROOT)
    match sys.argv[1:]:
        case ["build"]:
            build(source())
        case ["digest"]:
            print(source()["source_sha256"])
        case ["stage", dest]:
            stage(Path(dest), source())
        case _:
            raise SystemExit("Uso: production.py build | digest | stage DESTINO")
