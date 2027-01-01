#!/usr/bin/env python3
"""sudo python3 enable-host-mount.py [/opt/litepod] [--apply] (requires PyYAML)."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile

import yaml

HOST = '/run/litepod-host'
BIND = f'{HOST}:{HOST}:ro'
SOCKET = '/run/podman/podman.sock'


def prepare(text, env):
    for key, value in [('LITEPOD_PODMAN_SOCKET_PATH', SOCKET),
                       ('LITEPOD_PODMAN_SOCKET', 'unix://' + SOCKET)]:
        if [line for line in env.splitlines() if line.startswith(key + '=')] != [key + '=' + value]:
            raise SystemExit('Se requiere una instalación rootful del instalador oficial.')
    config = yaml.safe_load(text)
    services = config['services']
    app = services['app']
    if app.get('container_name') != 'litepod-api':
        raise SystemExit('Servicio app no reconocido.')
    found = False
    for name, service in services.items():
        for volume in service.get('volumes', []):
            if HOST not in str(volume).replace(HOST + '-ssh', ''):
                continue
            if name != 'app' or volume != BIND or found:
                raise SystemExit('Montaje de host incompatible o duplicado.')
            found = True
    if not found:
        # Preserve comments, interpolation and quoting in the installed file.
        anchor = '\n  app:\n'
        if text.count(anchor) != 1:
            raise SystemExit('Formato de Compose no reconocido.')
        head, tail = text.split(anchor)
        marker = '    volumes:\n'
        app['volumes'].insert(0, BIND)
        text = head + anchor + tail.replace(marker, marker + '      - ' + BIND + '\n', 1)
        if yaml.safe_load(text) != config:
            raise SystemExit('No se pudo modificar únicamente el montaje de app.')
    return text, config


def inspect(directory):
    data = json.loads(subprocess.check_output(['podman', 'container', 'inspect', 'litepod-api']))[0]
    mounts = {m['Destination']: m for m in data['Mounts']}
    if (mounts.get('/etc/litepod-stack', {}).get('Source') != str(directory)
            or mounts.get(SOCKET, {}).get('Source') != SOCKET
            or mounts.get('/var/lib/litepod', {}).get('Name') != 'litepod_data'):
        raise SystemExit('El contenedor no corresponde a esta instalación rootful.')
    mount = mounts.get(HOST)
    if mount and (mount.get('Type') != 'bind' or mount.get('Source') != HOST or mount.get('RW') is not False):
        raise SystemExit('Montaje activo incompatible.')
    return data, bool(mount)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory', nargs='?', default='/opt/litepod', type=Path)
    parser.add_argument('--apply', action='store_true', help='Guardar y recrear solo app si falta el montaje')
    args = parser.parse_args()
    directory = args.directory.resolve()
    path = directory / 'podman-compose-prod.yml'
    original = path.read_text()
    updated, config = prepare(original, (directory / '.env').read_text())
    if not args.apply:
        print('Compose: montaje presente.' if original == updated else 'Compose: se añadiría ' + BIND)
        return
    if os.geteuid() or not Path(HOST).is_dir() or Path(HOST).is_symlink():
        raise SystemExit('Ejecuta como root después de preparar ' + HOST)
    os.chdir(directory)
    data, mounted = inspect(directory)
    if updated != original:
        with tempfile.NamedTemporaryFile(mode='w', dir=directory, delete=False) as tmp:
            tmp.write(updated)
            os.fchmod(tmp.fileno(), path.stat().st_mode & 0o777)
        os.replace(tmp.name, path)
    if not mounted:
        # podman-compose 1.3 may recreate dependencies even with --no-deps.
        app = config['services']['app']
        app.pop('depends_on', None)
        app['image'] = data['ImageName']
        image = subprocess.check_output(['podman', 'image', 'inspect', '--format', '{{.Id}}', app['image']], text=True).strip()
        if image.split(':')[-1] != data['Image'].split(':')[-1]:
            raise SystemExit('La etiqueta local ya no coincide con la imagen activa.')
        with tempfile.NamedTemporaryFile(mode='w', dir=directory, suffix='.yml') as tmp:
            yaml.safe_dump(config, tmp, sort_keys=False)
            tmp.flush()
            subprocess.run(['podman-compose', '--env-file', '.env', '-f', tmp.name,
                            'up', '-d', '--no-deps', '--force-recreate', 'app'], check=True,
                           env={'PATH': os.environ['PATH'], 'HOME': os.environ['HOME']})
        data, mounted = inspect(directory)
    if not mounted or not data['State']['Running']:
        raise SystemExit('No se verificó la API en ejecución con el montaje.')
    print('litepod-api: ' + BIND)


if __name__ == '__main__':
    main()
