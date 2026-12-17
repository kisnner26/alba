#!/usr/bin/env python3
"""enlace privado a qemu: arp y dns sin depender de la red del anfitrión."""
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

    arp = receive()
    mac = arp[6:12]
    assert arp[12:22] == bytes.fromhex('08060001080006040001')
    send(mac + router + arp[12:21] + b'\x02' + router + arp[38:42] + mac + local)
    frame = receive()
    assert frame[:14] == router + mac + b'\x08\x00'
    assert frame[26:34] == local + dns and checksum(frame[14:34]) == 0
    udp = frame[34:]
    assert udp[2:4] == b'\x005'
    assert checksum(local + dns + b'\x00\x11' + udp[4:6] + udp) == 0
    query = udp[8:]
    assert query[12:] == b'\x04alba\x04test\0\0\x01\0\x01'
    answer = query[:2] + bytes.fromhex('81800001000100000000') + query[12:]
    answer += bytes.fromhex('c00c000100010000003c0004c0000201')
    size = len(answer) + 8
    ip = struct.pack('!BBHHHBBH', 69, 0, size + 20, 0, 0, 64, 17, 0) + dns + local
    head = mac + router + b'\x08\x00' + ip[:10] + struct.pack('!H', checksum(ip)) + ip[12:]
    udp = b'\x005' + udp[:2] + struct.pack('!HH', size, 0) + answer
    check = checksum(dns + local + b'\x00\x11' + udp[4:6] + udp)
    valid = head + udp[:6] + struct.pack('!H', check or 65535) + answer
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
            proc.stdin.write(b'dns alba.test\n')
            proc.stdin.flush()
            exchange(host, mode)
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
    for mode in ('normal', 'delayed', 'lost'):
        test(*sys.argv[1:], mode)
    print('ok: dns sobre ipv4 y udp en enlace privado')
