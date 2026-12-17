"""puente local de vídeo para el escritorio de alba. nunca abre el perfil habitual."""
import argparse
from io import BytesIO
import re
import socket
import time
from urllib.parse import parse_qs, urlsplit

from PIL import Image, ImageChops, ImageOps
from playwright.sync_api import Error, sync_playwright


def video_id(text):
    url = urlsplit(text)
    if url.scheme == "https" and url.netloc in ("www.youtube.com", "youtube.com", "m.youtube.com") and url.path == "/watch":
        text = parse_qs(url.query).get("v", [""])[0]
    elif url.scheme == "https" and url.netloc == "youtu.be":
        text = url.path[1:]
    if not re.fullmatch("[a-zA-Z0-9_-]{11}", text):
        raise ValueError("usa un enlace público de youtube o su identificador de 11 caracteres")
    return text


def encode(data):
    with Image.open(BytesIO(data)) as image:
        r, g, b = ImageOps.pad(image.convert("RGB"), (240, 135)).split()
    high = ImageChops.add(r.point(lambda x: x & 248), g.point(lambda x: x >> 5))
    low = ImageChops.add(g.point(lambda x: (x & 28) << 3), b.point(lambda x: x >> 3))
    return Image.merge("LA", (high, low)).tobytes()


def capture(page, toggle):
    video = page.locator("video.html5-main-video").first
    if video.evaluate("v => v.readyState < 2 || v.videoWidth === 0", timeout=1500):
        raise ValueError("espera a que el vídeo sea visible en edge")
    if toggle:
        video.evaluate("v => { if (v.paused) v.play().catch(() => {}); else v.pause(); }")
    return encode(video.screenshot(type="jpeg", quality=83, timeout=1800))


def serve(page, allowed, server):
    server.settimeout(0.5)
    last = 0
    print("puente listo. reproduce el vídeo en edge y pulsa f5 en alba.", flush=True)
    while not page.is_closed():
        try:
            conn, _ = server.accept()
        except socket.timeout:
            page.wait_for_timeout(10)
            continue
        with conn:
            conn.settimeout(2)
            try:
                with conn.makefile("rb") as stream:
                    cmd = stream.readline(32)
                if cmd not in (b"ALBA/1 FRAME\n", b"ALBA/1 PAUSE\n"):
                    continue
                time.sleep(max(0, last + 1 / 12 - time.monotonic()))
                last = time.monotonic()
                if video_id(page.url) != allowed:
                    raise ValueError("vuelve al vídeo elegido en edge")
                data = capture(page, cmd == b"ALBA/1 PAUSE\n")
                if video_id(page.url) == allowed:
                    conn.sendall(data)
            except (Error, ValueError, OSError) as exc:
                print("vídeo interrumpido:", str(exc).splitlines()[0], flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("url", nargs="?")
    args = parser.parse_args()
    chosen = video_id((args.url or input("enlace de youtube: ")).strip())
    with socket.socket() as server, sync_playwright() as pw:
        server.bind(("127.0.0.1", 8081))
        server.listen(3)
        browser = pw.chromium.launch(channel="msedge", headless=False)
        try:
            page = browser.new_page(viewport={"width": 1024, "height": 720})
            page.goto("https://www.youtube.com/watch?v=" + chosen, wait_until="domcontentloaded")
            serve(page, chosen, server)
        finally:
            browser.close()


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        pass
    except (ValueError, Error, OSError) as exc:
        raise SystemExit(str(exc))
