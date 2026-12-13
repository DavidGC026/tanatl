#!/usr/bin/env python3
"""Prueba nativa sin servidores externos. Solo con binario de depuración."""
import json
import os
from pathlib import Path
import subprocess

from smoke import REPO, png, smoke_directory


def main():
    binary = REPO / 'src-tauri/target/debug/tanatl'
    with smoke_directory() as folder:
        root = Path(folder)
        files = root / 'files'
        config = root / 'config'
        config.mkdir()
        files.mkdir()
        (files / 'sample.png').write_bytes(png())
        (files / 'corrupt.png').write_bytes(b'invalid')
        env = dict(os.environ, FLUENT_SMOKE_ROOT=folder,
                   XDG_CONFIG_HOME=str(root/'xdg-config'), XDG_CACHE_HOME=str(root/'xdg-cache'),
                   XDG_DATA_HOME=str(root/'xdg-data'))
        for phase in ('create', 'reopen'):
            (config/'smoke-network-removal.json').write_text(json.dumps(phase))
            report = root / (phase+'.json')
            proc = subprocess.run([binary], env={**env, 'FLUENT_SMOKE_REPORT':str(report)}, timeout=90)
            data = json.loads(report.read_text())
            print(phase, data.get('results'), flush=True)
            if not data.get('ok') or proc.returncode or not data.get('expectClose'):
                raise RuntimeError(data)
            if json.loads((config/'session.json').read_text()) != data['expectedSession']:
                raise RuntimeError('La sesión final no coincide')
            servers = json.loads((config/'network-servers.json').read_text())
            if (root/'autostart/com.dvguzman.tanatl-network.desktop').exists():
                raise RuntimeError('Se conservó el autoinicio de la cuenta eliminada')
            if [(s['type'],s['user']) for s in servers] != [('sshfs','fixture')]:
                raise RuntimeError('El perfil eliminado reapareció')
            if json.loads((config/'networks.json').read_text())['locations']:
                raise RuntimeError('Reapareció una ubicación heredada')


if __name__ == '__main__':
    main()
