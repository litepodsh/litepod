"""One service per tunnel. Requires litepod-relay installed on both hosts."""
import argparse
import ipaddress
import subprocess as sp
import time
import signal
import re
import random
from contextlib import contextmanager


@contextmanager
def pair(panel, agent):
    # Cross the two public-key streams. Private keys never leave their process.
    children = []
    try:
        local = sp.Popen(panel, stdin=sp.PIPE, stdout=sp.PIPE)
        children.append(local)
        children.append(sp.Popen(agent, stdin=local.stdout, stdout=local.stdin))
        local.stdin.close()
        local.stdout.close()
        yield children
    finally:
        for child in children:
            if child.poll() is None:
                child.terminate()
            try:
                child.wait(timeout=3)
            except sp.TimeoutExpired:
                child.kill()
                child.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('host', help='SSH config alias')
    parser.add_argument('endpoint', type=ipaddress.IPv4Address)
    parser.add_argument('published', type=int)
    parser.add_argument('target', type=int)
    parser.add_argument('--wg', type=int, default=51820)
    parser.add_argument('--bind', type=ipaddress.IPv4Address, default='127.0.0.1')
    parser.add_argument('--ssh-config')
    args = parser.parse_args()
    if not re.fullmatch(r'[a-zA-Z0-9_][a-zA-Z0-9_.-]*', args.host):
        parser.error('expected SSH alias')
    if not all(1024 <= p <= 65535 for p in (args.wg, args.published, args.target)) or args.wg == args.published:
        parser.error('invalid or conflicting port')
    def stop(*_):
        raise SystemExit(0)
    signal.signal(signal.SIGTERM, stop)
    config = ['-F', args.ssh_config] if args.ssh_config else []
    listen = '127.0.0.1' if args.endpoint.is_loopback else '0.0.0.0'
    panel = ['litepod-relay', 'panel', f'{listen}:{args.wg}', f'{args.bind}:{args.published}']
    agent = ['ssh', *config, '-T', '-oClearAllForwardings=yes', '-oForwardAgent=no', '-oBatchMode=yes', '-oStrictHostKeyChecking=yes',
             '-oConnectTimeout=10', '-oServerAliveInterval=5', '-oServerAliveCountMax=3',
             '--', args.host, 'exec', 'litepod-relay', 'agent', f'{args.endpoint}:{args.wg}', str(args.target)]
    delay = 1
    while True:
        started = time.monotonic()
        with pair(panel, agent) as children:
            while all(child.poll() is None for child in children):
                time.sleep(0.25)
        if time.monotonic() - started > 60:
            delay = 1
        print(f'Restarting relay in {delay}s + jitter', flush=True)
        time.sleep(delay + random.random())
        delay = min(delay * 2, 30)


if __name__ == '__main__':
    main()
