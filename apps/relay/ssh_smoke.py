"""Loopback only. uv run --with asyncssh python ssh_smoke.py"""
import asyncio as aio
import os
from pathlib import Path
import socket
import tempfile
import asyncssh


def udp():
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.bind(('127.0.0.1', 0))
    s.setblocking(False)
    return s


async def check(root, target, client):
    host, key = [asyncssh.generate_private_key('ssh-ed25519') for _ in range(2)]
    key.write_private_key(root/'id')
    (root/'id').chmod(0o600)
    key.write_public_key(root/'authorized')
    with udp() as wg, udp() as listener:
        endpoint = '127.0.0.1:%d' % wg.getsockname()[1]
        public = listener.getsockname()
    port = str(target.getsockname()[1])
    agents = []

    async def serve(stream):
        assert stream.command == f'exec litepod-relay agent {endpoint} {port}'
        child = await aio.create_subprocess_exec('litepod-relay', 'agent', endpoint, port,
            stdin=aio.subprocess.PIPE, stdout=aio.subprocess.PIPE)
        agents.append(child)
        try:
            stream.stdout.write(await child.stdout.readexactly(32))
            child.stdin.write(await stream.stdin.readexactly(32))
            stream.exit(await child.wait())
        finally:
            if child.returncode is None:
                child.terminate()
                await child.wait()

    async with asyncssh.listen('127.0.0.1', 0, server_host_keys=[host], encoding=None,
            authorized_client_keys=str(root/'authorized'), process_factory=serve) as ssh:
        p = ssh.get_port()
        (root/'known').write_bytes(f'[127.0.0.1]:{p} '.encode()+host.export_public_key())
        (root/'config').write_text(f'''Host test
 HostName 127.0.0.1
 Port {p}
 IdentityFile "{root}/id"
 IdentitiesOnly yes
 UserKnownHostsFile "{root}/known"
''')
        proc = await aio.create_subprocess_exec('python3', 'bootstrap.py', 'test', '127.0.0.1',
            str(public[1]), port, '--wg', endpoint.split(':')[1], '--ssh-config', str(root/'config'))
        loop = aio.get_running_loop()
        try:
            for i in range(2):
                if i:
                    agents[-1].kill()
                    await agents[-1].wait()
                for _ in range(80):
                    client.sendto(b'hello', public)
                    try:
                        data, addr = await aio.wait_for(loop.sock_recvfrom(target, 2048), .1)
                        target.sendto(data, addr)
                        assert await aio.wait_for(loop.sock_recv(client, 2048), 2) == b'hello'
                        print('SSH + WireGuard OK', i+1)
                        break
                    except TimeoutError:
                        assert proc.returncode is None
                else:
                    raise RuntimeError('no reply')
        finally:
            if proc.returncode is None:
                proc.terminate()
            await proc.wait()
            for child in agents:
                if child.returncode is None:
                    child.terminate()
                await child.wait()


os.environ['PATH'] = str(Path('target/release').resolve()) + ':' + os.environ['PATH']
with tempfile.TemporaryDirectory() as tmp, udp() as target, udp() as client:
    aio.run(check(Path(tmp), target, client))
