#!/usr/bin/env python3
"""Measure cumulative open/close cycles in the QA build with synthetic files."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

import psutil
from process_memory import sample_tree, mib


def measure(app):
    memory, groups, processes = sample_tree(app)
    watches = []
    for info in (Path("/proc") / str(app.pid) / "fdinfo").glob("*"):
        try:
            entries = info.read_text().count("inotify wd:")
        except OSError:
            continue
        if entries:
            watches.append(entries)
    return {
        "treeMiB": {k:mib(v) for k,v in memory.items()},
        "groupsMiB": {name:{k:mib(v) for k,v in values.items()} for name,values in groups.items()},
        "processCount": len(processes),
        "inotifyWatchesMain": sum(watches),
    }


def run(args, root):
    config=root/"config"
    config.mkdir()
    files=root/"files"
    files.mkdir()
    (files/"ciclos.txt").write_text("Datos sintéticos para medir ventanas.\n")
    for seq in range(100):
        (files/f"muestra-{seq:03}.txt").write_text("No contiene datos personales.\n")
    (config/"window-cycles-count.json").write_text(json.dumps(args.count))
    (config/"tool-registry.json").write_text(json.dumps({"automation":False,"git":False}))
    report=root/"cycles.json"
    env=dict(os.environ, TANATL_WINDOW_CYCLES_QA="1", FLUENT_SMOKE_ROOT=str(root),
             FLUENT_SMOKE_REPORT=str(report),XDG_CONFIG_HOME=str(root/"xdg-config"),
             XDG_CACHE_HOME=str(root/"xdg-cache"),XDG_DATA_HOME=str(root/"xdg-data"))
    with (root/"log").open("w+") as log:
        proc=subprocess.Popen([str(args.binary.resolve())],env=env,stdout=log,stderr=subprocess.STDOUT)
        try:
            start=time.monotonic()
            previous=None
            samples=[]
            app=psutil.Process(proc.pid)
            while time.monotonic()-start<240:
                try:
                    row=json.loads(report.read_text())
                except (FileNotFoundError,json.JSONDecodeError):
                    row={}
                if row.get("phase")=="done" and row.get("ok"):
                    if proc.wait(timeout=10)!=0:
                        raise RuntimeError("El cierre final de Tanatl falló")
                    return samples
                if row.get("ok") is False:
                    raise RuntimeError(row.get("error","Falló la prueba de ventanas"))
                if row.get("id") and row["id"]!=previous:
                    row.update(measure(app), elapsedSeconds=round(time.monotonic()-start,3))
                    samples.append(row)
                    previous=row["id"]
                    tmp=config/"ack.tmp"
                    tmp.write_text(json.dumps(previous))
                    tmp.replace(config/"window-cycle-ack.json")
                elif proc.poll() is not None:
                    raise RuntimeError("Tanatl salió antes de completar las mediciones")
                time.sleep(.025)
            raise RuntimeError("Se agotó el tiempo de los ciclos de ventanas")
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()


def main():
    cli=argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--binary",required=True,type=Path)
    cli.add_argument("--count",type=int,choices=(10,25,50),default=50)
    cli.add_argument("--fixture-parent",type=Path)
    cli.add_argument("--output",required=True,type=Path)
    args=cli.parse_args()
    with tempfile.TemporaryDirectory(prefix="tanatl-window-cycles-",dir=args.fixture_parent) as tmp:
        filesystem=subprocess.check_output(["findmnt","-n","-o","FSTYPE","-T",tmp],text=True).strip()
        samples=run(args,Path(tmp))
    result={"host":os.uname().nodename,"filesystem":filesystem,"cycles":args.count,"samples":samples}
    args.output.write_text(json.dumps(result,ensure_ascii=False,indent=2)+"\n")


if __name__=="__main__":
    main()
