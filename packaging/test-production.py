"""Exercise the real stager on disposable source and binary copies."""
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
    src = Path(tmp) / "src"
    src.mkdir()
    entries = subprocess.check_output(["git", "ls-files", "-z"]).split(b"\0")
    for entry in filter(None, entries):
        path = Path(os.fsdecode(entry))
        (src / path).parent.mkdir(exist_ok=True, parents=True)
        shutil.copyfile(path, src / path)
    env = dict(os.environ, TANATL_SOURCE_COMMIT=manifest["commit"],
               TANATL_SOURCE_SHA256=manifest["source_sha256"])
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
        import hashlib
        record.write_text(json.dumps(dict(manifest, sha256=hashlib.sha256(binary.read_bytes()).hexdigest())))
        stage("anterior-con-hash-recalculado", "incrustada")
    (src / "frontend/bridge.js").write_text("/* otro árbol */")
    stage("fuentes-distintas", "Fuentes de Arch alteradas")
