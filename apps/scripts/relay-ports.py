"""Add a loopback binding to the standard panel Compose as its rootless owner."""
import argparse
import os
from pathlib import Path
import re
import subprocess
import tempfile

import yaml

KEY = 'LITEPOD_TCP_RELAYS'


def parse(rule):
    if not re.fullmatch(r'[1-9][0-9]{0,4}:(https|[\w.-]+:[\w.-]+:[1-9][0-9]{0,4})', rule, re.ASCII):
        raise ValueError('Expected PORT:https or PORT:APP:SERVICE:TARGET')
    port, dest = rule.split(':', 1)
    if not 1024 <= int(port) <= 65535 or port == '6001' or 43000 <= int(port) < 44000:
        raise ValueError('Reserved or invalid panel port')
    if dest != 'https' and int(dest.split(':')[-1]) > 65535:
        raise ValueError('Invalid target')
    return port, dest


def update(source, rule):
    port, dest = parse(rule)
    name, target = ('caddy', '443') if dest == 'https' else ('app', port)
    data = yaml.safe_load(source)
    services = data['services']
    env = services['app']['environment']
    previous = env.get(KEY, '')
    rules = previous.split(',') if previous else []
    taken = set()
    for existing in rules:
        number, endpoint = parse(existing)
        if number in taken or endpoint == 'https' or number == port:
            raise ValueError('Invalid or conflicting TCP grants')
        taken.add(number)
    for service, config in services.items():
        for mapping in config.get('ports', []):
            match = re.fullmatch(r'(?:[0-9.]+:)?(\d+):(\d+)(?:/tcp|/udp)?', str(mapping))
            if not match or int(match[1]) == int(port) or (name == service == 'app' and int(match[2]) == int(port)):
                raise ValueError('Conflicting or unsupported port mapping')
    binding = f'127.0.0.1:{port}:{target}/tcp'
    services[name].setdefault('ports', []).append(binding)
    if name == 'app':
        env[KEY] = ','.join([*rules, rule])
    # Only edit the standard block layout. Verify the result against the parsed model.
    start = f'  {name}:\n'
    before, separator, rest = source.partition(start)
    if not separator or any(isinstance(token, (yaml.AnchorToken, yaml.AliasToken)) for token in yaml.scan(source)):
        raise ValueError('Unsupported panel layout')
    block, *tail = re.split(r'(?m)(?=^ {0,2}[^\s#])', rest, maxsplit=1)
    if '    ports:\n' not in block:
        block = '    ports:\n' + block
    block = block.replace('    ports:\n', f'    ports:\n      - "{binding}"\n', 1)
    if name == 'app':
        line = f'      {KEY}: "{env[KEY]}"'
        if previous:
            block = re.sub(rf'(?m)^      {KEY}:.*$', line, block, count=1)
        else:
            block = block.replace('    environment:\n', '    environment:\n' + line + '\n', 1)
    result = before + separator + block + ''.join(tail)
    ports = services[name]['ports']
    ports.insert(0, ports.pop())
    if yaml.safe_load(result) != data:
        raise ValueError('Unsupported panel layout')
    return result, name, binding


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rule')
    parser.add_argument('--apply', action='store_true')
    args = parser.parse_args()
    path = Path('podman-compose-prod.yml')
    source = path.read_text()
    result, name, binding = update(source, args.rule)
    print(f'{name}: {binding} ({args.rule})', flush=True)
    if not args.apply:
        return
    if os.geteuid() == 0 or path.is_symlink() or path.stat().st_uid != os.geteuid():
        parser.error('Run as the non-root owner of the regular panel file')
    minimum = Path('/proc/sys/net/ipv4/ip_unprivileged_port_start')
    if minimum.exists() and int(args.rule.split(':')[0]) < int(minimum.read_text()):
        parser.error('Panel port below unprivileged threshold')
    with tempfile.NamedTemporaryFile(dir='.', mode='w', delete=False) as tmp:
        tmp.write(result)
    candidate = Path(tmp.name)
    try:
        subprocess.run(['podman-compose', '-f', str(candidate), 'config'], check=True, stdout=subprocess.DEVNULL)
        if path.read_text() != source:
            parser.error('Compose changed; retry')
        with tempfile.NamedTemporaryFile(dir='.', prefix='relay-backup-', mode='w', delete=False) as backup:
            backup.write(source)
            print('Backup:', backup.name, flush=True)
        os.replace(candidate, path)
        subprocess.run(['podman-compose', '-f', str(path), 'up', '-d', '--no-deps', '--force-recreate', name], check=True)
    finally:
        candidate.unlink(missing_ok=True)


if __name__ == '__main__':
    main()
