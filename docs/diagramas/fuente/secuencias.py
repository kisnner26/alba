"""secuencias de alba para la máquina virt de qemu."""
from uml import Diagram


def _secuencia(titulo, nombres, pasos, nota):
    xs = [100 + 224 * i for i in range(len(nombres))]
    y = 120
    fin = y + sum(49 if a == b else 34 for a, b, *_ in pasos)
    d = Diagram("sd", titulo, xs[-1] + 100, fin + 43)
    for x, nombre in zip(xs, nombres):
        d.lifeline(x, 50, fin - 5, nombre)
    for i, (a, b, texto, *retorno) in enumerate(pasos, 1):
        rotulo = f"{i}: {texto}"
        if a == b:
            d.selfmsg(xs[a], y, rotulo)
            y += 49
        else:
            d.message(xs[a], xs[b], y, rotulo, ret=bool(retorno))
            y += 34
    d.text(38, fin + 20, nota, size=11, italic=True)
    return d


def arranque():
    return _secuencia("arranque y ejecución de la shell", [
        "qemu virt", "inicio EL1", "memoria", "albafs y disco", "planificador", "shell EL0",
    ], [
        (0, 1, "inicia _start con el DTB en x0"),
        (1, 1, "pila, bss y kmain"),
        (1, 2, "configura MMU y páginas físicas"),
        (1, 2, "reserva la región del DTB"),
        (1, 3, "inicia virtio-blk y monta albafs"),
        (3, 1, "volumen disponible", True),
        (1, 1, "vectores, GIC, reloj y consola"),
        (1, 4, "inicializa la tarea de reposo"),
        (1, 4, 'exec("sh")'),
        (4, 3, 'read_exec("sh")'),
        (3, 4, "ejecutable ELF", True),
        (4, 2, "valida el ELF, mapea segmentos y prepara la pila"),
        (2, 4, "espacio de direcciones, entrada y argumentos", True),
        (4, 4, "encola la tarea de usuario"),
        (4, 1, "pid de la shell", True),
        (1, 3, "habilita la IRQ del disco"),
        (1, 1, "desenmascara las IRQ"),
        (1, 4, "cede la CPU con yield_now"),
        (4, 5, "cambia de contexto y entra por eret"),
        (5, 1, "escribe el saludo y el indicador alba> por la consola serie"),
        (5, 1, "solicita la primera línea de entrada"),
    ], "ruta normal con disco válido, sin GPU ni funciones de prueba. la carga inicial de la shell precede a la activación de la IRQ del disco.")


def dns():
    pasos = [(0, 0, "prepara la pregunta A")]
    for arp in (True, False):
        pasos.extend([
            (0, 1, "svc 29 · consulta ARP" if arp else "svc 30 · envía la pregunta DNS"),
            (1, 2, "solicita la MAC de la puerta" if arp else "envía el datagrama IPv4 / UDP"),
            (2, 5, "publica TX y notifica al dispositivo"),
            (2, 1, "token de operación", True),
            (1, 0, "token", True),
            (0, 1, "svc 31 · espera con token"),
            (1, 2, "comprueba si sigue pendiente"),
            (2, 3, "espera hasta 2 ticks" if arp else "espera hasta 30 ticks"),
            (5, 4, "IRQ de recepción"),
            (4, 2, "despacha la IRQ de virtio-net"),
            (2, 2, "valida la respuesta ARP" if arp else "valida IPv4, UDP e id DNS"),
            (2, 3, "marca el token para despertar"),
            (2, 4, "repone RX y retorna", True),
            (4, 3, "replanifica tras el EOI"),
            (1, 0, "retorna de la espera", True),
            (0, 1, "svc 29 · comprueba la puerta" if arp else "svc 30 · lee la respuesta"),
            (1, 2, "consulta el token del proceso"),
            (2, 1, "puerta resuelta" if arp else "copia el mensaje al búfer", True),
            (1, 0, "éxito" if arp else "longitud de la respuesta", True),
        ])
    pasos.append((0, 0, "valida y muestra la IPv4"))
    return _secuencia("resolución dns con espera por interrupción", [
        "cliente dns", "llamadas EL1", "red del kernel", "planificador", "GIC y excepciones", "virtio-net / qemu",
    ], pasos, "caso exitoso con TX libre y respuestas posteriores al bloqueo. se omiten las IRQ de transmisión. un tick equivale a 100 ms.")
