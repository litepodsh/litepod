#!/usr/bin/env python3
"""Biblioteca ISO local: CLI o servicio Unix, sin acceso a Incus."""
import argparse
import base64
from concurrent.futures import ThreadPoolExecutor
import fcntl
import getpass
import hashlib
from http.client import HTTPSConnection
import ipaddress
import json
import os
from pathlib import Path
import re
import socket
import socketserver
import ssl
import subprocess
import tempfile
import threading
import time

LIB = Path('/var/lib/litepod-iso')
SOCKET = Path('/run/litepod-host/iso.sock')
LIMIT = 20 * 1024**3
CHUNK = 512 * 1024
NAME = re.compile(r'[A-Za-z0-9][A-Za-z0-9._-]{0,95}\.iso')


def files():
    return [dict(name=p.name, size=p.stat().st_size) for p in sorted(LIB.glob('*.iso'))
            if NAME.fullmatch(p.name) and not p.is_symlink() and p.is_file()]


def public_connection(host):
    # Resolve once. Keep the hostname for Host, TLS SNI and certificate checks.
    ip = ipaddress.IPv4Address(socket.gethostbyname(host))
    if not ip.is_global or ip.is_multicast or ip.is_reserved or ip in ipaddress.ip_network('192.0.0.0/24'):
        raise ValueError('IP no pública')
    context = ssl.create_default_context()
    conn = HTTPSConnection(host, timeout=20, context=context)
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as raw:
        raw.settimeout(20)
        raw.connect((str(ip), 443))
        conn.sock = context.wrap_socket(raw, server_hostname=host)
    return conn


class Transfer:
    def __init__(self, request):
        self.name = request['name']
        self.target = LIB / self.name
        if os.path.lexists(self.target):
            raise ValueError('La ISO ya existe')
        downloading = request['action'] == 'download'
        self.digest = request.get('sha256')
        if downloading or self.digest is not None:
            if not isinstance(self.digest, str) or not re.fullmatch('[a-fA-F0-9]{64}', self.digest):
                raise ValueError('SHA-256 inválido')
        self.size = 0
        self.total = 0
        if downloading:
            url = request.get('url')
            if not isinstance(url, str) or not re.fullmatch(r'https://[a-zA-Z0-9.-]+/[!-~]+', url) or any(c in url for c in '\\"#'):
                raise ValueError('Usa una URL HTTPS directa sin credenciales ni fragmento')
            self.host, self.path = url[8:].split('/', 1)
            self.state = 'downloading'
        else:
            self.total = request.get('total')
            if type(self.total) is not int or not 0 < self.total <= LIMIT:
                raise ValueError('Tamaño inválido')
            self.state = 'uploading'
        with tempfile.NamedTemporaryFile(dir=LIB, prefix='.iso-part-', delete=False) as tmp:
            self.part = Path(tmp.name)

    def append(self, data):
        if not 0 < len(data) <= CHUNK or self.size + len(data) > (self.total or LIMIT):
            raise ValueError('Tamaño de bloque inválido')
        # Never recreate a cancelled transfer's file.
        with self.part.open('r+b') as out:
            out.seek(self.size)
            out.write(data)
        self.size += len(data)

    def download(self):
        deadline = time.monotonic() + 7200
        conn = public_connection(self.host)
        try:
            conn.request('GET', '/' + self.path)
            with conn.getresponse() as response:
                if response.status != 200:
                    raise ValueError('Se requiere HTTP 200 sin redirecciones')
                if response.length is not None:
                    if not 0 < response.length <= LIMIT:
                        raise ValueError('Tamaño inválido')
                    self.total = response.length
                while self.part.exists():
                    if time.monotonic() > deadline:
                        raise TimeoutError
                    data = response.read1(CHUNK)
                    if not data:
                        break
                    self.append(data)
                if not self.size or (self.total and self.size != self.total):
                    raise ValueError('Descarga incompleta')
        finally:
            conn.close()

    def verify(self):
        if self.digest:
            digest = hashlib.sha256()
            with self.part.open('rb') as src:
                while data := src.read(CHUNK):
                    if not self.part.exists():
                        raise InterruptedError
                    digest.update(data)
            if digest.hexdigest() != self.digest.lower():
                raise ValueError('SHA-256 no coincide')
        kind = subprocess.check_output(['blkid', '-p', '-s', 'TYPE', '-o', 'value', str(self.part)],
                                       text=True, timeout=30)
        if kind.strip() not in ('iso9660', 'udf'):
            raise ValueError('No es una imagen ISO/UDF')


class Library:
    def __init__(self):
        self.job = None
        self.lock = threading.Lock()
        self.worker = ThreadPoolExecutor(max_workers=1)

    def finish(self, job):
        try:
            with self.lock:
                if self.job is not job:
                    return
            if job.state == 'downloading':
                job.download()
            with self.lock:
                if self.job is not job:
                    return
                job.state = 'verifying'
            job.verify()
            with self.lock:
                if self.job is job:
                    os.link(job.part, job.target)  # atomic, never replaces an existing ISO
                    self.job = None
        except Exception:
            # Never expose signed URLs or local paths to the client.
            with self.lock:
                job.state = 'failed'
        finally:
            job.part.unlink(missing_ok=True)

    def handle(self, req):
        with self.lock:
            if not isinstance(req, dict):
                raise ValueError('Solicitud inválida')
            action = req.get('action')
            name = req.get('name')
            job = self.job
            if action != 'list' and (not isinstance(name, str) or not NAME.fullmatch(name)):
                raise ValueError('Nombre .iso inválido')
            if action in ('upload', 'download'):
                if job and job.state != 'failed':
                    raise ValueError('Ya hay una transferencia')
                self.job = Transfer(req)
                if action == 'download':
                    self.pending = self.worker.submit(self.finish, self.job)
            elif action in ('cancel', 'chunk'):
                if not job or job.name != name:
                    raise ValueError('Transferencia no encontrada')
                if action == 'cancel':
                    if job.state in ('downloading', 'verifying'):
                        self.pending.cancel()
                    job.part.unlink(missing_ok=True)
                    self.job = None
                else:
                    if job.state != 'uploading' or type(req.get('offset')) is not int or req['offset'] != job.size:
                        raise ValueError('Bloque fuera de orden')
                    if not isinstance(req.get('data'), str):
                        raise ValueError('Faltan datos')
                    job.append(base64.b64decode(req['data'], validate=True))
                    if job.size == job.total:
                        job.state = 'verifying'
                        self.pending = self.worker.submit(self.finish, job)
            elif action != 'list':
                raise ValueError('Acción inválida')
            job = self.job
            return dict(files=files(), job=job and dict(name=job.name, size=job.size,
                                                        total=job.total, state=job.state))


class Handler(socketserver.StreamRequestHandler):
    timeout = 5

    def handle(self):
        try:
            line = self.rfile.readline(704 * 1024)
            if not line.endswith(b'\n'):
                raise ValueError('Línea inválida')
            result = self.server.library.handle(json.loads(line))
        except (ValueError, RecursionError) as exc:
            result = dict(error=str(exc))
        except OSError:
            result = dict(error='Error de entrada/salida')
        self.wfile.write(json.dumps(result).encode() + b'\n')


def serve():
    SOCKET.parent.mkdir(exist_ok=True)
    SOCKET.unlink(missing_ok=True)
    with socketserver.UnixStreamServer(str(SOCKET), Handler) as server:
        SOCKET.chmod(0o600)
        server.library = Library()
        server.serve_forever()


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description='Biblioteca de ISO del servidor')
    commands = parser.add_subparsers(dest='action', required=True)
    commands.add_parser('list')
    commands.add_parser('serve')
    add = commands.add_parser('download')
    add.add_argument('name')
    add.add_argument('sha256')
    args = parser.parse_args()
    os.umask(0o077)
    LIB.mkdir(exist_ok=True)
    try:
        if args.action != 'list':
            lock = (LIB / '.download.lock').open('a')
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            for partial in LIB.glob('.iso-part-*'):
                partial.unlink()
            if args.action == 'serve':
                serve()
            else:
                library = Library()
                library.handle(dict(vars(args), url=getpass.getpass('URL HTTPS directa (oculta): ')))
                library.worker.shutdown()
                if library.job:
                    parser.exit(1, 'Falló la descarga o la verificación\n')
        for item in files():
            print(f"{item['name']}\t{item['size']:,} bytes")
    except (OSError, ValueError) as error:
        parser.exit(1, f'{error}\n')
