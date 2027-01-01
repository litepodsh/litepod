import socket
from bootstrap import pair


def udp():
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.bind(('127.0.0.1', 0))
    s.settimeout(2)
    return s


exe = 'target/release/litepod-relay'
with udp() as a, udp() as b, udp() as service, udp() as second:
    with udp() as wg, udp() as listener, udp() as other:
        endpoint = '127.0.0.1:%d' % wg.getsockname()[1]
        extra = other.getsockname()
        public = listener.getsockname()
    panel = [exe, 'panel', endpoint, '127.0.0.1:%d' % public[1], '127.0.0.1:%d' % extra[1]]
    agent = [exe, 'agent', endpoint, str(service.getsockname()[1]), str(second.getsockname()[1])]
    with pair(panel, agent):
        service.settimeout(0.1)
        for _ in range(30):
            a.sendto(b'ready', public)
            try:
                assert service.recv(2048) == b'ready'
                break
            except socket.timeout:
                continue
        else:
            raise TimeoutError('agent not ready')
        service.settimeout(2)
        a.sendto(b'x' * 1093, public)
        for _ in range(100):
            a.sendto(b'a', public)
            b.sendto(b'b' * 1092, public)
            replies = [service.recvfrom(2048) for _ in range(2)]
            for packet, addr in reversed(replies):
                service.sendto(packet, addr)
            assert a.recv(2048) == b'a'
            assert b.recv(2048) == b'b' * 1092
            a.sendto(b'other', extra)
            packet, addr = second.recvfrom(2048)
            assert packet == b'other'
            second.sendto(packet, addr)
            assert a.recvfrom(2048) == (packet, extra)
        print('300 replies OK')
