# alba · informe técnico inicial

## alcance

revisión de ingeniería del 16 de diciembre de 2026. punto de partida `388e6f3`, con 151 commits alcanzables y dns preparado en el worktree. se revisaron historia reciente, contratos de arranque y memoria, planificador, interrupciones, almacenamiento, entrada, red, escritorio, herramientas, documentación y ci. es una auditoría inicial por subsistemas. quedan pendientes revisión línea a línea, verificación de todas las invariantes de memoria y evaluación independiente de seguridad.

el kernel y los binarios de usuario son rust sin biblioteca estándar sobre aarch64. los dos archivos de bloqueo contienen solo los paquetes propios. rust, enlazador, python, shell y qemu son herramientas de construcción o ensayo. el kernel usa arranque propio y el modelo de máquina virtual `virt`.

~~~text
el0   sh / dns / desktop / programas elf
             | svc                 | framebuffer asignado
el1   syscall -> sched <-----------+--- gic / timer
                 |  |                  | irq
                 |  +-- vm / mmu / pmm / heap
                 +----- fs / albafs / caché / blk
                 +----- net / gpu / input
                           | virtio mmio y colas dma
qemu  virt · cortex-a72 · 128 mib · un núcleo
~~~

## línea base y evolución

macos arm64, rustc 1.100.0, qemu 11.1.3 tcg, perfil release. una muestra por revisión de `tools/medir.sh --check` dentro de la batería. `-icount shift=0,sleep=on` y disco de solo lectura para la medida. tiempos del contador del huésped bajo reloj emulado.

| medición | 388e6f3 base | 9ce1990 dns | dba0f08 espera por irq |
|---|---:|---:|---:|
| kernel plano, bytes | 61712 | 62240 | 62240 |
| disco mínimo, bytes | 121344 | 131072 | 131072 |
| ram ocupada o reservada en consola, bytes | 1974272 | 1974272 | 1974272 |
| llegada a la shell, µs | 2257 | 2229 | 2320 |
| lanzar echo frío / caliente, µs | 34 / 29 | 34 / 29 | 34 / 30 |
| irq de timer en un segundo de reposo | 0 | 0 | 0 |

el disco mínimo se calcula con el contenido preparado por mkfs. el archivo distribuido reserva 1 mib. el arranque de la última revisión aumentó 91 µs frente a la anterior y quedó dentro de 2417 µs. esta muestra no permite atribuir causalidad. la ram de consola excluye el uso posterior del framebuffer y la página dma que solicita la red al activarse. los presupuestos existentes se conservaron. dns tiene límite propio de 9954 bytes.

## experimento de espera de red

problema observado en `9ce1990`. el cliente dormía dos ticks para arp y esperaba otros dos antes de consultar dns. si la respuesta tardaba más, repetía la comprobación tras ocho y veinte ticks. el paquete podía estar disponible con la tarea aún dormida.

en `dba0f08` el cliente registra la espera por secuencia con un plazo en la cola de durmientes existente. comprueba el estado con interrupciones enmascaradas en el único núcleo y suelta la referencia al dispositivo antes de bloquear. una respuesta aceptada adelanta el vencimiento a cero y solicita replanificación después del eoi. la misma ruta retira la tarea por respuesta o vencimiento. no hay una segunda cola de tareas de red. el coste de buscar el token es lineal en el número de tareas dormidas.

| reloj monotónico del host, µs | cinco ejecuciones en orden | mediana |
|---|---|---:|
| 9ce1990 | 395750, 397044, 392614, 399587, 397009 | 397009 |
| dba0f08 | 3676, 3948, 3865, 3840, 3946 | 3865 |

medición desde antes de escribir `dns alba.test` en la consola hasta leer la línea con la ipv4. cada ejecución arranca qemu nuevo y mide después del saludo de la shell. se utilizó el mismo emisor de prueba local por socketpair con respuesta inmediata y un datagrama dañado previo. se instrumentó externamente el ensayo inicial con `time.monotonic_ns()`. la versión actual de `tests/dns.py` incluye ese cronómetro. intervienen la planificación del host, la consola, la carga del ejecutable y la emulación. la muestra pequeña y secuencial no caracteriza la latencia de internet.

### reproducción

~~~sh
make build disk
./tools/medir.sh --check
kernel=target/aarch64-unknown-none-softfloat/release/alba.bin
for i in 1 2 3 4 5; do
    python3 tests/dns.py "$kernel" target/alba-disk.img
done
./tests/boot.sh
./tests/package.sh
~~~

para comparar el código anterior, usar otra copia limpia de `9ce1990` con el script de `dba0f08` y tomar solo el caso `normal`. la batería completa de `dba0f08` registró 3993 µs en respuesta inmediata, 260590 µs al retrasar 250 ms y 2993853 µs al omitir la respuesta válida. después del vencimiento se resolvió otra consulta en la misma sesión. el entorno privado proporciona un servidor de prueba. por separado se observó una respuesta real al consultar `example.org` mediante el resolvedor de qemu. falta validar en windows.

### interfaz experimental de red

el0 invoca `svc` con número en x8 y argumentos desde x0. un error se expresa con `u64::MAX` donde corresponde. los identificadores siguientes describen la revisión medida y todavía pueden cambiar.

| número | entrada | resultado |
|---|---|---|
| 29 | cero inicia arp o un token consulta el resultado | token o indicador de respuesta de la puerta de enlace |
| 30 | puntero de usuario escribible, longitud, token | token cero inicia dns. al leer con token devuelve los bytes copiados o cero si aún no hay respuesta |
| 31 | token | espera hasta respuesta o plazo y devuelve cero. el cliente relee 29 o 30 para determinar el resultado |

la red usa 10.0.2.15, puerta 10.0.2.2 y resolvedor 10.0.2.3 del entorno qemu. dns admite una pregunta a, respuestas clásicas de hasta 512 bytes y alias en orden. comprueba cabeceras, límites, identificador, pregunta y sumas cuando corresponden. faltan multiplexación, entropía fuerte, ipv6, tcp y autenticación de transporte. una segunda solicitud puede invalidar la primera. una respuesta dns por sí sola no autentica al servidor.

## hipótesis para investigación

propuesta de alba para evaluar en etapas posteriores. compartir un contrato de plazo entre espera de io, presentación y planificación. cada operación declararía instante mínimo, último instante útil y clase interactiva o diferible. al completar io, el planificador podría ejecutar trabajo diferible compatible con ese instante y entregar al compositor la unión de regiones modificadas dentro del plazo. conservar entrega inmediata para entrada y respuestas interactivas. solo está implementada la espera de red con vencimiento.

antecedentes consultados: [supresión de ticks en linux](https://docs.kernel.org/timers/no_hz.html) y [tolerancia temporal por hilo](https://man7.org/linux/man-pages/man2/PR_SET_TIMERSLACK.2const.html). ambos precedentes impiden atribuir novedad a evitar ticks o admitir márgenes por sí solos. falta una revisión bibliográfica sistemática para evaluar originalidad.

experimento propuesto. reproducir la misma traza de teclado, arrastre, dns y escrituras, con orden alternado entre política actual y política conjunta. registrar cambios de contexto, irq por fuente, área actualizada, latencias p50 y p95 y plazos incumplidos. rechazar la política si pierde eventos, corrompe datos o aumenta los incumplimientos interactivos. medir energía física por separado. no hay resultados de esta política ni comparación con otros sistemas.

## auditoría y riesgos abiertos

- `src/sched.rs` y `src/irq.rs`. exclusión local y estado global en un núcleo. enmascarar interrupciones locales no serializa otros núcleos. la selección del próximo plazo y el despertar recorren durmientes. medir la pendiente antes de elegir otra estructura.
- `src/heap.rs` y `src/pmm.rs`. clases pequeñas con listas libres y páginas contiguas para lo grande. falta cuantificar fragmentación y retención de páginas por clase. revisar alineaciones mayores que página y el contrato de no asignar en irq. en particular, verificar la capacidad de las colas que se amplían al despertar tareas.
- `src/vm.rs`. regiones alineadas y rechazo de segmentos simultáneamente escribibles y ejecutables. la carga copia segmentos completos. faltan demanda, aslr y memoria compartida controlada. preservar validación de rangos y aislamiento al introducirlas.
- `src/fs_v2.rs`. 64 entradas en un directorio plano. dos bancos con generación y crc de metadatos, barreras de escritura y recuperación al montar. el crc no cubre el contenido de cada archivo. matar qemu deja al host conservar escrituras recibidas.
- `user/src/bin/desktop.rs`. panel único y regiones parciales. al arrastrar se recalcula el rectángulo que abarca ambas posiciones. medir píxeles y coste antes de añadir composición. los botones del dock carecen aún de aplicaciones gráficas completas.
- `.github/workflows/ci.yml`. prueba de arranque en ubuntu con presupuestos frente a la base. rust estable flotante y qemu del distribuidor limitan la reproducibilidad. esta ejecución fue en macos. el paquete v0.1 y el kernel 0.0.1 usan numeración distinta.
- documentación. la tabla de etapas todavía describía albafs como solo lectura, y la descripción de pruebas omitía dns. se actualizan con este informe.

## cobertura observada

16 comprobaciones principales aprobadas y paquete extraído probado en qemu. entre ellas, seis segundos ociosos sin irq de timer, mil procesos sin fuga de páginas observada, 4096 mutaciones elf y 2048 de albafs, cinco cortes de qemu con 12 archivos completos verificados y copia idéntica de 14608 bytes por tubería de 512. las pruebas cubren casos concretos. quedan abiertos el ensayo largo de esta revisión, la auditoría completa de concurrencia, la dell y cualquier placa física. [prioridades y criterios de cierre](ROADMAP.md).

## transporte web

revisión funcional `0dbf263`. en la misma máquina virtual, la batería registró 62248 bytes de kernel, disco mínimo de 143872 bytes, 1974272 bytes de ram inicial y 456 µs de arranque emulado. la medida aislada no predice tiempos de pared. durante el desarrollo se observaron muestras sobre el límite de 979 µs. la variación del arranque sigue siendo un riesgo y el límite se mantiene activo.

- `699b576` aprovecha el bitmap inicializado a cero por el arranque y reserva solo el prefijo ocupado. `a5757af` usa una tabla crc32 de 16 entradas al verificar albafs. la codificación del volumen no cambia.
- `9c97cd3` compila el kernel con optimización de tamaño `z`. el cliente de usuario mantiene los números de secuencia, el estado y las retransmisiones. el kernel fija extremos y propietario al abrir el flujo, construye las cabeceras y valida longitudes y sumas. la llamada 32 transmite desde un búfer con secuencia y confirmación de cuatro bytes cada una en orden de red, banderas y hasta 440 bytes de datos. recibe además longitud, token y par remoto codificado como ipv4 desplazada 16 bits más puerto. la llamada 31 espera y la 30 recoge el segmento. los tokens son experimentales y solo hay una operación global activa.
- `web dominio /ruta` ofrece una petición http/1.0 por conexión. admite puertos 80 y 8080. el cliente anuncia una ventana de 440 bytes, limita el intento a unos 30 segundos y la respuesta a 64 kib. filtra controles y muestra ascii. la prueba privada omite el primer syn-ack, fuerza desorden y duplicados, cruza el límite de 32 bits de la secuencia y comprueba el cierre. se verificó además una respuesta http real de example.org. faltan control de congestión general, múltiples conexiones, ventanas mayores y gestión completa del ciclo de cierre. un flujo nuevo puede interrumpir al anterior.
- `0dbf263` añade lectura de texto por un proceso opcional del anfitrión. `web https://example.org/` usa tcp a 10.0.2.2, puerto 8080, en la red de usuario de qemu. el auxiliar escucha solo en 127.0.0.1 y acepta la línea `ALBA/1 dominio/ruta`. selecciona una ipv4 pública de un dominio autorizado y conecta a esa dirección con el nombre original para la validación de [tls en python](https://docs.python.org/3/library/ssl.html#ssl.create_default_context). exige respuesta 200, texto o html, sin compresión, de hasta 512 kib. muestra hasta 48000 bytes de texto convertido a ascii y enumera hasta doce enlaces. no ejecuta scripts ni sigue redirecciones.
- el proceso local y la red virtual son de confianza para este experimento. el canal local carece de cifrado y autenticación. otros procesos locales podrían usar el lector mientras esté abierto. no abrirlo para intranets o contenido personal. el cliente no implementa tls nativo, ni autentica el servicio local. el puerto 443 reservado por el kernel no implica soporte criptográfico.
- `./tests/package.sh` ejecuta cuatro pruebas del lector extraído, entre ellas el manejo de una excepción de certificado simulada. la consulta pública con validación normal fue una prueba manual en qemu sobre macos. la dell sigue pendiente.
