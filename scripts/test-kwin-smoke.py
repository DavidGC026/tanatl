#!/usr/bin/env python3
"""Exercise the actual Qt/KWin Wayland and Xwayland render paths off-screen."""
import argparse
import os
from pathlib import Path
import secrets
import shutil
import subprocess
import sys
import tempfile
import time

REPO = Path(__file__).resolve().parents[1]


def run(binary, artifacts):
    for tool in ("kwin_wayland", "Xwayland", "xauth", "xdpyinfo"):
        if not shutil.which(tool):
            raise RuntimeError(f"El ensayo requiere {tool}")
    with tempfile.TemporaryDirectory(prefix="tanatl-kwin-") as tmp:
        root = Path(tmp)
        runtime = root / "runtime"
        runtime.mkdir(mode=0o700)
        env = dict(os.environ, HOME=tmp, XDG_RUNTIME_DIR=str(runtime),
                   XDG_CONFIG_HOME=str(root / "config"), XDG_DATA_HOME=str(root / "data"),
                   XDG_CACHE_HOME=str(root / "cache"), XDG_SESSION_TYPE="wayland",
                   XDG_CURRENT_DESKTOP="KDE", QT_QPA_PLATFORM="wayland")
        for key in ("DISPLAY", "WAYLAND_DISPLAY", "HYPRLAND_INSTANCE_SIGNATURE", "XAUTHORITY"):
            env.pop(key, None)
        display = next((n for n in range(90, 100) if not Path(f"/tmp/.X11-unix/X{n}").exists()
                        and not Path(f"/tmp/.X{n}-lock").exists()), None)
        if display is None:
            raise RuntimeError("No hay un display X11 de ensayo libre")
        auth = root / "Xauthority"
        auth.touch(mode=0o600)
        subprocess.run(["xauth", "-q", "-f", auth], env=env,
                       input=f"add :{display} MIT-MAGIC-COOKIE-1 {secrets.token_hex(16)}\n",
                       check=True, text=True)
        with (artifacts / "kwin.log").open("w") as log, (artifacts / "xwayland.log").open("w") as xlog:
            kwin = subprocess.Popen(
                ["kwin_wayland", "--virtual", "--width", "1600", "--height", "1000", "--socket",
                 "tanatl-qa", "--no-lockscreen", "--no-global-shortcuts"],
                env=env, stdout=log, stderr=subprocess.STDOUT)
            xserver = None
            try:
                for _ in range(100):
                    if (runtime / "tanatl-qa").exists():
                        break
                    if kwin.poll() is not None:
                        raise RuntimeError("KWin se cerró. Consulta kwin.log")
                    time.sleep(.1)
                else:
                    raise TimeoutError("No apareció el socket Wayland de KWin")
                graphical = dict(env, WAYLAND_DISPLAY="tanatl-qa", DISPLAY=f":{display}",
                                 XAUTHORITY=str(auth))
                xserver = subprocess.Popen(
                    ["Xwayland", f":{display}", "-geometry", "1600x1000", "-noreset",
                     "-nolisten", "tcp", "-auth", auth], env=graphical, stdout=xlog,
                    stderr=subprocess.STDOUT)
                for _ in range(50):
                    if subprocess.run(["xdpyinfo"], env=graphical, stdout=subprocess.DEVNULL,
                                      stderr=subprocess.DEVNULL, timeout=2).returncode == 0:
                        break
                    if xserver.poll() is not None:
                        raise RuntimeError("Xwayland se cerró. Consulta xwayland.log")
                    time.sleep(.1)
                else:
                    raise TimeoutError("No respondió el servidor Xwayland de ensayo")
                passed = []
                for backend in ("wayland", "x11"):
                    child = dict(graphical, FLUENT_BINARY=str(binary), TANATL_SMOKE_ENTRIES="1000",
                                 GDK_BACKEND=backend, TANATL_SMOKE_ARTIFACTS=str(artifacts / backend))
                    report = artifacts / f"{backend}.json"
                    with report.open("w") as stream:
                        result = subprocess.run([sys.executable, REPO / "scripts/smoke.py"], env=child,
                                                cwd=REPO, stdout=stream, stderr=subprocess.STDOUT, timeout=100)
                    print(f"{backend}: {result.returncode} · {report}", flush=True)
                    passed.append(result.returncode == 0)
                if not all(passed):
                    raise RuntimeError("Falló una sesión gráfica. Consulta el informe de cada backend")
            finally:
                for process in (xserver, kwin):
                    if process is None:
                        continue
                    process.terminate()
                    try:
                        process.wait(timeout=8)
                    except subprocess.TimeoutExpired:
                        process.kill()
                        process.wait()


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--binary", type=Path, required=True)
    cli.add_argument("--output", type=Path, required=True)
    cli.add_argument("--isolated", action="store_true")
    args = cli.parse_args()
    if not args.isolated:
        subprocess.run(["dbus-run-session", "--", sys.executable, __file__, *sys.argv[1:], "--isolated"],
                       check=True)
        return
    args.output.mkdir(parents=True, exist_ok=True)
    run(args.binary.resolve(), args.output.resolve())


if __name__=="__main__":
    main()
