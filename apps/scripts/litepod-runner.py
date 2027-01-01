#!/usr/bin/env python3
"""Una petición JSON por conexión systemd Accept=yes. Proyecto local default."""
import fcntl
import json
from pathlib import Path
import re
import signal
import stat
import subprocess
import sys

LIB = Path('/var/lib/litepod-iso')
LOCK = Path('/run/litepod-host/.runner.lock')
ISO = re.compile(r'[A-Za-z0-9][A-Za-z0-9._-]{0,95}\.iso')
MARK = 'user.litepod.managed'
API = 'local:/1.0/instances?project=default'


class Invalid(Exception):
    pass


def run(*args):
    return subprocess.run(args, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                          check=True, timeout=40, text=True).stdout


def valid(name):
    return (isinstance(name, str) and name not in ('runner', 'iso')
            and re.fullmatch('[a-z][a-z0-9-]{0,30}[a-z0-9]', name))


def inventory():
    rows = json.loads(run('incus', 'query', API + '&recursion=1'))
    return {v['name']: v for v in rows if v['type'] == 'virtual-machine'
            and valid(v['name']) and v['config'].get(MARK) == 'true'}


def require(name):
    vm = inventory().get(name)
    if not vm:
        raise Invalid('VM no gestionada o inexistente')
    return vm


def media(vm):
    dev = vm['devices'].get('lp-iso', {})
    source = dev.get('source', '')
    name = Path(source).name
    if (dev.get('type') == 'disk' and not dev.get('pool') and not dev.get('path')
            and dev.get('readonly') == 'true' and ISO.fullmatch(name)
            and source == str(LIB / name)):
        return name
    return None


def check_iso(name):
    if isinstance(name, str) and ISO.fullmatch(name):
        try:
            info = (LIB / name).lstat()
            if (not LIB.is_symlink() and stat.S_ISREG(info.st_mode)
                    and info.st_nlink == 1 and info.st_size > 0):
                return
        except OSError:
            pass
    raise Invalid('ISO no disponible o insegura')


def gib(value):
    m = re.fullmatch(r'([0-9]{1,18})(GiB|MiB|KiB|B)?', value or '')
    if m:
        unit = {'GiB': 1, 'MiB': 1024, 'KiB': 1024**2}.get(m[2], 1024**3)
        n, remainder = divmod(int(m[1]), unit)
        if not remainder:
            return n
    return None


def summary(vm):
    config = vm.get('expanded_config') or vm['config']
    devices = vm.get('expanded_devices') or vm['devices']
    root = next((d for d in devices.values() if d.get('path') == '/' and d['type'] == 'disk'), {})
    cpu = config.get('limits.cpu', '')
    return dict(name=vm['name'], status=vm['status'], iso=media(vm),
                cpu=int(cpu) if re.fullmatch('[0-9]{1,9}', cpu) else None,
                memory=gib(config.get('limits.memory')), disk=gib(root.get('size')))


def display(name):
    run('systemctl', 'enable', '--now', f'litepod-display@{name}.socket')


def create(req, name):
    for key, lo, hi in [('cpu', 1, 16), ('memory', 1, 32), ('disk', 8, 512)]:
        if type(req.get(key)) is not int or not lo <= req[key] <= hi:
            raise Invalid(f'{key}: entero entre {lo} y {hi}')
    if type(req.get('windows')) is not bool:
        raise Invalid('windows debe ser booleano')
    check_iso(req.get('iso'))
    config = {MARK: 'true', 'limits.cpu': str(req['cpu']), 'limits.memory': f"{req['memory']}GiB",
              'security.secureboot': str(req['windows']).lower(),
              'raw.qemu': f'-vnc unix:/var/log/incus/{name}/lp-vnc.sock -device usb-kbd -device usb-tablet'}
    devices = {
        'root': {'type': 'disk', 'pool': 'lp-vms', 'path': '/', 'size': f"{req['disk']}GiB"},
        'eth0': {'type': 'nic', 'name': 'eth0', 'network': 'lpbr0'},
        'lp-iso': {'type': 'disk', 'source': str(LIB / req['iso']), 'readonly': 'true', 'boot.priority': '10'},
    }
    if req['windows']:
        devices['tpm'] = {'type': 'tpm'}
    # Una sola creación, sin editar ni borrar por nombre si hay colisión o timeout.
    body = dict(name=name, type='virtual-machine', source={'type': 'none'}, profiles=[],
                config=config, devices=devices, start=False, ephemeral=False)
    run('incus', 'query', '-X', 'POST', '--wait', '-d', json.dumps(body), API)
    require(name)
    display(name)


def handle(req):
    if not isinstance(req, dict):
        raise Invalid('Se esperaba un objeto JSON')
    action, name = req.get('action'), req.get('name')
    if action == 'list':
        return {'vms': list(map(summary, inventory().values()))}
    if action not in ('start', 'stop', 'create', 'eject') or not valid(name):
        raise Invalid('Acción o nombre inválido')
    with LOCK.open('a') as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            raise Invalid('Otra operación en curso')
        if action == 'create':
            create(req, name)
        else:
            vm = require(name)
            target = 'local:' + name
            inc = ('incus', '--project', 'default')
            if action == 'stop':
                run(*inc, 'stop', target, '--timeout', '15')
            elif action == 'start':
                if 'lp-iso' in vm['devices']:
                    check_iso(media(vm))
                display(name)
                run(*inc, 'start', target)
            elif vm['status'] == 'Stopped' and media(vm):
                run(*inc, 'config', 'device', 'remove', target, 'lp-iso')
            else:
                raise Invalid('Apaga la VM y comprueba que tiene ISO de Litepod')
        return {'vms': list(map(summary, inventory().values()))}


def respond(stream, timed=False):
    try:
        line = stream.readline(4097)
        if timed:
            signal.alarm(85)
        if len(line) > 4096 or not line.endswith(b'\n'):
            raise Invalid('Línea incompleta o demasiado larga')
        return handle(json.loads(line.decode('utf8')))
    except Invalid as exc:
        return {'error': str(exc)}
    except (ValueError, RecursionError):
        return {'error': 'JSON inválido'}
    except Exception as exc:
        print(exc, file=sys.stderr)
        return {'error': 'Operación fallida. Comprueba el estado antes de reintentar'}


def timeout(*_):
    raise TimeoutError('Tiempo agotado')


if __name__ == '__main__':
    if sys.argv[1:] == ['displays']:
        for guest in inventory():
            display(guest)
    elif len(sys.argv) == 3 and sys.argv[1] == 'check':
        require(sys.argv[2])
    elif len(sys.argv) == 1:
        signal.signal(signal.SIGALRM, timeout)
        signal.alarm(4)
        print(json.dumps(respond(sys.stdin.buffer, timed=True)), flush=True)
    else:
        sys.exit(2)
