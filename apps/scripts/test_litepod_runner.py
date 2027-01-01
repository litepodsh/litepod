import importlib.util
import io
import json
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

SCRIPT = Path(__file__).with_name('litepod-runner.py')
spec = importlib.util.spec_from_file_location('runner', SCRIPT)
r = importlib.util.module_from_spec(spec)
spec.loader.exec_module(r)
CREATE = dict(action='create', name='mi-vm', iso='os.iso', cpu=2, disk=32, memory=4, windows=False)


class Runner(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        r.LIB = Path(temp.name)
        r.LOCK = r.LIB / '.lock'
        (r.LIB / 'os.iso').write_bytes(b'iso')
        self.vms = []
        mock = patch.object(r, 'run', side_effect=self.fake)
        self.calls = mock.start()
        self.addCleanup(mock.stop)

    def fake(self, *args):
        if args[:2] == ('incus', 'query'):
            if 'POST' not in args:
                return json.dumps(self.vms)
            vm = json.loads(args[args.index('-d') + 1])
            if self.vms:
                raise r.Invalid('duplicate')
            self.vms.append(dict(vm, status='Stopped'))
        elif args[0] == 'incus':
            self.assertEqual(args[1:3], ('--project', 'default'))
            self.assertIn('local:mi-vm', args)
            if args[3] == 'config':
                self.assertEqual(args[4:], ('device', 'remove', 'local:mi-vm', 'lp-iso'))
                del self.vms[0]['devices']['lp-iso']
            else:
                self.vms[0]['status'] = {'start': 'Running', 'stop': 'Stopped'}[args[3]]
        else:
            self.assertEqual(args, ('systemctl', 'enable', '--now', 'litepod-display@mi-vm.socket'))

    def request(self, **kw):
        return r.respond(io.BytesIO((json.dumps(kw) + '\n').encode()))

    def test_lifecycle(self):
        self.assertEqual(self.request(**CREATE), {'vms': [dict(name='mi-vm', cpu=2, disk=32,
            memory=4, status='Stopped', iso='os.iso')]})
        vm = self.vms[0]
        self.assertFalse(vm['start'] or vm['ephemeral'] or vm['profiles'])
        self.assertNotIn('tpm', vm['devices'])
        self.assertEqual(vm['devices']['root']['pool'], 'lp-vms')
        self.assertEqual(vm['devices']['eth0']['network'], 'lpbr0')
        self.assertIn('unix:/var/log/incus/mi-vm/lp-vnc.sock', vm['config']['raw.qemu'])
        for action, status in [('start', 'Running'), ('stop', 'Stopped')]:
            self.assertEqual(self.request(action=action, name='mi-vm')['vms'][0]['status'], status)
            if action == 'start':
                self.assertIn('error', self.request(action='eject', name='mi-vm'))
        self.assertIsNone(self.request(action='eject', name='mi-vm')['vms'][0]['iso'])
        self.assertTrue((r.LIB / 'os.iso').exists())

    def test_windows(self):
        self.request(**dict(CREATE, windows=True))
        self.assertEqual(self.vms[0]['devices']['tpm']['type'], 'tpm')
        self.assertEqual(self.vms[0]['config']['security.secureboot'], 'true')

    def test_rejections(self):
        (r.LIB / 'link.iso').symlink_to('os.iso')
        (r.LIB / 'dir.iso').mkdir()
        for key, bad in dict(cpu=[0,17,True], memory=[0,33,1.0], disk=[7,513,'32'], windows=[1],
                name=['a','iso','runner','A1','a-','-a','a'*33,'a/b'],
                iso=['missing.iso','link.iso','dir.iso','../os.iso','/os.iso']).items():
            for value in bad:
                self.assertIn('error', self.request(**dict(CREATE, **{key:value})))
        self.calls.assert_not_called()

    def test_foreign(self):
        for kind, config in [('container', {r.MARK:'true'}), ('virtual-machine', {})]:
            self.vms = [dict(name='mi-vm', type=kind, config=config)]
            self.assertEqual(self.request(action='list'), {'vms': []})
            for action in ('start','stop','eject','delete'):
                self.assertIn('error', self.request(action=action, name='mi-vm'))
            self.assertIn('error', self.request(**CREATE))
        self.assertTrue(all(c.args[:2] == ('incus','query') for c in self.calls.call_args_list))

    def test_other_disk(self):
        self.request(**CREATE)
        self.vms[0]['devices']['lp-iso']['source'] = '/etc/other.iso'
        self.assertIn('error', self.request(action='eject', name='mi-vm'))
        self.assertIn('lp-iso', self.vms[0]['devices'])

    def test_socket(self):
        for data in (b'{}\n', b'bad\n', b'x'*4097, b'[]\n'):
            client, server = socket.socketpair()
            with client, server, subprocess.Popen([sys.executable, '-I', SCRIPT], stdin=server, stdout=server) as proc:
                client.sendall(data)
                self.assertEqual(proc.wait(timeout=4), 0)
                reply = client.recv(4096)
                self.assertEqual(reply.count(b'\n'), 1)
                self.assertIn('error', json.loads(reply))
