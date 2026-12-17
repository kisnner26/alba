#!/usr/bin/env python3
"""empaqueta una compilacion existente para probar alba con qemu en windows."""
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

root = Path(__file__).resolve().parent.parent
files = {
    "alba.bin": root / "target/aarch64-unknown-none-softfloat/release/alba.bin",
    "alba-fabrica.img": root / "target/alba-windows.img",
    "video.py": root / "tools/windows/video.py",
    "requirements-video.txt": root / "tools/windows/requirements-video.txt",
    "preparar-video.cmd": root / "tools/windows/preparar-video.cmd",
    "youtube.cmd": root / "tools/windows/youtube.cmd",
    "iniciar-alba.cmd": root / "tools/windows/iniciar-alba.cmd",
    "restaurar-disco.cmd": root / "tools/windows/restaurar-disco.cmd",
    "lector.py": root / "tools/windows/lector.py",
    "LEEME.txt": root / "tools/windows/LEEME.txt",
}
out = root / "target/alba-v0.1-windows-qemu.zip"
for source in files.values():
    if not source.is_file():
        raise SystemExit(f"falta {source}; ejecuta make windows")
with ZipFile(out, "w", ZIP_DEFLATED) as archive:
    for name, source in files.items():
        if source.suffix in {".cmd", ".txt"}:
            # read_text normaliza los finales existentes antes de generar crlf.
            content = source.read_text(encoding="utf-8")
            archive.writestr(name, content.replace("\n", "\r\n").encode("utf-8"))
        else:
            archive.write(source, name)
print(out)
