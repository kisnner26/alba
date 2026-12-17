from uml import Diagram


def despliegue():
    d = Diagram("deployment", "despliegue previsto de alba en la dell", 1130, 500)
    d.node3d(48, 92, 226, 114, "dell g15 5515", "device",
             ["windows x86-64", "«artifact» iniciar-alba.cmd", "«artifact» alba.log"])
    d.node3d(48, 310, 226, 100, "memoria usb", "device",
             ["«artifact» alba.bin", "«artifact» alba-disk.img"])
    d.node3d(420, 92, 252, 114, "qemu · máquina virt", "execution environment",
             ["cortex-a72 emulado · 128 mib", "alba arm64 · consola y escritorio", "virtio · disco, gráficos, entrada y red"])
    d.node3d(420, 310, 252, 100, "lector opcional en windows", "execution environment",
             ["«artifact» lector.py · python 3", "127.0.0.1:8080 · valida el certificado"])
    d.node3d(844, 92, 228, 114, "resolvedor de qemu", "execution environment",
             ["10.0.2.3 · red de usuario", "usa el resolvedor del anfitrión"])
    d.node3d(844, 310, 228, 100, "servidor web público", "external system",
             ["http directo desde alba", "https mediante el lector"])
    d.line([(284, 149), (420, 149)], head="open")
    d.label(352, 140, "inicia")
    d.line([(284, 352), (350, 352), (350, 186), (420, 186)], head="open")
    d.label(350, 265, "imagen y disco")
    d.line([(682, 149), (844, 149)], head="open")
    d.label(763, 140, "dns · udp 53")
    d.line([(682, 186), (764, 186), (764, 331), (844, 331)], head="open")
    d.label(764, 252, "http · tcp 80")
    d.line([(546, 206), (546, 300)], head="open")
    d.label(546, 248, "10.0.2.2:8080")
    d.label(546, 266, "sin cifrar")
    d.line([(682, 383), (844, 383)], head="open")
    d.label(763, 374, "https · tcp 443")
    d.text(48, 462, "pruebas realizadas en qemu sobre macos. falta validar el lanzador en la dell con windows.", size=11, italic=True)
    return d


def casos():
    d = Diagram("uc", "casos de uso de alba", 910, 700)
    d.add('<rect x="248" y="48" width="397" height="616" fill="none" stroke="#000" stroke-width="1.2"/>')
    d.text(446, 73, "alba · escritorio y consola", anchor="middle", bold=True)
    d.actor(108, 333, "")
    d.text(94, 419, "persona usuaria", anchor="middle", bold=True)
    d.actor(787, 542, "lector del anfitrión")
    d.text(787, 640, "(opcional)", anchor="middle", size=11)
    items = [
        ("usar el escritorio", "mover el panel y cambiar de vista"),
        ("editar y guardar notas", "f3 · abrir, f4 · guardar"),
        ("gestionar archivos", "crear, copiar, renombrar y borrar"),
        ("ejecutar programas", "argumentos, redirecciones y tuberías"),
        ("consultar recursos", "procesos, memoria y actividad"),
        ("comprobar la red", "puerta de enlace y resolución dns"),
        ("consultar una página http", "cabeceras y contenido en consola"),
        ("leer una página https pública", "texto mediante el lector local"),
    ]
    for i, lines in enumerate(items):
        y = 118 + i * 72
        d.ellipse(446, y, 152, 28, lines)
        d.line([(124, 360), (294, y)])
    d.line([(598, 622), (687, 622), (687, 569), (771, 569)])
    return d
