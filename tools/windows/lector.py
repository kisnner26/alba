"""lector opcional para qemu. tls termina en el anfitrión y solo se leen páginas públicas."""
import argparse
from html.parser import HTMLParser
from http.client import HTTPException, HTTPResponse
import ipaddress
import re
import socket
import socketserver
import ssl
import textwrap
import unicodedata
from urllib.parse import urljoin

MAX = 512 * 1024
LABEL = re.compile(r'[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?')


def domain(name):
    name = name.lower()
    if (len(name) > 253 or '.' not in name or not name.split('.')[-1].isalpha()
            or not all(LABEL.fullmatch(label) for label in name.split('.'))):
        raise ValueError('dominio invalido')
    return name


def parse(line, allowed):
    method, address = line.decode('ascii').split(' ', 1)
    host, _, path = address.partition('/')
    host = domain(host)
    if method != 'ALBA/1' or host not in allowed:
        raise ValueError('dominio no autorizado en el anfitrion')
    if any(not 33 <= ord(c) < 127 or c in '#?\\' for c in path) or path.startswith('/'):
        raise ValueError('solo rutas publicas sin parametros')
    return host, '/' + path


class Page(HTMLParser):
    hidden = {'script', 'style', 'template', 'noscript', 'svg'}
    blocks = {'title', 'p', 'h1', 'h2', 'h3', 'div', 'br', 'li', 'tr', 'article'}

    def __init__(self, url):
        super().__init__()
        self.url = url
        self.skip = None
        self.parts = []
        self.links = []

    def handle_starttag(self, tag, attrs):
        if self.skip:
            return
        if tag in self.hidden:
            self.skip = tag
        elif tag in self.blocks:
            self.parts.append('\n')
        elif tag == 'a' and len(self.links) < 12:
            href = dict(attrs).get('href')
            if href and len(href) < 256:
                url = urljoin(self.url, href)
                if url.startswith('https://') and url not in self.links:
                    self.links.append(url)
                    self.parts.append(f' [{len(self.links)}] ')

    def handle_endtag(self, tag):
        if self.skip == tag:
            self.skip = None
        elif not self.skip and tag in self.blocks:
            self.parts.append('\n')

    def handle_data(self, data):
        if not self.skip:
            self.parts.append(re.sub(r'\s+', ' ', data))

    def text(self):
        lines = [textwrap.fill(x.strip(), 76) for x in ''.join(self.parts).splitlines() if x.strip()]
        lines.extend(f'[{n}] {url}' for n, url in enumerate(self.links, 1))
        return '\n'.join(lines)


def fetch(host, path):
    # resolver una vez, conectar a la ip comprobada y autenticar el nombre original.
    addr = socket.getaddrinfo(host, 443, socket.AF_INET, socket.SOCK_STREAM)[0][4]
    ip = ipaddress.ip_address(addr[0])
    if not ip.is_global or ip.is_multicast:
        raise ValueError('destino no publico')
    context = ssl.create_default_context()
    with socket.socket() as raw:
        raw.settimeout(6)
        raw.connect(addr)
        with context.wrap_socket(raw, server_hostname=host) as tls:
            tls.sendall((f'GET {path} HTTP/1.0\r\nHost: {host}\r\nConnection: close\r\n'
                         'Accept-Encoding: identity\r\nUser-Agent: alba-reader/1\r\n\r\n').encode('ascii'))
            with HTTPResponse(tls) as response:
                response.begin()
                if response.status != 200:
                    return f'http {response.status} (sin seguir redirecciones)'
                mime = response.headers.get_content_type()
                if mime not in ('text/html', 'text/plain') or response.getheader('Content-Encoding', 'identity') != 'identity':
                    raise ValueError('formato no soportado')
                data = response.read(MAX + 1)
                if len(data) > MAX or response.length:
                    raise ValueError('pagina incompleta o mayor de 512 kib')
                body = data.decode('utf-8', 'replace')
    if mime == 'text/plain':
        return body
    page = Page('https://' + host + path)
    page.feed(body)
    page.close()
    return page.text()


class Handler(socketserver.StreamRequestHandler):
    timeout = 6

    def handle(self):
        try:
            line = self.rfile.readline(441)
            if len(line) > 440 or not line.endswith(b'\n'):
                raise ValueError('peticion invalida')
            host, path = parse(line[:-1], self.server.allowed)
            result = fetch(host, path)
        except ssl.SSLCertVerificationError:
            result = 'error: certificado rechazado'
        except (OSError, HTTPException, UnicodeError):
            result = 'error: fallo de red o tls'
        except ValueError as exc:
            result = 'error: ' + str(exc)
        data = unicodedata.normalize('NFKD', result).encode('ascii', 'ignore')
        if len(data) > 48000:
            data = data[:48000] + b'\n[texto recortado]'
        self.wfile.write(data + b'\n')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('dominios', nargs='+', type=domain)
    args = parser.parse_args()
    with socketserver.TCPServer(('127.0.0.1', 8080), Handler) as server:
        server.allowed = set(args.dominios)
        print('lector local de alba activo. cerrar con ctrl+c.', flush=True)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass
