#!/usr/bin/env python3
"""enlace privado a qemu: arp, dns y tcp sin depender de la red del anfitrión."""
import socket
import struct
import subprocess
import sys
import time
from threading import Timer


def checksum(data):
    if len(data) % 2:
        data += b'\0'
    total = sum(n for n, in struct.iter_unpack('!H', data))
    while total > 65535:
        total = (total & 65535) + (total >> 16)
    return total ^ 65535



def tcp_exchange(receive, send, mac, router, local):
    remote = socket.inet_aton('192.0.2.1')

    def get():
        frame = receive()
        assert frame[:14] == router + mac + b'\x08\x00'
        assert frame[26:34] == local + remote and checksum(frame[14:34]) == 0
        segment = frame[34:]
        assert segment[2:4] == b'\x00P'
        assert checksum(local + remote + struct.pack('!HH', 6, len(segment)) + segment) == 0
        return segment

    syn = get()
    assert syn[13] == 2
    # omitir la primera respuesta obliga a retransmitir con la misma secuencia.
    assert get() == syn
    client = (int.from_bytes(syn[4:8], 'big') + 1) % 2**32
    server = 0xfffffff0

    def reply(seq, flags, data=b''):
        n = 20 + len(data)
        ip = struct.pack('!BBHHHBBH', 69, 0, n + 20, 0, 0, 64, 6, 0) + remote + local
        ip = ip[:10] + struct.pack('!H', checksum(ip)) + ip[12:]
        seg = b'\x00P' + syn[:2] + struct.pack('!IIBBHHH', seq % 2**32, client, 80, flags, 4096, 0, 0) + data
        crc = checksum(remote + local + struct.pack('!HH', 6, n) + seg)
        send(mac + router + b'\x08\x00' + ip + seg[:16] + struct.pack('!H', crc) + seg[18:])

    reply(server, 18)
    server += 1
    req = get()
    assert req[20:].startswith(b'GET /prueba HTTP/1.0\r\nHost: 192.0.2.1\r\n')
    client = (client + len(req) - 20) % 2**32

    def expect_ack():
        ack = get()
        assert ack[13] == 16 and int.from_bytes(ack[8:12], 'big') == server % 2**32

    reply(server + 3, 24, b'fuera')
    expect_ack()
    first = b'HTTP/1.0 200 OK\r\n\r\nparte-'
    reply(server, 24, first)
    server += len(first)
    expect_ack()
    reply(server - len(first), 24, first)
    expect_ack()
    # empieza antes del desbordamiento y aporta solo dos bytes nuevos.
    assert server - 16 < 2**32 <= server
    reply(server - 16, 24, first[-16:] + b'fi')
    server += 2
    expect_ack()
    # el fin se consume una sola vez aunque el prefijo ya haya llegado.
    reply(server - 3, 25, b'-final\x1b\n')
    server += len(b'nal\x1b\n') + 1
    fin = get()
    assert fin[13] == 17 and int.from_bytes(fin[8:12], 'big') == server % 2**32
    client = (client + 1) % 2**32
    reply(server, 16)


def exchange(link, mode):
    router = bytes.fromhex('52550a000202')
    local = socket.inet_aton('10.0.2.15')
    dns = socket.inet_aton('10.0.2.3')

    def read(n):
        data = b''
        while len(data) < n:
            block = link.recv(n - len(data))
            if not block:
                raise RuntimeError('qemu cerró el enlace')
            data += block
        return data

    def receive():
        size, = struct.unpack('!I', read(4))
        assert 42 <= size <= 1514
        return read(size)

    def send(p):
        link.sendall(struct.pack('!I', len(p)) + p)

    def answer_arp(arp):
        mac = arp[6:12]
        assert arp[12:22] == bytes.fromhex('08060001080006040001')
        send(mac + router + arp[12:21] + b'\x02' + router + arp[38:42] + mac + local)
        return mac

    def dns_reply(frame, mac):
        assert frame[:14] == router + mac + b'\x08\x00'
        assert frame[26:34] == local + dns and checksum(frame[14:34]) == 0
        udp = frame[34:]
        assert udp[2:4] == b'\x005'
        assert checksum(local + dns + b'\x00\x11' + udp[4:6] + udp) == 0
        query = udp[8:]
        name = query[13:17]
        assert name in (b'alba', b'beta') and query[12:] == b'\x04' + name + b'\x04test\0\0\x01\0\x01'
        suffix = 1 if name == b'alba' else 2
        port = udp[:2]
        answer = query[:2] + bytes.fromhex('81800001000100000000') + query[12:]
        answer += bytes.fromhex('c00c000100010000003c0004c00002') + bytes([suffix])
        size = len(answer) + 8
        ip = struct.pack('!BBHHHBBH', 69, 0, size + 20, 0, 0, 64, 17, 0) + dns + local
        head = mac + router + b'\x08\x00' + ip[:10] + struct.pack('!H', checksum(ip)) + ip[12:]
        udp = b'\x005' + udp[:2] + struct.pack('!HH', size, 0) + answer
        check = checksum(dns + local + b'\x00\x11' + udp[4:6] + udp)
        valid = head + udp[:6] + struct.pack('!H', check or 65535) + answer
        return name, port, valid

    if mode == 'parallel':
        ports = set()
        for _ in range(2):
            pending = []
            while len(pending) < 2:
                frame = receive()
                if frame[12:14] == b'\x08\x06':
                    answer_arp(frame)
                else:
                    pending.append(dns_reply(frame, frame[6:12]))
            assert {name for name, _, _ in pending} == {b'alba', b'beta'}
            for _, port, _ in pending:
                assert port not in ports
                ports.add(port)
            for _, _, reply in reversed(pending):
                send(reply)
        return

    mac = answer_arp(receive())
    if mode == 'tcp':
        return tcp_exchange(receive, send, mac, router, local)
    name, _, valid = dns_reply(receive(), mac)
    assert name == b'alba'
    # un datagrama dañado no debe desplazar a la respuesta válida.
    send(valid[:-1] + b'\x02')
    if mode == 'delayed':
        time.sleep(0.25)
    if mode != 'lost':
        send(valid)


def test(kernel, disk, mode):
    host, guest = socket.socketpair()
    cmd = ['qemu-system-aarch64', '-machine', 'virt', '-cpu', 'cortex-a72', '-m', '128M',
           '-nographic', '-kernel', kernel, '-global', 'virtio-mmio.force-legacy=false',
           '-drive', f'file={disk},if=none,format=raw,id=d,readonly=on',
           '-device', 'virtio-blk-device,drive=d', '-netdev', f'socket,id=n,fd={guest.fileno()}',
           '-device', 'virtio-net-device,netdev=n']
    with host, guest, subprocess.Popen(cmd, pass_fds=(guest.fileno(),), stdin=subprocess.PIPE,
                                       stdout=subprocess.PIPE) as proc:
        guest.close()
        host.settimeout(8)
        timer = Timer(15, proc.kill)
        timer.start()
        try:
            for line in proc.stdout:
                if b'alba shell.' in line:
                    break
            start = time.monotonic_ns()
            if mode == 'parallel':
                proc.stdin.write(b'nettest\n')
                proc.stdin.flush()
                exchange(host, mode)
                result = b''
                for line in proc.stdout:
                    result += line
                    if b'nettest: ok' in line:
                        break
                assert b'nettest: ok' in result, result
                for record in (b'alba.test 192.0.2.1', b'beta.test 192.0.2.2'):
                    assert result.count(record) == 2, result
                proc.stdin.write(b'\x01x')
                proc.stdin.flush()
                assert proc.wait(timeout=3) == 0
                print('ok: dos rondas dns simultáneas con respuestas invertidas')
                return
            proc.stdin.write(b'web 192.0.2.1 /prueba\necho acabado\n' if mode == 'tcp' else b'dns alba.test\n')
            proc.stdin.flush()
            exchange(host, mode)
            if mode == 'tcp':
                result = b''
                for line in proc.stdout:
                    result += line
                    if line.strip().endswith(b'acabado') and b'echo' not in line:
                        break
                assert result.count(b'parte-final?') == 1 and b'fuera' not in result and b'web:' not in result, result
                proc.stdin.write(b'\x01x')
                proc.stdin.flush()
                assert proc.wait(timeout=3) == 0
                print('ok: tcp con retransmisión, desorden, duplicado y cierre')
                return
            expected = b'dns: tiempo agotado' if mode == 'lost' else b'alba.test 192.0.2.1'
            for line in proc.stdout:
                if expected in line:
                    break
            else:
                raise RuntimeError('no se recibió la respuesta dns esperada')
            elapsed = (time.monotonic_ns() - start) // 1000
            if mode == 'lost':
                if elapsed < 2800000:
                    raise RuntimeError('vencimiento prematuro')
                proc.stdin.write(b'dns alba.test\n')
                proc.stdin.flush()
                exchange(host, 'normal')
                for line in proc.stdout:
                    if b'alba.test 192.0.2.1' in line:
                        break
                else:
                    raise RuntimeError('no se recuperó la red tras el vencimiento')
            print(f'dns {mode}: {elapsed} us de pared')
            proc.stdin.write(b'\x01x')
            proc.stdin.flush()
            assert proc.wait(timeout=3) == 0
        finally:
            timer.cancel()
            if proc.poll() is None:
                proc.kill()


if __name__ == '__main__':
    if len(sys.argv) == 4 and sys.argv[3] == 'parallel':
        test(*sys.argv[1:])
        sys.exit(0)
    for mode in ('normal', 'delayed', 'lost', 'tcp'):
        test(*sys.argv[1:], mode)
    print('ok: dns sobre ipv4 y udp en enlace privado')
