"""prueba dos imágenes distintas y controles reales a través de slirp."""
import socketserver
import sys
import threading
import gpu


class Frames(socketserver.StreamRequestHandler):
    def handle(self):
        self.request.settimeout(2)
        command = self.rfile.readline(32)
        if command == b"ALBA/1 PAUSE\n":
            self.server.paused = True
        elif command != b"ALBA/1 FRAME\n":
            return
        color = b"\x07\xe0" if self.server.paused else b"\xf8\x00"
        self.wfile.write(color * (240 * 135))


class Server(socketserver.TCPServer):
    allow_reuse_address = True


with Server(("127.0.0.1", 8081), Frames) as server:
    server.paused = False
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        gpu.check(*sys.argv[1:], mode="video")
        assert server.paused
    finally:
        server.shutdown()
print("ok: vídeo en qemu, pausa, cambio de color y salida")
