# alba · arquitectura en ocho diagramas

empieza por los componentes para ubicar el código. el despliegue muestra qué ejecuta el anfitrión y qué ocurre dentro de alba. las secuencias siguen dos recorridos concretos. cada vista enlaza el código que la sustenta.

| vista | pregunta | archivos |
|---|---|---|
| 01 · componentes | ¿qué cruza la frontera entre el0 y el1? | [svg](01-componentes.svg) · [png](01-componentes.png) |
| 02 · despliegue | ¿dónde se ejecuta cada parte al probar la usb? | [svg](02-despliegue.svg) · [png](02-despliegue.png) |
| 03 · arranque | ¿cómo llega la primera orden a la shell? | [svg](03-arranque.svg) · [png](03-arranque.png) |
| 04 · clases | ¿qué conserva el kernel de cada proceso? | [svg](04-clases.svg) · [png](04-clases.png) |
| 05 · estados de tarea | ¿qué vuelve a poner una tarea en la cola? | [svg](05-tareas.svg) · [png](05-tareas.png) |
| 06 · estados de escritura | ¿cuándo queda confirmada una modificación? | [svg](06-volumen.svg) · [png](06-volumen.png) |
| 07 · resolución dns | ¿cómo despierta una respuesta al proceso correcto? | [svg](07-dns.svg) · [png](07-dns.png) |
| 08 · casos de uso | ¿qué se puede hacer desde el escritorio o la consola? | [svg](08-casos.svg) · [png](08-casos.png) |

## 01 · componentes

los programas usan [la biblioteca de usuario](../../user/src/lib.rs) para invocar al núcleo mediante `svc`. [el despachador](../../src/syscall.rs) selecciona la operación. las flechas discontinuas indican dependencias y las continuas muestran vías de comunicación.

![componentes de alba](01-componentes.png)

## 02 · despliegue

el [lanzador](../../tools/windows/iniciar-alba.cmd) prepara una copia de trabajo en la carpeta de la usb. es una configuración prevista para windows. el [lector](../../tools/windows/lector.py) termina tls en el anfitrión y el tramo local viaja sin cifrar. usar solo páginas públicas.

![despliegue de alba en qemu](02-despliegue.png)

## 03 · arranque

[el inicio](../../src/main.rs) prepara la máquina y monta el disco. [el cargador](../../src/vm.rs) separa código y datos antes de entrar en modo usuario. esta secuencia representa el arranque por consola sin pantalla gráfica.

![secuencia de arranque](03-arranque.png)

## 04 · clases

las clases representan estructuras y enumeraciones de rust. se muestran campos seleccionados de [sched](../../src/sched.rs) y [vm](../../src/vm.rs). una tarea del kernel puede carecer de espacio de usuario.

![modelo de tareas y memoria](04-clases.png)

## 05 · estados de tarea

[el planificador](../../src/sched.rs) distingue las esperas con plazo de los bloqueos sin plazo. una respuesta de red puede adelantar el vencimiento. [el temporizador](../../src/timer.rs) se desarma cuando no hay trabajo pendiente que lo requiera.

![ciclo de vida de una tarea](05-tareas.png)

## 06 · estados de escritura

[albafs v2](../../src/fs_v2.rs) publica cambios mediante un banco alterno. la comprobación de los metadatos durante el montaje no cubre el contenido de los archivos. véase el [formato de disco](../albafs.md).

![escritura y confirmación en albafs](06-volumen.png)

## 07 · resolución dns

[el cliente](../../user/src/resolve.rs) obtiene la dirección de la puerta de enlace antes de consultar el nombre. [la interfaz de red](../../src/net.rs) separa hasta dos procesos por propietario y puerto. el diagrama sigue uno de ellos cuando las respuestas llegan después del bloqueo.

![secuencia de consulta dns](07-dns.png)

## 08 · casos de uso

[el escritorio](../../user/src/bin/desktop.rs) permite editar notas. los programas de archivos, diagnóstico y lectura web se invocan desde [la consola](../../user/src/bin/sh.rs). la lectura de páginas es textual.

![funciones disponibles](08-casos.png)

## edición y reproducción

desde la raíz del repositorio, con python 3 y `rsvg-convert` de librsvg en el path, ejecuta:

    python3 -B docs/diagramas/fuente/generar.py

las vistas se editan en [estructura](fuente/estructura.py), [entorno](fuente/entorno.py), [secuencias](fuente/secuencias.py) y [estados](fuente/estados.py). el generador exporta svg y png a doble escala. las primitivas gráficas se adaptaron del [generador de sap-uam-weil](https://github.com/kisnner26/sap-uam-weil/blob/main/docs/diagramas/fuente/uml.py). los archivos no requieren enterprise architect.
