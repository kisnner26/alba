"""pruebas sin internet del puente con sus dependencias instaladas."""
from io import BytesIO
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools/windows"))
from video import Image, encode, video_id

key = "jNQXAC9IVRw"
for text in (key, "https://youtu.be/" + key, "https://www.youtube.com/watch?v=" + key + "&t=3"):
    assert video_id(text) == key
for text in ("https://youtube.com.ejemplo/watch?v=" + key, "file:///tmp/a", "x", "https://youtu.be/" + key + "/"):
    try:
        video_id(text)
    except ValueError:
        continue
    raise AssertionError(text)
for rgb, value in [((255, 0, 0), 0xf800), ((0, 255, 0), 0x07e0), ((0, 0, 255), 31)]:
    buf = BytesIO()
    Image.new("RGB", (480, 270), rgb).save(buf, "PNG")
    assert encode(buf.getvalue()) == value.to_bytes(2, "big") * 32400
print("ok: enlaces de youtube y canales rgb565")
