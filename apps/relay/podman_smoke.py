"""Run inside Linux with an existing local Node image as the only argument."""
import socket
import subprocess as sp
import sys
import os

assert os.getuid() != 0
code = '''const s = require('dgram').createSocket('udp');
s.on('message', (msg, r) => s.send(msg, r.port, r.address));
s.bind(9000); setTimeout(() => s.close(), 15000);'''
cid = sp.check_output(['podman', 'run', '--rm', '-d', '--pull=never', '--cap-drop=all',
    '--security-opt=no-new-privileges', '-p', '127.0.0.1::9000/udp', sys.argv[1],
    'node', '-e', code], text=True).strip()
try:
    host, port = sp.check_output(['podman', 'port', cid, '9000/udp'], text=True).strip().split(':')
    assert host == '127.0.0.1' and int(port) >= 1024
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
        s.settimeout(.25)
        for _ in range(20):
            s.sendto(b'ping', (host, int(port)))
            try:
                assert s.recv(1024) == b'ping'
                print('Podman UDP OK', host, port)
                break
            except socket.timeout:
                continue
        else:
            raise TimeoutError('no echo')
finally:
    sp.run(['podman', 'stop', '-t', '1', cid], check=True)
