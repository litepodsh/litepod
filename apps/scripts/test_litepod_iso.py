import base64
import hashlib
import importlib.util
import json
from pathlib import Path
import socket
import tempfile
import threading
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location('iso', Path(__file__).with_name('litepod-iso.py'))
iso = importlib.util.module_from_spec(spec)
spec.loader.exec_module(iso)
URL = 'https://mirror.example/image.iso'
SHA = hashlib.sha256(b'x').hexdigest()


class TestISO(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        iso.LIB = Path(tmp.name)
        self.path = str(iso.LIB / 'iso.sock')
        server = iso.socketserver.UnixStreamServer(self.path, iso.Handler)
        server.library = self.lib = iso.Library()
        thread = threading.Thread(target=server.serve_forever, args=(0.01,))
        thread.start()
        self.addCleanup(self.lib.worker.shutdown)
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)

    def call(self, action, name='a.iso', **args):
        with socket.socket(socket.AF_UNIX) as client:
            client.settimeout(2)
            client.connect(self.path)
            client.sendall(json.dumps(dict(action=action, name=name, **args)).encode() + b'\n')
            with client.makefile('rb') as stream:
                return json.loads(stream.readline())

    @patch.object(iso.subprocess, 'check_output', return_value='iso9660')
    def test_upload(self, probe):
        self.call('upload', total=iso.CHUNK + 1)
        self.assertIn('error', self.call('upload', total=1))
        for offset, data in [(1, 'eA=='), (0, '!'), (0, base64.b64encode(bytes(iso.CHUNK + 1)).decode())]:
            self.assertIn('error', self.call('chunk', offset=offset, data=data))
        data = base64.b64encode(bytes(iso.CHUNK)).decode()
        self.assertEqual(self.call('chunk', offset=0, data=data)['job']['size'], iso.CHUNK)
        self.assertEqual(self.call('chunk', offset=iso.CHUNK, data='eA==')['job']['state'], 'verifying')
        self.lib.pending.result(2)
        self.assertEqual(self.call('list'), dict(files=[dict(name='a.iso', size=iso.CHUNK + 1)], job=None))
        self.assertIn('error', self.call('upload', total=1))

    def test_validation(self):
        for name, total in [('../x.iso', 1), ('x.iso', True), ('x.iso', iso.LIMIT + 1)]:
            self.assertIn('error', self.call('upload', name, total=total))
        for url in ['http://example.org/x', 'https://u@host/x', 'https://host:22/x']:
            self.assertIn('error', self.call('download', url=url, sha256=SHA))
        self.assertIn('error', self.call('download', url=URL))

    @patch.object(iso.subprocess, 'check_output', return_value='ext4')
    def test_bad_digest_and_type(self, probe):
        for digest in ['0' * 64, SHA]:
            self.call('upload', total=1, sha256=digest)
            self.call('chunk', offset=0, data='eA==')
            self.lib.pending.result(2)
            self.assertEqual(self.call('list')['job']['state'], 'failed')
            self.assertFalse((iso.LIB / 'a.iso').exists())
        probe.assert_called_once()

    @patch.object(iso.subprocess, 'check_output')
    def test_cancel_and_no_replace(self, probe):
        gate = threading.Event()
        started = threading.Event()
        def wait(*args, **kwargs):
            started.set()
            gate.wait(3)
            return 'udf'
        probe.side_effect = wait
        self.call('upload', total=1)
        self.call('chunk', offset=0, data='eA==')
        self.assertTrue(started.wait(2))
        self.assertEqual(self.call('cancel')['job'], None)
        self.call('upload', total=1)
        gate.set()
        self.lib.pending.result(2)
        self.assertFalse((iso.LIB / 'a.iso').exists())
        (iso.LIB / 'a.iso').write_bytes(b'old')
        self.call('chunk', offset=0, data='eA==')
        self.lib.pending.result(2)
        self.assertEqual((iso.LIB / 'a.iso').read_bytes(), b'old')

    @patch.object(iso.subprocess, 'check_output', return_value='udf')
    @patch.object(iso, 'public_connection')
    def test_download(self, connect, probe):
        response = connect.return_value.getresponse.return_value.__enter__.return_value
        for status, length in [(302, 1), (200, iso.LIMIT + 1), (200, 2), (200, None)]:
            response.status, response.length = status, length
            response.read1.side_effect = [b'x', b'']
            job = self.call('download', url=URL, sha256=SHA)['job']
            self.assertEqual(job, dict(name='a.iso', state='downloading', size=0, total=0))
            self.lib.pending.result(2)
            self.assertEqual((iso.LIB / 'a.iso').exists(), length is None)
        self.assertEqual(connect.call_count, 4)

    def test_public_ip(self):
        for ip in ['127.0.0.1', '169.254.169.254', '10.0.0.1', '224.1.2.3', '100.64.0.1']:
            with patch.object(socket, 'gethostbyname', return_value=ip), self.assertRaises(ValueError):
                iso.public_connection('mirror.example')
        with patch.object(socket, 'gethostbyname', return_value='8.8.8.8') as dns, \
                patch.object(socket, 'socket') as sock, patch.object(iso.ssl, 'create_default_context') as ctx:
            iso.public_connection('mirror.example')
            dns.assert_called_once_with('mirror.example')
            raw = sock.return_value.__enter__.return_value
            raw.connect.assert_called_once_with(('8.8.8.8', 443))
            ctx.return_value.wrap_socket.assert_called_once_with(raw, server_hostname='mirror.example')


if __name__ == '__main__':
    unittest.main()
