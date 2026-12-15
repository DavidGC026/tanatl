#!/usr/bin/env python3
"""Run the Spanish corpus with a real preinstalled Ollama model, offline."""
import argparse
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time
from urllib.request import urlopen

import psutil
from process_memory import sample_tree, mib

REPO = Path(__file__).resolve().parents[1]


def executable():
    result = subprocess.run(
        ["cargo", "test", "--manifest-path", "crates/explorer-core/Cargo.toml",
         "--lib", "--locked", "--offline", "--no-run", "--message-format=json"],
        cwd=REPO, capture_output=True, text=True, check=True, timeout=180)
    for line in result.stdout.splitlines():
        record = json.loads(line)
        if record.get("executable") and record.get("target", {}).get("name") == "explorer_core":
            return record["executable"]
    raise RuntimeError("Cargo no publicó el ejecutable de pruebas")


def run(args, binary):
    subprocess.run(["ip", "link", "set", "lo", "up"], check=True)
    with tempfile.TemporaryDirectory(prefix="tanatl-model-qa-") as tmp:
        isolated = Path(tmp)
        child_env = {
            "PATH": "/usr/bin:/bin", "HOME": tmp, "XDG_CONFIG_HOME": tmp,
            "OLLAMA_MODELS": str(args.models.resolve()), "OLLAMA_HOST": "127.0.0.1:11434",
            "OLLAMA_NO_CLOUD": "1", "CUDA_VISIBLE_DEVICES": "-1", "ROCR_VISIBLE_DEVICES": "-1",
        }
        if args.libraries:
            child_env["LD_LIBRARY_PATH"] = str(args.libraries.resolve())
        with (isolated / "ollama.log").open("w+") as log:
            server = subprocess.Popen([args.ollama.resolve(), "serve"], env=child_env,
                                      stdout=log, stderr=subprocess.STDOUT)
            try:
                for attempt in range(100):
                    try:
                        with urlopen("http://127.0.0.1:11434/api/version", timeout=1) as response:
                            version = json.load(response)["version"]
                        break
                    except OSError:
                        if server.poll() is not None or attempt == 99:
                            log.seek(0)
                            raise RuntimeError(log.read()[-4500:])
                        time.sleep(.1)
                evidence = measure(binary=binary, server=server, output=isolated / "tanatl.log")
                evidence.update(ollama=version, loopbackOnly=True, host=os.uname().nodename)
                args.output.write_text(json.dumps(evidence, ensure_ascii=False, indent=2) + "\n")
            finally:
                server.terminate()
                try:
                    server.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    server.kill()
                    server.wait()


def measure(binary, server, output):
    peak = {app: dict(rss=0, pss=0, uss=0) for app in ("ollama", "tanatlCore")}
    idle, _, _ = sample_tree(psutil.Process(server.pid))
    with output.open("w+") as log:
        with subprocess.Popen([binary, "--ignored", "--exact",
                               "intelligence::benchmark::real_ollama_spanish", "--nocapture"],
                              env=dict(os.environ, TANATL_REAL_OLLAMA_QA="1"),
                              stdout=log, stderr=subprocess.STDOUT) as test:
            try:
                process = psutil.Process(test.pid)
                start = time.monotonic()
                while test.poll() is None and time.monotonic() - start < 220:
                    for name, app in [("ollama", psutil.Process(server.pid)), ("tanatlCore", process)]:
                        mem, _, _ = sample_tree(app)
                        for key, value in mem.items():
                            if value is not None:
                                peak[name][key] = max(peak[name][key], value)
                    time.sleep(.10)
            finally:
                if test.poll() is None:
                    test.kill()
            test.wait()
        log.seek(0)
        text = log.read()
    if test.returncode:
        raise RuntimeError(text)
    line = next(line for line in text.splitlines() if line.startswith("TANATL_EMBEDDINGS="))
    result = json.loads(line.split("=", 1)[1])
    result["peakMiB"] = {a: {k: mib(v) for k, v in values.items()} for a, values in peak.items()}
    result["ollamaIdleBeforeMiB"] = {k: mib(v) for k, v in idle.items()}
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ollama", required=True, type=Path)
    parser.add_argument("--libraries", type=Path)
    parser.add_argument("--models", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--private-network", nargs=2, metavar=("PARENT_NAMESPACE", "TEST_BINARY"))
    args = parser.parse_args()
    own = os.readlink("/proc/self/ns/net")
    if args.private_network is None:
        subprocess.run(["unshare", "--user", "--map-root-user", "--net", sys.executable,
                        __file__, *sys.argv[1:], "--private-network", own, executable()], check=True)
        return
    parent, binary = args.private_network
    if own == parent or {name for _, name in socket.if_nameindex()} != {"lo"}:
        raise RuntimeError("El proceso de inferencia requiere un espacio de red con solo loopback")
    run(args, binary)


if __name__ == "__main__":
    main()
