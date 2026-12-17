# ver youtube en alba desde windows 11

[descargar el zip para qemu](https://github.com/kisnner26/alba/releases/download/v0.1.0-preview.2/alba-v0.1-windows-qemu.zip) · [suma sha256](https://github.com/kisnner26/alba/releases/download/v0.1.0-preview.2/alba-v0.1-windows-qemu.zip.sha256) · [versión de prueba](https://github.com/kisnner26/alba/releases/tag/v0.1.0-preview.2)

en la dell g15 5515, windows sigue funcionando y qemu emula un equipo arm64 con 128 mib. el escritorio de alba muestra el vídeo. edge en windows carga youtube, decodifica el vídeo y reproduce el audio. la selección de vídeos, los anuncios y los avisos de youtube se gestionan en edge.

## prepararlo con codex

abre codex en la dell con una carpeta de trabajo nueva. pega esta petición y revisa los permisos de instalación que solicite.

> prepara alba v0.1.0-preview.2 para qemu en esta dell con windows 11. sigue https://github.com/kisnner26/alba/blob/v0.1.0-preview.2/docs/dell.md . comprueba qemu-system-aarch64.exe con sdl o gtk, edge y python x64 con el lanzador py. instala solo lo que falte desde fuentes oficiales. descarga el zip de la versión y su sha256, compara el hash antes de extraerlo en una carpeta nueva y conserva mis discos anteriores. ejecuta preparar-video.cmd, abre youtube.cmd con el vídeo jNQXAC9IVRw y arranca iniciar-alba.cmd. déjame el control para los avisos de youtube, reproducir y pulsar f5. si falla, guarda alba.log antes de reintentar. no modifiques la bios ni las particiones.

## instalación manual

1. instala [qemu para windows x64](https://www.qemu.org/download/#windows) con el emulador de sistema aarch64 y salida sdl o gtk. usa la ruta predeterminada o añade la carpeta de qemu al path. comprueba que tengas microsoft edge y [python x64](https://www.python.org/downloads/windows/) con el lanzador `py`. se comprobaron las dependencias para python 3.12 x64.
2. descarga el zip y el archivo sha256 del encabezado en una carpeta nueva. evita el zip de código fuente de github. abre powershell en esa carpeta y ejecuta este bloque.

```powershell
$zip = 'alba-v0.1-windows-qemu.zip'
$expected = ((Get-Content "$zip.sha256" -Raw) -split '\s+')[0]
if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne $expected) { throw 'descarga incorrecta' }
if (Test-Path .\alba) { throw 'usa una carpeta nueva' }
Expand-Archive $zip -DestinationPath .\alba
Set-Location .\alba
.\preparar-video.cmd
```

3. espera el mensaje de instalación correcta. el asistente crea un entorno de python en `.video` e instala playwright y pillow. si usas una usb, extrae el paquete en su destino final antes de preparar el entorno. el escritorio básico también puede arrancar sin python.
4. abre `youtube.cmd`, pega `https://www.youtube.com/watch?v=jNQXAC9IVRw` y pulsa enter. en la ventana nueva de edge resuelve los avisos y pulsa reproducir. usa un vídeo público sin iniciar sesión. deja el reproductor visible y la consola del puente abierta.
5. abre `iniciar-alba.cmd`. cuando aparezca el paisaje, haz clic en la ventana gráfica de qemu y pulsa **f5** o **fn+f5**. deberías ver el vídeo dentro de alba. **espacio** alterna pausa y reproducción. **esc** vuelve al escritorio. edge puede seguir reproduciendo al salir del visor.
6. para cambiar de vídeo cierra el puente con ctrl+c y repite desde el paso 4 con otro enlace público de tipo `watch?v=...` o `youtu.be/...`. para apagar qemu pulsa ctrl+a, suelta y pulsa x en la consola serie. espera a que termine antes de retirar la usb.

## diagnóstico

| síntoma | comprobación |
|---|---|
| no aparece f5 | usa la ventana gráfica, fuera de notas. un disco de una versión anterior conserva el escritorio antiguo. extrae en otra carpeta sin borrar tus notas. |
| solo aparece la consola | comprueba que `qemu-system-aarch64.exe -display help` incluya sdl o gtk. evita el argumento `--console`. |
| el visor vuelve al escritorio | comprueba que el vídeo esté reproduciéndose en edge, que el puente esté listo y que el puerto local 8081 esté libre antes de iniciar el puente. vuelve a pulsar f5. |
| youtube pide verificación o se ve negro | resuelve los avisos manualmente en edge. prueba otro vídeo público si el contenido impide la captura. |
| falta sonido | revisa el volumen de edge en windows. el audio sale por el anfitrión y puede adelantarse a la imagen. |
| error de red | prueba `red`, `dns example.org` y `web example.org /` en la consola de alba. guarda una copia de `alba.log` y el mensaje del puente antes de reiniciar. |

## alcance técnico

el visor solicita imágenes rgb565 de 240 × 135 por tcp a `10.0.2.2:8081`. cada imagen ocupa 64 800 bytes antes de las cabeceras. se amplía en el framebuffer. el puente limita la captura a 12 imágenes por segundo como máximo teórico. la cadencia real depende de la máquina. la sesión de edge usa un contexto temporal. el puente escucha solo en `127.0.0.1`, sin autenticación ni cifrado, y otros procesos locales podrían ver los fotogramas o pausar el vídeo. úsalo solo con contenido público en un equipo de confianza. cierra el puente al terminar.

la navegación general y tls nativo siguen pendientes. el lector de texto https en el puerto 8080 funciona aparte. `make windows` incluye el visor opcional. `make disk` conserva el escritorio básico y sus presupuestos. la prueba 18 usa imágenes locales con colores conocidos para comprobar el transporte, el cambio de imagen y los controles sin depender de youtube.

## qué se probó

en macos con chrome en modo sin ventana y qemu tcg, la imagen de fábrica extraída del zip mostró [me at the zoo](https://www.youtube.com/watch?v=jNQXAC9IVRw). el reproductor alcanzó el final (19,021 s). el puente procesó 183 imágenes durante la sesión. de 85 capturas del monitor de qemu tomadas con pausas de 200 ms, 79 fueron distintas al comparar sus hashes. en otra ejecución se comprobó que espacio desde alba pausó el reproductor. estas pruebas no miden la sincronía de audio. falta validar el recorrido con edge, sonido y teclado en la dell con windows 11.
