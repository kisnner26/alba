#!/usr/bin/env bash
# arranca alba en qemu y comprueba la salida. diecisiete pruebas:
#   1. arranque normal: lineas esperadas y ninguna excepcion, panic, ERROR o FALLO
#   2. feature wx-test: escribir en el texto del kernel debe dar un fallo de datos (W^X activo)
#   3. -m 256M: el kernel debe leer el tamano real de la RAM del DTB
#   4. shell: sesion tecleada por el UART (ls, cat, echo, leer con retroceso, uptime, exit)
#   5. energia: sin interrupciones de timer en reposo (kernel sin tics)
#   6. rendimiento: lanzar programas seguidos es casi instantaneo y apenas despierta al timer
#   7. cache: el segundo cat no vuelve a pedir datos al disco
#   8. persistencia: copia, borra y vuelve a arrancar con el mismo disco
#   9. recursos: medir y comparar con los límites registrados
#   10. virtio-gpu: validar los píxeles del scanout en una captura qmp
#   11. estabilidad: lanzar mil procesos y verificar páginas libres
#   12. entradas truncadas o dañadas en los lectores elf y albafs
#   13. diagnóstico fatal visible por serie y en el framebuffer
#   14. corte de energía: matar qemu a mitad de escrituras y volver a montar el mismo disco
#   15. tuberías: contrapresión, lector que cierra antes de tiempo y segundo comando inexistente
#   16. dns y tcp sobre una red virtual privada con errores de transporte
#   17. dos procesos dns simultáneos con respuestas fuera de orden
# uso: tests/boot.sh   (BOOT_SECS=12 por defecto para la prueba 1)
set -euo pipefail
cd "$(dirname "$0")/.."

ELF=target/aarch64-unknown-none-softfloat/release/alba
KERNEL=$ELF.bin
DISK=target/alba-disk.img

# compila y genera la imagen plana con cabecera arm64 (QEMU entrega el DTB en x0)
build() {
  cargo build --release "$@"
  python3 tools/mkimage.py "$ELF" "$KERNEL"
}

# run_qemu <segundos> [memoria, 128M por defecto] [entrada] [entrada2] [conservar] -> deja la salida en $OUT
# la entrada (formato printf %b) se envia por el UART 3 segundos despues de arrancar; la segunda,
# si existe, 6 segundos despues de la primera
run_qemu() {
  OUT=$(mktemp)
  if [ "${5:-}" != conservar ]; then
    ALBA_DISK_TEST=1 ./tools/mkdisk.sh "$DISK" >/dev/null
  fi
  DISK_BEFORE=$(python3 -c 'import hashlib,sys; print(hashlib.sha256(open(sys.argv[1], "rb").read()).hexdigest())' "$DISK")
  local qemu=(qemu-system-aarch64 -machine virt -cpu cortex-a72 -m "${2:-128M}" -nographic
    -global virtio-mmio.force-legacy=false
    -drive file="$DISK",if=none,format=raw,id=hd0 -device virtio-blk-device,drive=hd0
    -kernel "$KERNEL")
  if [ -n "${3:-}" ]; then
    ( sleep 3; printf '%b' "$3"
      if [ -n "${4:-}" ]; then sleep 6; printf '%b' "$4"; fi
      sleep 20 ) | "${qemu[@]}" >"$OUT" 2>&1 &
  else
    "${qemu[@]}" >"$OUT" 2>&1 &
  fi
  local pid=$!
  sleep "$1"
  # ALBA_KILL_SIGNAL=KILL mata qemu de golpe, como un corte de energia
  kill -"${ALBA_KILL_SIGNAL:-TERM}" "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  # la salida serie termina las lineas con \r\n: se normaliza para poder comparar lineas enteras
  tr -d '\r' <"$OUT" >"$OUT.lf" && mv "$OUT.lf" "$OUT"
}

fail=0

# --- 1. arranque normal ---
build --features autotest
run_qemu "${BOOT_SECS:-12}"

expected=(
  "alba 0.0.1"
  "memoria:"
  "virtio: ranura"
  "(bloque) version 2"
  "disco: 2048 sectores de 512 bytes"
  "disco: sector 0 = \"ALBAFS02\""
  "disco: escritura y lectura del sector 2047 ok"
  "albafs: $(ls target/disk | wc -l | tr -d ' ') archivos" # tantos como los que armo mkdisk.sh
  "LEEME.txt (82 bytes)"
  "hola.txt: hola desde el disco de alba"
  "heap: suma=49995000"
  "[a] fin"
  "[b] fin"
  "[ocupada-1]"
  "[ocupada-2]"
  "[usuario pid="
  "] iteracion 3"
  "] fin"
  "[intruso] intentando leer memoria del kernel"
  "fallo en modo usuario: tarea"
  "far=0x40080000"
  "] datos propios intactos"
  "[intruso2] intentando escribir en su propio codigo"
  "far=0x80000000"
  "exec hola: pid"
  "[eco] argc=3"
  "[eco] argv[1]=uno"
  "[eco] argv[2]=dos tres"
  "termino con codigo 7"
  "esperar un pid inexistente da error"
  "exec basura: rechazado (no es un ELF)"
  "exec hola.txt: rechazado (no es ejecutable)"
  "exec noexiste: rechazado (no existe)"
)

for e in "${expected[@]}"; do
  grep -qF -- "$e" "$OUT" || { echo "falta: $e"; fail=1; }
done
if [ "$(grep -cE 'disco concurrente: lecturas correctas, esperas=[1-9][0-9]*' "$OUT")" -ne 2 ]; then
  echo "fallo la prueba de lecturas concurrentes del disco"; cat "$OUT"; exit 1
fi
if grep -qE "excepcion|panic|ERROR|FALLO" "$OUT"; then
  echo "la salida contiene una excepcion, panic, ERROR o FALLO"
  fail=1
fi
if [ "$fail" -ne 0 ]; then
  echo "--- salida del arranque normal ---"
  cat "$OUT"
  exit 1
fi
echo "ok: arranque verificado"

# --- 2. W^X: escribir en el texto debe fallar con un fallo de datos (clase 0x25) ---
build --features wx-test
run_qemu 3
if ! grep -q "excepcion sincrona: clase=0x25" "$OUT"; then
  echo "W^X no se aplico: escribir en el texto del kernel no fallo"
  echo "--- salida wx-test ---"
  cat "$OUT"
  build >/dev/null 2>&1
  exit 1
fi
echo "ok: W^X verificado"

# --- 3. RAM dinamica: con 256 MiB el kernel debe verla completa, leida del DTB ---
build
run_qemu 3 256M
for e in "tamano=256 MiB" "de 262144 KiB"; do
  grep -qF -- "$e" "$OUT" || { echo "falta con 256M: $e"; cat "$OUT"; exit 1; }
done
echo "ok: RAM dinamica verificada"

# --- 4. shell y consola: entrada por interrupcion del UART, eco, retroceso y programas del disco ---
# arranque normal (sin autotest): va directo a la shell. se teclea una sesion completa;
# en "holx" + retroceso + "a alba" el programa leer debe recibir "hola alba"
build
run_qemu 10 128M 'ls\ncat hola.txt\necho uno dos\ndesconocido\nleer\nholx\x7fa alba\nuptime\nfdtest\nfdtest\nps\ntop\nfiles\nintruso\nexit\n'
disk_after=$(python3 -c 'import hashlib,sys; print(hashlib.sha256(open(sys.argv[1], "rb").read()).hexdigest())' "$DISK")
if [ "$DISK_BEFORE" != "$disk_after" ]; then
  echo "el arranque normal modifico el disco"; exit 1
fi
sh_expected=(
  "alba shell. escribe help para ver los comandos."
  "init: shell lanzada"
  "[leer] escribe algo:"
  "[leer] recibi: hola alba"
  "sh: no encontrado: desconocido"
  "arriba desde hace"
  "[intruso termino con codigo 139]"
)
for e in "${sh_expected[@]}"; do
  grep -qF -- "$e" "$OUT" || { echo "falta en la sesion de shell: $e"; cat "$OUT"; exit 1; }
done
# salidas que ocupan una linea entera: cat, echo y ls. como la sesion se teclea de golpe, el
# prompt "alba> " puede quedar delante de la primera salida: se admite como prefijo
for e in "hola desde el disco de alba" "uno dos"; do
  grep -qE "^(alba> )?$e$" "$OUT" || { echo "falta linea exacta: $e"; cat "$OUT"; exit 1; }
done
grep -qE "^hola.txt +28 bytes" "$OUT" || { echo "falta la linea de ls para hola.txt"; cat "$OUT"; exit 1; }
if [ "$(grep -cF 'fdtest: limite, seek y reutilizacion correctos' "$OUT")" -ne 2 ]; then
  echo "fallaron las pruebas de descriptores"; cat "$OUT"; exit 1
fi
if ! grep -qE '^[0-9]+ +corriendo +[0-9]+ +[0-9]+ +[0-9]+ +ps$' "$OUT" ||
   ! grep -qE '^[0-9]+ +bloqueado +[0-9]+ +[1-9][0-9]* +[1-9][0-9]* +sh$' "$OUT"; then
  echo "ps no mostró sh bloqueada y ps corriendo"; cat "$OUT"; exit 1
fi
if ! grep -qE '^[0-9]+ +corriendo +[0-9]+ +[0-9]+ +[0-9]+ +top$' "$OUT" ||
   ! grep -qE '^ps +[0-9]+\.[0-9] kib' "$OUT"; then
  echo "top o files no mostraron la salida esperada"; cat "$OUT"; exit 1
fi
echo "ok: shell verificada"

# --- 5. energia: en reposo el timer no debe despertar al procesador ---
# sin tics periodicos: 6 s de reposo entre dos `uptime` no pueden costar interrupciones de timer.
# un kernel con tics a 10 Hz habria sumado unas 60; aqui solo cuenta lanzar el segundo comando.
run_qemu 14 128M 'uptime\n' 'uptime\n'
irqs=($(grep -oE "interrupciones de timer: [0-9]+" "$OUT" | grep -oE "[0-9]+$"))
if [ "${#irqs[@]}" -lt 2 ]; then
  echo "no se obtuvieron dos mediciones de uptime"; cat "$OUT"; exit 1
fi
idle=$((irqs[1] - irqs[0]))
if [ "$idle" -gt 4 ]; then
  echo "el timer desperto ${idle} veces en 6 s de reposo (maximo 4)"; cat "$OUT"; exit 1
fi
echo "ok: reposo sin tics verificado (${idle} interrupciones de timer en 6 s)"

# --- 6. rendimiento: lanzar programas debe ser casi instantaneo ---
# seis `uptime` seguidos (cada uno: leer el ELF del disco, cargarlo, ejecutarlo y esperarlo) no
# pueden consumir mas de 500 ms de reloj ni mas de 3 interrupciones de timer
run_qemu 7 128M 'uptime\nuptime\nuptime\nuptime\nuptime\nuptime\n'
t=($(grep -oE "desde hace [0-9]+\.[0-9]" "$OUT" | grep -oE "[0-9]+\.[0-9]$" | tr -d '.'))
q=($(grep -oE "interrupciones de timer: [0-9]+" "$OUT" | grep -oE "[0-9]+$"))
if [ "${#t[@]}" -lt 6 ]; then echo "faltan mediciones de uptime"; cat "$OUT"; exit 1; fi
span=$((t[5] - t[0]))      # en decimas de segundo
wake=$((q[5] - q[0]))
if [ "$span" -gt 5 ] || [ "$wake" -gt 3 ]; then
  echo "lanzar 5 programas tardo ${span}/10 s y causo ${wake} interrupciones de timer (maximo 0,5 s y 3)"
  cat "$OUT"; exit 1
fi
echo "ok: rendimiento verificado (5 programas lanzados en ${span}/10 s, ${wake} interrupciones de timer)"

# --- 7. cache: el segundo cat no debe enviar peticiones a virtio ---
run_qemu 7 128M 'uptime\ncat hola.txt\nuptime\ncat hola.txt\nuptime\n'
requests=($(grep -oE "peticiones de disco: [0-9]+" "$OUT" | grep -oE "[0-9]+$"))
if [ "${#requests[@]}" -ne 3 ] ||
   [ "$(grep -cE '^(alba> )?hola desde el disco de alba$' "$OUT")" -ne 2 ] ||
   [ "${requests[1]}" -le "${requests[0]}" ] ||
   [ "${requests[2]}" -ne "${requests[1]}" ]; then
  echo "se esperaba una lectura inicial y cero peticiones para el segundo cat"; cat "$OUT"; exit 1
fi
echo "ok: cache verificada (peticiones de disco: ${requests[*]})"

# --- 8. persistencia: volver a arrancar con el mismo disco, sin regenerarlo ---
run_qemu 7 128M 'touch borrar.txt\nrm borrar.txt\ncp hola.txt persistente.txt\ncat persistente.txt\nedit nota.txt\ntexto descartado\n:guardar\nedit nota.txt\n:borrar\ntexto guardado desde edit\n:guardar\nmv nota.txt renombrada.txt\necho descartar > redir.txt\necho primero > redir.txt\necho segundo >> redir.txt\nls > listado.txt\necho por conducto | cat\ncat listado.txt | cat > copia.txt\n'
if ! grep -qE '^(alba> )*hola desde el disco de alba$' "$OUT"; then
  echo "no se pudo crear o leer el archivo de prueba"; cat "$OUT"; exit 1
fi
if [ "$(grep -cF 'edit: guardado' "$OUT")" -ne 2 ] ||
   ! grep -qE '^(alba> )*por conducto$' "$OUT" ||
   grep -qE 'termino con codigo|FALLO|panic|sh: redireccion invalida' "$OUT"; then
  echo "error al modificar albafs"; cat "$OUT"; exit 1
fi
run_qemu 7 128M 'cat persistente.txt\ncat borrar.txt\ncat renombrada.txt\ncat nota.txt\ncat < redir.txt\ncat < listado.txt\ncat < copia.txt\n' '' conservar
if ! grep -qE '^(alba> )*hola desde el disco de alba$' "$OUT" ||
   ! grep -qF 'cat: no se pudo abrir: borrar.txt' "$OUT" ||
   ! grep -qF 'cat: no se pudo abrir: nota.txt' "$OUT" ||
   ! grep -qE '^(alba> )*texto guardado desde edit$' "$OUT" ||
   ! grep -qE '^(alba> )*primero$' "$OUT" ||
   ! grep -qE '^(alba> )*segundo$' "$OUT" ||
   [ "$(grep -cE '^(alba> )*hola.txt +28 bytes' "$OUT")" -ne 2 ] ||
   [ "$(grep -cE '^(alba> )*uptime +[0-9]+\.[0-9] kib' "$OUT")" -ne 2 ] ||
   grep -qE '^(alba> )*descartar$|sh: redireccion invalida' "$OUT"; then
  echo "no persistieron los cambios en albafs"; cat "$OUT"; exit 1
fi
echo "ok: persistencia de albafs verificada"

# deja el binario normal compilado
build >/dev/null 2>&1

# --- 9. presupuestos de recursos ---
./tools/medir.sh --check
echo "ok: presupuestos de recursos verificados"

# --- 10. salida gráfica con el disco recién generado por medir.sh ---
python3 tests/gpu.py "$KERNEL" "$DISK"

# --- 11. prueba de resistencia con los programas de la batería ---
ALBA_DISK_TEST=1 ./tools/mkdisk.sh target/alba-soak.img >/dev/null
python3 tests/soak.py "$KERNEL" target/alba-soak.img

# --- 12. mutación de formatos en el host, con los lectores del kernel ---
rustc --edition=2021 -O tests/fuzz.rs -o target/fuzz-formatos
target/fuzz-formatos target/disk/hola target/alba-soak.img

# --- 13. pantalla de fallo con el dispositivo gráfico activo ---
build --features gpu-panic-test
python3 tests/gpu.py "$KERNEL" "$DISK" panic
build >/dev/null 2>&1

# --- 14. corte de energia: matar qemu en plena escritura y volver a montar el mismo disco ---
# fscorte reescribe sin parar tres archivos verificables; qemu muere con SIGKILL en un instante
# distinto cada vez. tras cada corte, el disco debe montar y cada archivo estar ausente, vacio o
# completo, nunca a medias. limite: el host conserva lo que qemu ya recibio, asi que esto prueba
# que el directorio se publica de forma atomica, no que sobreviva a perder escrituras ya aceptadas.
build >/dev/null 2>&1
completos=0
for corte in 1 2 3 4 5; do
  conservar=""
  [ "$corte" -gt 1 ] && conservar="conservar"
  ALBA_KILL_SIGNAL=KILL run_qemu "$((5 + RANDOM % 3)).$((RANDOM % 10))" 128M 'fscorte inundar\n' '' $conservar
  run_qemu 6 128M 'fscorte verificar\n' '' conservar
  if grep -qE "FALLO|CORRUPTO|conflicto|ninguna copia" "$OUT" ||
     ! grep -qE "albafs: [0-9]+ archivos" "$OUT" ||
     ! grep -qE "fscorte: ok [0-9]+ completos" "$OUT"; then
    echo "el disco no quedo coherente tras el corte $corte"; cat "$OUT"; exit 1
  fi
  completos=$((completos + $(grep -oE "fscorte: ok [0-9]+ completos" "$OUT" | grep -oE "[0-9]+")))
done
if [ "$completos" -lt 1 ]; then
  echo "la prueba de corte no escribio nada: ningun archivo completo en 5 cortes"; exit 1
fi
echo "ok: albafs sobrevive a 5 cortes abruptos ($completos archivos completos verificados)"

# --- 15. tuberias: contrapresion, cierre anticipado del lector y segundo comando que falla ---
# 1) un archivo de más de 8 KiB pasa por una tuberia de 512 bytes: el escritor se bloquea y se
#    despierta muchas veces, y `cmp` debe decir que la copia es identica byte a byte.
# 2) `cat desktop | uno`: el lector se va tras 16 bytes; cat debe enterarse y terminar (no colgarse).
# 3) `echo hola | noexiste`: el segundo comando no existe; el primero no puede quedar colgado.
# en los tres casos la shell tiene que seguir viva: el echo que viene despues debe imprimirse.
build >/dev/null 2>&1
run_qemu 14 128M 'cat desktop | cat > grande.bin\ncmp desktop grande.bin\ncat desktop | uno\necho despues1\necho hola | noexiste\necho despues2\n'
copiados=$(grep -oE "cmp: iguales \([0-9]+ bytes\)" "$OUT" | grep -oE "[0-9]+" || true)
if [ -z "$copiados" ] || [ "$copiados" -lt 8192 ]; then
  echo "la copia por tuberia no es identica o es demasiado corta para probar la contrapresion (${copiados:-sin resultado})"
  cat "$OUT"; exit 1
fi
for e in "uno: leyo 16 bytes" "despues1" "sh: redireccion invalida" "despues2"; do
  grep -qE "^(alba> )*$e$" "$OUT" || { echo "falta tras las tuberias: $e"; cat "$OUT"; exit 1; }
done
echo "ok: tuberias verificadas (copia identica de $copiados bytes por una tuberia de 512, lector que cierra y comando inexistente)"


# --- 16. dns sin depender del resolvedor externo ---
rustc --edition=2021 --test user/src/dns.rs -o target/dns-unit
target/dns-unit
python3 tests/dns.py "$KERNEL" "$DISK"

# --- 17. el disco de resistencia incluye nettest, ausente en la entrega ---
python3 tests/dns.py "$KERNEL" target/alba-soak.img parallel

# --- 18. el visor opcional usa el mismo kernel, con un disco independiente ---
ALBA_FEATURES=video ./tools/mkdisk.sh target/alba-video-test.img >/dev/null
python3 -B tests/video.py "$KERNEL" target/alba-video-test.img
