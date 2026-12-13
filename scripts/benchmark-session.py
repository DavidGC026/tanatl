#!/usr/bin/env python3
"""Exercise the debug WebKit window in an isolated profile for up to an hour."""
import argparse
import json
import os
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


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--minutes', type=int, choices=(1, 30, 60), default=60)
    run(parser.parse_args().minutes)
