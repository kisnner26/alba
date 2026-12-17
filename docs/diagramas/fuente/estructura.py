"""vistas estáticas del núcleo y de los programas de usuario."""
from uml import Diagram, FILL


def grupo(d, x, y, w, h, titulo):
    d.add(f'<path d="M{x},{y}h{w}v{h}h-{w}z m0,0h157v19h-157z" fill="none" stroke="black"/>')
    d.text(x+7, y+14, titulo, size=11, bold=True)


def componentes():
    d = Diagram("cmp", "componentes de alba", 1230, 624)
    grupo(d, 32, 60, 244, 523, "usuario · EL0")
    grupo(d, 334, 60, 554, 523, "núcleo · EL1")
    grupo(d, 952, 60, 246, 523, "máquina virtual")
    for y, title, body in [
        (100, "consola y programas", ["sh, cat, edit, ps", "órdenes y tuberías"]),
        (222, "escritorio", ["desktop y gfx", "ventana, dock y notas"]),
        (344, "clientes de red", ["dns y web", "resolución y cliente tcp"]),
        (466, "biblioteca de usuario", ["user/src/lib.rs", "llamadas al sistema"]),
    ]:
        d.component(49, y, 210, 86, title, body)
    for y in (143, 265, 387):
        d.line([(259, y), (303, y)], dashed=True)
    d.line([(303, 143), (303, 509), (259, 509)], head="open", dashed=True)
    d.text(214, 449, "«usa»", 10, italic=True)
    for y, title, body in [
        (100, "memoria virtual", ["vm, mmu, pmm y heap", "páginas y permisos"]),
        (222, "planificador", ["sched y pipe", "tareas, esperas y flujo"]),
        (344, "excepciones", ["trap y syscall", "validación y despacho"]),
    ]:
        d.component(355, y, 210, 86, title, body)
    d.line([(259, 533), (460, 533), (460, 430)], head="filled")
    d.text(469, 488, "svc", italic=True)
    for y in (222, 344):
        d.line([(460, y), (460, y-36)], head="open", dashed=True)
        d.text(470, y-14, "«usa»", size=10, italic=True)
    for y, service, details, device, via in [
        (100, "archivos y caché", ["fs, fs_v2, cache y blk", "volumen albafs v2"], "virtio-blk", "sectores"),
        (222, "pantalla y entrada", ["gpu e input", "regiones y eventos"], "virtio-gpu e input", "colas"),
        (344, "red", ["net y virtio", "arp, ipv4, udp y tcp"], "virtio-net", "tramas"),
        (466, "interrupciones", ["gic, timer y console", "reloj y consola serie"], "gicv2, timer y uart", "irq"),
    ]:
        d.component(654, y, 214, 86, service, details)
        d.box(970, y, 210, 86, device, "device", {
            100: ["disco de trabajo", "alba-disk.img"],
            222: ["salida gráfica, teclado", "y puntero absoluto"],
            344: ["red de usuario de qemu", "puerta 10.0.2.2"],
            466: ["controlador de irq", "y puerto pl011"],
        }[y])
        cy = y+43
        if y != 466:
            d.line([(868, cy), (970, cy)], head="filled")
        else:
            d.line([(970, cy), (868, cy)], head="filled")
        d.text(919, cy-8, via, anchor="middle")
    d.line([(565, 387), (610, 387), (610, 143), (654, 143)], head="filled")
    for y in (265, 387):
        d.line([(610, y), (654, y)], head="filled")
    d.add('<path d="M591,381 V393" stroke="white" stroke-width="5"/>')
    d.line([(654, 509), (591, 509), (591, 265), (565, 265)], head="open", dashed=True)
    d.text(600, 472, "despierta", 10, italic=True)
    return d


def clases():
    d = Diagram("class", "tareas, memoria y descriptores de alba", 1140, 570)

    def tipo(x, y, name, fields, kind="struct"):
        w = 266
        h = 54 + 19 * len(fields)
        d.add(f'<rect x="{x}" y="{y}" width="{w}" height="{h}" fill="{FILL}" stroke="black"/>')
        d.text(x+133, y+16, "«"+kind+"»", italic=True, anchor="middle")
        d.text(x+133, y+33, name, bold=True, anchor="middle")
        d.line([(x, y+42), (x+w, y+42)])
        for i, field in enumerate(fields):
            d.text(x+13, y+61+19*i, field, size=11)

    tipo(42, 76, "Sched", ["current, idle : Option<Box<Task>>", "ready : VecDeque<Box<Task>>",
         "sleeping : Vec<Box<Task>>", "blocked : Vec<Box<Task>>", "zombies : Vec<Box<Task>>", "next_id : usize"])
    tipo(437, 76, "Task", ["id : usize", "name : [u8; 24]", "cpu, wake : u64", "blocks, wakes : u32",
         "sp, stack : usize", "ttbr : u64"])
    tipo(832, 76, "AddrSpace", ["asid : u16", "ttbr : u64", "stack_pa : usize", "pages : Vec<(usize, usize)>",
         "regions : Vec<(usize, usize, bool)>"])
    tipo(42, 342, "Wait", ["Child(usize), Pipe(usize, usize)", "Network(u64), Input, GraphicalInput",
         "Disk, DiskFree, Fs, Gpu"], "enum")
    tipo(437, 342, "Stream", ["File(OpenFile)", "Pipe(usize)"], "enum")
    tipo(832, 342, "OpenFile", ["entry : NonZeroU64", "offset : u32"])
    for left, right, y, label, count in [
        (308, 437, 151, "gestiona", "0..*"), (703, 832, 151, "space", "0..1"),
        (703, 832, 407, "File", "0..1"),
    ]:
        d.line([(left, y), (right, y)], head="open")
        d.text((left+right)/2, y-10, label, anchor="middle")
        d.text(right-8, y+17, count, size=11, anchor="end")
    for x, dest, label, count in [(487, 175, "wait", "0..1"), (570, 570, "stdio", "0..2"),
                                  (653, 965, "files", "0..16")]:
        d.line([(x, 244), (x, 291), (dest, 291), (dest, 342)], head="open")
        d.text(dest+10, 281, label)
        d.text(dest+10, 331, count, size=11)
    d.text(42, 530, "vista parcial de src/sched.rs y src/vm.rs. cada tarea ocupa una sola posición del planificador a la vez.", italic=True)
    return d
