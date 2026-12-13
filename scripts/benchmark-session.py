#!/usr/bin/env python3
"""Measure release startup on a dedicated X display, or navigate a debug window."""
import argparse
import json
import os
import re
from pathlib import Path
import subprocess
import time

from smoke import REPO, png, pdf, smoke_directory


def sample(pid):
    pending, seen, rows = [pid], set(), []
    while pending:
        pid = pending.pop()
        if pid in seen:
            continue
        seen.add(pid)
        base = Path('/proc') / str(pid)
        try:
            for task in (base/'task').iterdir():
                pending.extend(map(int, (task/'children').read_text().split()))
            mem = {l.split(':')[0]: int(l.split()[1]) for l in
                   (base/'smaps_rollup').read_text().splitlines()[1:]}
            cpu = sum(map(int, (base/'stat').read_text().rsplit(')', 1)[1].split()[11:13]))
            rows.append([mem['Rss'], mem['Pss'], mem['Private_Clean']+mem['Private_Dirty'], cpu])
        except FileNotFoundError:
            continue
    return dict(zip(('rssKiB', 'pssKiB', 'privateKiB', 'ticks'), map(sum, zip(*rows))),
                processes=len(rows))


def run(minutes):
    with smoke_directory() as folder:
        root = Path(folder)
        files, config = root/'files', root/'config'
        config.mkdir()
        for sub in ('photos', 'documents', 'large'):
            (files/sub).mkdir(parents=True)
        for i in range(24):
            (files/f'photos/{i}.png').write_bytes(png(300 + i, 200))
            (files/f'documents/{i}.pdf').write_bytes(pdf())
        for i in range(10000):
            (files/f'large/{i:05}.txt').touch()
        report = root/'report.json'
        (config/'qa-duration.json').write_text(str(minutes))
        env = dict(os.environ, FLUENT_SMOKE_ROOT=folder, FLUENT_SMOKE_REPORT=str(report),
                   XDG_CONFIG_HOME=str(root/'xdg-config'), XDG_DATA_HOME=str(root/'xdg-data'),
                   XDG_CACHE_HOME=str(root/'xdg-cache'))
        binary = REPO/'src-tauri/target/debug/tanatl'
        start, last = time.monotonic(), -1
        with subprocess.Popen([binary], env=env) as proc:
            try:
                while proc.poll() is None:
                    if time.monotonic()-start > minutes*60+180:
                        raise TimeoutError('No se completó la sesión de navegación')
                    marker = config/'qa-sample.json'
                    if marker.exists():
                        phase = json.loads(marker.read_text())
                        if phase['minute'] != last:
                            last = phase['minute']
                            print(json.dumps({**phase, **sample(proc.pid)}), flush=True)
                            (config/f'qa-ack-{last}.json').write_text('true')
                    time.sleep(0.5)
                if proc.returncode or not json.loads(report.read_text()).get('ok'):
                    raise RuntimeError(report.read_text() if report.exists() else 'No hay informe')
            finally:
                if proc.poll() is None:
                    proc.kill()


def large(binary):
    with smoke_directory() as folder:
        root = Path(folder)
        config, files, report = root/'config', root/'files/large', root/'report.json'
        config.mkdir()
        files.mkdir(parents=True)
        (config/'qa-large.json').write_text('true')
        for i in range(100000):
            (files/f'{i:06}.txt').touch()
        env = dict(os.environ, FLUENT_SMOKE_ROOT=folder, FLUENT_SMOKE_REPORT=str(report),
                   XDG_CONFIG_HOME=str(root/'xdg-config'), XDG_CACHE_HOME=str(root/'xdg-cache'),
                   XDG_DATA_HOME=str(root/'xdg-data'))
        with subprocess.Popen([binary], env=env) as proc:
            try:
                until = time.monotonic()+240
                marker = config/'qa-sample.json'
                while proc.poll() is None and not marker.exists():
                    if time.monotonic() >= until:
                        raise TimeoutError('No llegó el resultado del listado')
                    time.sleep(0.1)
                if marker.exists():
                    print(json.dumps({**json.loads(marker.read_text()), **sample(proc.pid)}), flush=True)
                    (config/'qa-sampled.json').write_text('true')
                if proc.wait(timeout=20) or not marker.exists() or not json.loads(report.read_text()).get('ok'):
                    raise RuntimeError(report.read_text() if report.exists() else 'No hay informe')
            finally:
                if proc.poll() is None:
                    proc.kill()


def startup(binary):
    """Use a dedicated Xvfb and D-Bus session. No debug IPC or user profile."""
    with smoke_directory() as folder:
        root = Path(folder)
        files = root/'startup-sample'
        files.mkdir()
        for i in range(1000):
            (files/f'{i:05}.txt').touch()
        env = dict(os.environ, HOME=folder, XDG_CONFIG_HOME=str(root/'config'),
                   XDG_DATA_HOME=str(root/'data'), XDG_CACHE_HOME=str(root/'cache'))
        for run in (1, 2):
            start = time.monotonic()
            with subprocess.Popen([binary, files], env=env) as proc:
                try:
                    while proc.poll() is None and time.monotonic()-start < 30:
                        listing = subprocess.check_output(['xwininfo', '-root', '-tree'], text=True, timeout=5)
                        if any('tanatl' in line.lower() and re.search(r'\b[1-9]\d{2,}x[1-9]\d{2,}\+', line)
                               for line in listing.splitlines()):
                            break
                        time.sleep(0.1)
                    else:
                        raise RuntimeError('No apareció la ventana de Tanatl')
                    window = time.monotonic()
                    for delay in (5, 10):
                        time.sleep(max(0, delay-(time.monotonic()-window)))
                        if proc.poll() is not None:
                            raise RuntimeError('Tanatl terminó antes de la muestra')
                        print(json.dumps(dict(run=run, windowMs=round(1000*(window-start)),
                                              afterWindow=delay, **sample(proc.pid))), flush=True)
                finally:
                    if proc.poll() is None:
                        proc.terminate()
                    proc.wait(timeout=10)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--minutes', type=int, choices=(1, 30, 60), default=60)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--startup', type=Path, metavar='BINARY')
    mode.add_argument('--large', type=Path, metavar='DEBUG_BINARY')
    args = parser.parse_args()
    if args.startup:
        startup(args.startup.resolve())
    elif args.large:
        large(args.large.resolve())
    else:
        run(args.minutes)
