"""Exercise the real stager on disposable source and binary copies."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parents[1]
os.chdir(root)
release = Path("src-tauri/target/release")
manifest = json.loads((release / "provenance.json").read_bytes())
with tempfile.TemporaryDirectory() as tmp:
    clone = Path(tmp) / "clone"
    worktree = Path(tmp) / "worktree"
    subprocess.run(["git", "clone", "-q", "--no-hardlinks", root, clone], check=True)
    subprocess.run(["git", "worktree", "add", "-q", "--detach", worktree, manifest["commit"]],
                   cwd=clone, check=True)

    def digest(directory, **kwargs):
        return subprocess.check_output([sys.executable, "-B", "packaging/production.py", "digest"],
                                       cwd=directory, text=True, **kwargs).strip()

    for directory in (clone, worktree):
        if digest(directory) != manifest["source_sha256"]:
            raise SystemExit(f"Huella incorrecta en {directory.name}")
        print(f"OK {directory.name}")

    dist = Path(tmp) / "arch"
    dist.mkdir()
    subprocess.run(["bash", "packaging/arch/prepare.sh", dist], cwd=worktree, check=True)
    archive, = dist.glob("tanatl-*.tar.gz")
    recipe = (dist / "PKGBUILD").read_text()
    for expected in (manifest["commit"], manifest["source_sha256"],
                     hashlib.sha256(archive.read_bytes()).hexdigest()):
        if expected not in recipe:
            raise SystemExit("Procedencia incorrecta en PKGBUILD")
    subprocess.run(["bash", "-n", dist / "PKGBUILD"], check=True)
    subprocess.run(["tar", "-xzf", archive, "-C", dist], check=True)
    src = dist / archive.name.removesuffix(".tar.gz")
    env = dict(os.environ, TANATL_SOURCE_COMMIT=manifest["commit"],
               TANATL_SOURCE_SHA256=manifest["source_sha256"])
    if (src / ".git").exists() or digest(src, env=env) != digest(worktree):
        raise SystemExit("El archivo de fuentes no equivale al worktree")
    print("OK PKGBUILD y tarball")
    with (worktree / "frontend/bridge.js").open("a") as f:
        f.write("/* variación */")
    rejected = subprocess.run([sys.executable, "-B", "packaging/production.py", "digest"],
                              cwd=worktree, capture_output=True, text=True)
    if not rejected.returncode or "cambios locales" not in rejected.stderr:
        raise SystemExit("Un worktree modificado debe rechazarse")
    print("OK worktree modificado")
    (src / release).mkdir(parents=True)
    binary = src / release / "tanatl"
    record = src / release / "provenance.json"

    def stage(name, expected):
        dest = Path(tmp) / name
        dest.mkdir()
        run = subprocess.run(["bash", "packaging/stage.sh", dest], cwd=src, env=env,
                             text=True, capture_output=True)
        if expected:
            if not run.returncode or expected not in run.stderr or (dest / "usr/bin/tanatl").exists():
                raise SystemExit(f"Rechazo incorrecto en {name}. {run.stderr}")
        elif run.returncode:
            raise SystemExit(run.stderr)
        print(f"OK {name}")

    shutil.copyfile(release / "tanatl", binary)
    stage("sin-manifiesto", "Usa python3")
    record.write_text(json.dumps(dict(manifest, commit="0"*40)))
    stage("revision-ajena", "otra revisión")
    shutil.copyfile(release / "provenance.json", record)
    stage("original", None)
    with binary.open("ab") as f:
        f.write(b"alterado")
    stage("alterado", "SHA-256")
    if len(sys.argv) == 2:
        shutil.copyfile(sys.argv[1], binary)
        stage("binario-anterior", "SHA-256")
        # A recalculated hash cannot change the embedded revision.
        record.write_text(json.dumps(dict(manifest, sha256=hashlib.sha256(binary.read_bytes()).hexdigest())))
        stage("anterior-con-hash-recalculado", "incrustada")
    (src / "frontend/bridge.js").write_text("/* otro árbol */")
    stage("fuentes-distintas", "Fuentes de Arch alteradas")
