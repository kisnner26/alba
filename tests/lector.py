"""prueba local de la frontera entre la máquina virtual y el lector."""
import importlib.util
import socket
import socketserver
import ssl
import sys
import threading
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("lector_alba", sys.argv.pop(1))
reader = importlib.util.module_from_spec(spec)
spec.loader.exec_module(reader)


class Reader(unittest.TestCase):
    def test_parse(self):
        allowed = {"example.org"}
        self.assertEqual(reader.parse(b"ALBA/1 example.org/ruta", allowed), ("example.org", "/ruta"))
        for request in [b"otro.test/", b"example.org:80", b"example.org//otro.test",
                        b"example.org/a?x", b"example.org/\rX", b"admin@example.org"]:
            with self.assertRaises(ValueError):
                reader.parse(b"ALBA/1 " + request, allowed)
        with self.assertRaises(ValueError):
            reader.parse(b"GET / HTTP/1.1", allowed)

    def test_private(self):
        for ip in ("127.0.0.1", "10.0.2.2", "169.254.169.254", "224.0.0.1"):
            with patch.object(socket, "getaddrinfo", return_value=[(0, 0, 0, 0, (ip, 443))]), \
                 patch.object(socket, "socket") as connect:
                with self.assertRaises(ValueError):
                    reader.fetch("example.org", "/")
                connect.assert_not_called()

    def test_html(self):
        page = reader.Page("https://example.org/")
        page.feed('<h1>alba</h1><script>oculto</script><a href="/dos">ir</a>')
        page.close()
        self.assertNotIn("oculto", page.text())
        self.assertIn("[1] https://example.org/dos", page.text())

    def test_certificate_failure(self):
        with socketserver.TCPServer(("127.0.0.1", 0), reader.Handler) as server:
            server.allowed = {"example.org"}
            server.timeout = 3
            with patch.object(reader, "fetch", side_effect=ssl.SSLCertVerificationError()) as fetch:
                worker = threading.Thread(target=server.handle_request)
                worker.start()
                with socket.create_connection(server.server_address, timeout=3) as s:
                    s.sendall(b"ALBA/1 example.org/\n")
                    self.assertEqual(s.makefile("rb").read(), b"error: certificado rechazado\n")
                worker.join(3)
                fetch.assert_called_once_with("example.org", "/")


if __name__ == "__main__":
    unittest.main()
