# hoja de ruta de alba

referencia funcional `e0577a6`. [medidas y límites](ENGINEERING_REPORT.md). cada fila se cierra al reproducir el criterio indicado. conservar la independencia del núcleo y los presupuestos de `tests/presupuestos.txt`.

| prioridad y área | estado y dependencia | criterio para la siguiente entrega |
|---|---|---|
| 0 · dell | paquete validado en macos. falta windows x86-64 con qemu | ejecutar el lanzador desde una usb, probar teclado, arrastre, notas tras reinicio, `red` y `dns example.org`. probar también ambos modos de `web`. registrar versión de qemu, salida serie y tiempos |
| 0 · estabilidad | 18 pruebas automatizadas. falta resistencia extendida en esta revisión | repetir `make soak` durante 30 minutos, conservar logs y comprobar páginas libres antes y después |
| 1 · red | arp, [dns ipv4 concurrente](docs/diagramas/07-dns.svg) y tcp con retransmisiones solapadas. dos flujos, uno por proceso | probar cancelación durante una espera y dos clientes tcp concurrentes. ampliar el control de flujo, validar cierre simultáneo y retransmisiones prolongadas. para tls nativo hacen falta reloj civil fiable, entropía, raíces de confianza y validación de nombres y cadenas |
| 1 · aislamiento | el0, espacios por proceso y wx mutuamente excluyentes. falta revisar invariantes del asignador y dma | comprobar alineaciones, agotamiento, liberación al salir y límites de llamadas. revisar cada uso de `unsafe` antes de ampliar concurrencia |
| 1 · memoria y planificación | un núcleo, asignación anticipada. falta medir presión | perfilar reserva y uso por zona, acotar barridos de durmientes y probar equidad. evaluar memoria compartida, demanda y copia al escribir con cargas idénticas |
| 1 · albafs | v2 plano, dos bancos. falta integridad del contenido | verificador fuera de línea y pruebas de escrituras perdidas y reordenadas. diseñar migración reversible antes de añadir jerarquía, permisos, metadatos y reparación |
| 2 · experiencia gráfica | panel único, dock, edición de notas y consola serie | abrir y recorrer archivos, conectar terminal a procesos, persistir fondo y ajustes. verificar foco, teclado sin ratón, contraste y regiones sucias por captura |
| 2 · hardware y audio | dispositivos virtuales parciales | exponer solo dispositivos enumerados. probar reproducción pcm, pausa sin despertares y recuperación de búfer antes de crear el reproductor |
| 2 · aplicaciones | elf nativo, biblioteca mínima. falta abi estable | congelar contratos y errores, sdk de ejemplo, wasm con permisos explícitos, cuotas y pruebas de aislamiento. después empaquetado, actualizaciones firmadas y reversión |
| 2 · web | lectura http en consola y texto https por auxiliar local. [vídeo con edge](docs/dell.md) en pruebas | probar tls dentro del huésped y navegación por enlaces antes de evaluar motores. el vídeo nativo requiere además decodificación y sincronía con audio |
| 3 · smp | bloqueado por estado global y exclusión local de irq | auditar propiedad, bloqueos y memoria por cpu, después psci en qemu con dos núcleos y pruebas de migración y carga |
| 3 · energía y plataforma | espera por eventos en virt. sin placa validada | separar consola, reloj, interrupciones y arranque. elegir modelo arm64 documentado, validar serie y memoria físicas antes de regular frecuencia o reposo profundo |
| transversal · reproducibilidad | ci de arranque y límites activos, versión de rust flotante | fijar herramientas tras comprobar dos compilaciones limpias, añadir análisis estático y prueba del paquete en ci, versionar abi y cambios de entrega |

## protocolo experimental

1. registrar revisión, perfil, host, qemu, argumentos y carga. comparar un cambio por vez.
2. ejecutar `make build`, `./tests/boot.sh` y las pruebas específicas. toda regresión de presupuesto bloquea la entrega.
3. medir distribución y fallos bajo carga. para contexto, almacenamiento, entrada y gráficos faltan series de latencia, volumen y p95. los contadores de cpu y despertares de `ps` son observaciones de actividad.
4. comparar sistemas solo con servicios y trabajo equivalentes. medir energía en julios por tarea con instrumentación física calibrada, incluyendo reposo y variación térmica. registrar límites y resultados negativos.
