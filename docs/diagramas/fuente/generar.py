"""regenera las vistas uml con python 3 y librsvg."""
from pathlib import Path
import subprocess

from entorno import despliegue, casos
from estructura import componentes, clases
from secuencias import arranque, dns
from estados import tareas, volumen

VISTAS = (componentes, despliegue, arranque, clases, tareas, volumen, dns, casos)


def main():
    destino = Path(__file__).resolve().parents[1]
    for i, vista in enumerate(VISTAS, 1):
        svg = destino / f"{i:02d}-{vista.__name__}.svg"
        svg.write_text(vista().svg() + "\n", encoding="utf-8")
        subprocess.run(["rsvg-convert", "-z", "2", "-o", svg.with_suffix(".png"), svg], check=True)
        print(svg.name)


if __name__ == "__main__":
    main()
