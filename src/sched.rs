// tareas del kernel y planificador round-robin con apropiacion por timer.
//
// - cada tarea tiene su propia pila de 16 KiB
// - cambio de contexto: solo se guardan los registros callee-saved (x19-x30) y sp
// - el timer marca NEED cada tick (100 ms); tras el EOI de la irq se llama a
//   preempt_check, que cambia de tarea dentro del propio manejador
// - tareas dormidas no consumen cpu: solo vuelven a la cola cuando vence su tick
// - kmain es la tarea 0 y hace de idle (wfe)
//
// toda mutacion del planificador ocurre con irq enmascaradas (un solo core).

use crate::vm::AddrSpace;
use crate::fs;
use crate::{irq, mmu, pmm, timer};
use alloc::{boxed::Box, collections::VecDeque, vec::Vec};
use core::arch::global_asm;
use core::ptr::addr_of_mut;
use core::sync::atomic::{AtomicBool, Ordering};

const STACK_PAGES: usize = 4;
const FRAME: usize = 96; // x19..x30

global_asm!(
    r#"
.section .text
.global switch_to
switch_to:
    sub sp, sp, #96
    stp x19, x20, [sp, #0]
    stp x21, x22, [sp, #16]
    stp x23, x24, [sp, #32]
    stp x25, x26, [sp, #48]
    stp x27, x28, [sp, #64]
    stp x29, x30, [sp, #80]
    mov x2, sp
    str x2, [x0]
    mov sp, x1
    ldp x19, x20, [sp, #0]
    ldp x21, x22, [sp, #16]
    ldp x23, x24, [sp, #32]
    ldp x25, x26, [sp, #48]
    ldp x27, x28, [sp, #64]
    ldp x29, x30, [sp, #80]
    add sp, sp, #96
    ret

.global task_trampoline
task_trampoline:
    msr daifclr, #2
    mov x0, x19
    bl task_main
    b .

// entrada a modo usuario: x19 = pc de usuario, x20 = pila de usuario, x21 = argc, x22 = argv.
// se limpian los registros para no filtrar valores del kernel a EL0.
.global task_user_trampoline
task_user_trampoline:
    bl task_user_start
    msr sp_el0, x20
    msr elr_el1, x19
    msr spsr_el1, xzr
    mov x0, x21
    mov x1, x22
    mov x2, xzr
    mov x3, xzr
    mov x4, xzr
    mov x5, xzr
    mov x6, xzr
    mov x7, xzr
    mov x8, xzr
    mov x9, xzr
    mov x10, xzr
    mov x11, xzr
    mov x12, xzr
    mov x13, xzr
    mov x14, xzr
    mov x15, xzr
    mov x16, xzr
    mov x17, xzr
    mov x18, xzr
    mov x19, xzr
    mov x20, xzr
    mov x21, xzr
    mov x22, xzr
    mov x29, xzr
    mov x30, xzr
    eret
"#
);

extern "C" {
    fn switch_to(old_sp: *mut usize, new_sp: usize);
    #[cfg_attr(not(feature = "autotest"), allow(dead_code))]
    fn task_trampoline();
    fn task_user_trampoline();
}

const FIRST_FILE_FD: u64 = 3;
const FILE_FDS: usize = 16;

#[derive(Clone, Copy)]
pub struct OpenFile {
    pub entry: core::num::NonZeroU64,
    pub offset: u32,
}

#[derive(Clone, Copy)]
enum Stream {
    File(OpenFile),
    Pipe(usize),
}

const PROC_NAME: usize = 24;
pub const PROC_RECORD: usize = 56;

struct Task {
    sp: usize,
    stack: usize,  // pila del kernel; 0 = pila de arranque, no se libera
    space: Option<AddrSpace>, // espacio de direcciones de usuario; None = tarea de kernel
    ttbr: u64,     // espacio de direcciones (TTBR0 con ASID)
    id: usize,
    name: [u8; PROC_NAME],
    cpu: u64,
    blocks: u32,
    wakes: u32,
    wake: u64,
    wait: Option<Wait>, // por que esta bloqueada
    files: [Option<OpenFile>; FILE_FDS],
    stdio: [Option<Stream>; 2],
    ret: u64,           // resultado que recibe al despertar de una espera
}

/// motivo de un bloqueo
#[derive(PartialEq)]
enum Wait {
    Network(u64),
    Child(usize), // espera a que termine el proceso con ese id
    Input,        // espera entrada de la consola
    Disk,         // espera que el disco termine una peticion
    Fs,           // espera que termine una operacion del sistema de archivos
    Pipe(usize, usize),
    GraphicalInput, // espera teclado o tableta
    Gpu,          // espera fin de un comando de la gpu
    DiskFree,     // espera a que otra tarea libere la cola del disco
}

enum Mode {
    Ready,
    Sleep,
    Block,
    Dead,
}

struct Sched {
    current: Option<Box<Task>>,
    idle: Option<Box<Task>>, // la tarea 0 cuando no esta corriendo: solo se elige si no hay nada mas
    ready: VecDeque<Box<Task>>,
    sleeping: Vec<Box<Task>>,
    blocked: Vec<Box<Task>>,
    zombies: Vec<Box<Task>>,
    exited: Vec<(usize, u64)>, // codigos de salida que nadie ha recogido todavia
    next_id: usize,
    switched_at: u64,
}

static mut S: Option<Sched> = None;
static NEED: AtomicBool = AtomicBool::new(false);

fn sched() -> &'static mut Sched {
    unsafe { (*addr_of_mut!(S)).as_mut().unwrap() }
}

/// convierte el hilo de arranque en la tarea 0
pub fn init() {
    let t = Box::new(Task { sp: 0, stack: 0, space: None, ttbr: mmu::kernel_ttbr(), id: 0, name: proc_name(b"idle"), cpu: 0, blocks: 0, wakes: 0, wake: 0, wait: None, files: [None; FILE_FDS], stdio: [None; 2], ret: 0 });
    unsafe {
        *addr_of_mut!(S) = Some(Sched {
            current: Some(t),
            idle: None,
            ready: VecDeque::new(),
            sleeping: Vec::new(),
            blocked: Vec::new(),
            zombies: Vec::new(),
            exited: Vec::new(),
            next_id: 1,
            switched_at: timer::count(),
        });
    }
}

// crea una tarea con su pila de kernel y un marco inicial para switch_to:
// x19-x22 llevan datos al trampolin, x30 es la direccion donde "retorna" switch_to.
fn new_task(regs: [usize; 4], trampoline: usize, space: Option<AddrSpace>, name: &[u8], stdio: [Option<Stream>; 2]) -> usize {
    let g = irq::save();
    let s = sched();
    let stack = pmm::alloc_pages(STACK_PAGES).expect("sin memoria para pila");
    let sp = stack + STACK_PAGES * pmm::PAGE - FRAME;
    unsafe {
        core::ptr::write_bytes(sp as *mut u8, 0, FRAME);
        for (i, r) in regs.iter().enumerate() {
            *((sp + 8 * i) as *mut usize) = *r;
        }
        *((sp + 88) as *mut usize) = trampoline;
    }
    let id = s.next_id;
    s.next_id += 1;
    let ttbr = space.as_ref().map_or(mmu::kernel_ttbr(), |sp| sp.ttbr());
    for (end, stream) in stdio.iter().enumerate() {
        if let Some(Stream::Pipe(id)) = stream {
            crate::pipe::acquire(*id, end);
        }
    }
    s.ready.push_back(Box::new(Task { sp, stack, space, ttbr, id, name: proc_name(name), cpu: 0, blocks: 0, wakes: 0, wake: 0, wait: None, files: [None; FILE_FDS], stdio, ret: 0 }));
    reprogram(s);
    irq::restore(g);
    id
}

/// tarea de kernel (solo la usa la bateria de pruebas)
#[cfg_attr(not(feature = "autotest"), allow(dead_code))]
pub fn spawn(f: fn()) -> usize {
    new_task([f as usize, 0, 0, 0], task_trampoline as *const () as usize, None, b"kernel", [None; 2])
}

/// ejecuta un programa del disco con argumentos (args[0] suele ser el nombre): lo lee de
/// albafs, lo carga en un espacio de direcciones propio, deja argc/argv en su pila y crea el
/// proceso, que arranca en EL0 en el punto de entrada del ELF
pub fn exec_args(name: &str, args: &[&[u8]]) -> Result<usize, &'static str> {
    exec_redirect(name, args, "", "", false, None)
}

pub fn exec_redirect(name: &str, args: &[&[u8]], input: &str, output: &str, append: bool, pipe: Option<(usize, usize)>) -> Result<usize, &'static str> {
    let data = fs::read_exec(name)?;
    let (mut space, entry) = AddrSpace::from_elf(&data)?;
    let (sp, argc, argv) = match space.push_args(args) {
        Ok(v) => v,
        Err(e) => {
            space.destroy();
            return Err(e);
        }
    };
    let Some(mut stdio) = redirect(input, output, append) else {
        space.destroy();
        return Err("no se pudo redirigir la entrada o la salida");
    };
    if let Some((id, end)) = pipe {
        stdio[end] = Some(Stream::Pipe(id));
    }
    Ok(new_task([entry, sp, argc, argv], task_user_trampoline as *const () as usize,
        Some(space), args.first().copied().unwrap_or(name.as_bytes()), stdio))

}

fn redirect(input: &str, output: &str, append: bool) -> Option<[Option<Stream>; 2]> {
    let mut stdio = sched().current.as_ref()?.stdio;
    let descriptor = |name| {
        Some(OpenFile { entry: core::num::NonZeroU64::new(fs::open(name)?)?, offset: 0 })
    };
    if !input.is_empty() {
        stdio[0] = Some(Stream::File(descriptor(input)?));
    }
    if !output.is_empty() {
        if input == output {
            return None;
        }
        if !append {
            fs::save_text(output, b"")?;
        } else if fs::open(output).is_none() {
            fs::create(output)?;
        }
        stdio[1] = Some(Stream::File(descriptor(output)?));
    }
    Some(stdio)
}

/// ejecuta un programa del disco sin argumentos
pub fn exec(name: &str) -> Result<usize, &'static str> {
    exec_args(name, &[name.as_bytes()])
}

/// el rango de usuario cae dentro de una region mapeada del proceso actual
pub fn user_range_ok(ptr: u64, len: u64, write: bool) -> bool {
    sched()
        .current
        .as_ref()
        .and_then(|t| t.space.as_ref())
        .is_some_and(|sp| sp.contains(ptr as usize, len as usize, write))
}

pub fn map_framebuffer(addr: usize, bytes: usize) -> Option<usize> {
    sched().current.as_mut()?.space.as_mut()?.map_framebuffer(addr, bytes)
}

pub fn current_page_counts() -> (u32, u32) {
    let task = sched().current.as_ref().unwrap();
    let (tables, user) = task.space.as_ref().map_or((0, 0), AddrSpace::page_counts);
    (tables + STACK_PAGES as u32, user)
}

pub fn open_file(entry: core::num::NonZeroU64) -> Option<u64> {
    let files = &mut sched().current.as_mut()?.files;
    let index = files.iter().position(Option::is_none)?;
    files[index] = Some(OpenFile { entry, offset: 0 });
    Some(FIRST_FILE_FD + index as u64)
}

fn file_slot(fd: u64) -> Option<&'static mut Option<OpenFile>> {
    let task = sched().current.as_mut()?;
    let index = fd.checked_sub(FIRST_FILE_FD)? as usize;
    task.files.get_mut(index)
}

pub fn file(fd: u64) -> Option<OpenFile> {
    if fd >= 2 {
        return *file_slot(fd)?;
    }
    match sched().current.as_ref()?.stdio[fd as usize]? {
        Stream::File(file) => Some(file),
        Stream::Pipe(_) => None,
    }
}

pub fn pipe(fd: u64) -> Option<usize> {
    match sched().current.as_ref()?.stdio.get(usize::try_from(fd).ok()?)?.as_ref()? {
        Stream::Pipe(id) => Some(*id),
        Stream::File(_) => None,
    }
}

pub fn set_file_offset(fd: u64, offset: u32) -> Option<()> {
    if fd < 2 {
        let Some(Stream::File(file)) = &mut sched().current.as_mut()?.stdio[fd as usize] else {
            return None;
        };
        file.offset = offset;
    } else {
        file_slot(fd)?.as_mut()?.offset = offset;
    }
    Some(())
}

pub fn close_file(fd: u64) -> Option<()> {
    if fd < 2 {
        if let Stream::Pipe(id) = sched().current.as_mut()?.stdio[fd as usize].take()? {
            crate::pipe::close(id, fd as usize);
        }
        return Some(());
    }
    file_slot(fd)?.take().map(|_| ())
}

#[no_mangle]
extern "C" fn task_main(entry: usize) -> ! {
    reap();
    let f: fn() = unsafe { core::mem::transmute(entry) };
    f();
    exit()
}

#[no_mangle]
extern "C" fn task_user_start() {
    reap();
}

fn reap() {
    let s = sched();
    for mut z in s.zombies.drain(..) {
        if z.stack != 0 {
            pmm::free_pages(z.stack, STACK_PAGES);
        }
        if let Some(space) = z.space.take() {
            space.destroy();
        }
    }
}

/// reprograma el timer para el proximo evento que lo necesite, o lo apaga si no hay ninguno:
/// - hay otras tareas listas: el final del tick actual (turno de 100 ms como maximo)
/// - hay tareas dormidas: el instante en que despierta la primera
/// sin ninguno de los dos, el procesador no recibe interrupciones de timer.
fn reprogram(s: &Sched) {
    let now = timer::ticks();
    let mut next = u64::MAX;
    if !s.ready.is_empty() {
        next = now + 1;
    }
    for t in &s.sleeping {
        next = next.min(t.wake);
    }
    if next == u64::MAX {
        timer::disarm();
    } else {
        timer::arm(next.max(now + 1));
    }
}

fn wake_sleepers(s: &mut Sched) {
    let now = timer::ticks();
    let mut i = 0;
    while i < s.sleeping.len() {
        if s.sleeping[i].wake <= now {
            let mut t = s.sleeping.swap_remove(i);
            t.wakes = t.wakes.saturating_add(1);
            s.ready.push_back(t);
        } else {
            i += 1;
        }
    }
}

// irq debe estar enmascarada al llamar
fn switch_away(mode: Mode) {
    let s = sched();
    wake_sleepers(s);
    // siguiente tarea: la primera lista; la tarea idle (0) solo si no queda ninguna otra
    let next = match s.ready.pop_front() {
        Some(t) => t,
        None => {
            if let Mode::Ready = mode {
                // nadie mas quiere la cpu: la tarea actual sigue (sea idle o no)
                reprogram(s);
                return;
            }
            match s.idle.take() {
                Some(t) => t,
                None => panic!("no hay tareas listas"),
            }
        }
    };
    let mut cur = s.current.take().unwrap();
    let now = timer::count();
    if cur.id != 0 {
        cur.cpu = cur.cpu.saturating_add(now.wrapping_sub(s.switched_at));
    }
    s.switched_at = now;
    if matches!(mode, Mode::Sleep | Mode::Block) {
        cur.blocks = cur.blocks.saturating_add(1);
    }
    let old_sp: *mut usize = &mut cur.sp;
    let new_sp = next.sp;
    mmu::switch_ttbr(next.ttbr);
    s.current = Some(next);
    match mode {
        // la idle no entra en la rotacion: se aparta hasta que no haya nada mas que correr
        Mode::Ready if cur.id == 0 => s.idle = Some(cur),
        Mode::Ready => s.ready.push_back(cur),
        Mode::Sleep => s.sleeping.push(cur),
        Mode::Block => s.blocked.push(cur),
        Mode::Dead => s.zombies.push(cur),
    }
    reprogram(s);
    unsafe { switch_to(old_sp, new_sp) };
    // aqui se vuelve cuando esta tarea retoma la cpu
    reap();
}

pub fn current_id() -> usize {
    sched().current.as_ref().unwrap().id
}

fn proc_name(name: &[u8]) -> [u8; PROC_NAME] {
    let mut result = [0; PROC_NAME];
    let mut end = name.len().min(PROC_NAME);
    while end > 0 && core::str::from_utf8(&name[..end]).is_err() {
        end -= 1;
    }
    for (byte, &source) in result.iter_mut().zip(&name[..end]) {
        *byte = if source.is_ascii_control() { b'?' } else { source };
    }
    result
}

pub fn procinfo(index: usize) -> Option<[u8; PROC_RECORD]> {
    let g = irq::save();
    let s = sched();
    let record = s.current.iter().map(|t| (t, 1u8))
        .chain(s.idle.iter().map(|t| (t, 0)))
        .chain(s.ready.iter().map(|t| (t, 0)))
        .chain(s.sleeping.iter().map(|t| (t, 2)))
        .chain(s.blocked.iter().map(|t| (t, 3)))
        .nth(index)
        .map(|(task, state)| {
            let live = if state == 1 && task.id != 0 {
                timer::count().wrapping_sub(s.switched_at)
            } else {
                0
            };
            let mut record = [0; PROC_RECORD];
            record[..8].copy_from_slice(&(task.id as u64).to_le_bytes());
            record[8..16].copy_from_slice(&timer::counts_to_us(task.cpu.saturating_add(live)).to_le_bytes());
            record[16..20].copy_from_slice(&task.blocks.to_le_bytes());
            record[20..24].copy_from_slice(&task.wakes.to_le_bytes());
            record[24] = state;
            record[32..].copy_from_slice(&task.name);
            record
        });
    irq::restore(g);
    record
}

pub fn yield_now() {
    let g = irq::save();
    switch_away(Mode::Ready);
    irq::restore(g);
}

// se entra con irq enmascarada desde la comprobación del dispositivo.
// espera y plazo comparten la misma entrada, sin duplicar la tarea.
pub fn wait_network(token: u64, ticks: u64) {
    sched().current.as_mut().unwrap().wait = Some(Wait::Network(token));
    sleep(ticks);
    sched().current.as_mut().unwrap().wait = None;
}

// tras el eoi, wake_sleepers contabiliza y mueve una sola vez a cada tarea.
pub fn wake_network(token: u64) {
    for t in &mut sched().sleeping {
        if t.wait == Some(Wait::Network(token)) {
            t.wake = 0;
            NEED.store(true, Ordering::Relaxed);
        }
    }
}

pub fn sleep(ticks: u64) {
    let g = irq::save();
    sched().current.as_mut().unwrap().wake = timer::ticks() + ticks;
    switch_away(Mode::Sleep);
    irq::restore(g);
}

const ERR: u64 = u64::MAX;
const MAX_EXITED: usize = 32;

/// termina la tarea actual con un codigo de salida. despierta a quien la esperaba; si nadie la
/// espera, el codigo queda guardado (hasta 32) para un `wait_child` posterior.
pub fn exit_with(code: u64) -> ! {
    irq::save();
    crate::net::release();
    for fd in 0..2 {
        close_file(fd);
    }
    let s = sched();
    let id = s.current.as_ref().unwrap().id;
    let mut waited = false;
    let mut i = 0;
    while i < s.blocked.len() {
        if s.blocked[i].wait == Some(Wait::Child(id)) {
            let mut t = s.blocked.swap_remove(i);
            t.wait = None;
            t.ret = code;
            t.wakes = t.wakes.saturating_add(1);
            s.ready.push_back(t);
            waited = true;
        } else {
            i += 1;
        }
    }
    if !waited {
        if s.exited.len() == MAX_EXITED {
            s.exited.remove(0);
        }
        s.exited.push((id, code));
    }
    switch_away(Mode::Dead);
    unreachable!()
}

pub fn exit() -> ! {
    exit_with(0)
}

fn is_alive(s: &Sched, id: usize) -> bool {
    s.current.as_ref().is_some_and(|t| t.id == id)
        || s.ready.iter().any(|t| t.id == id)
        || s.sleeping.iter().any(|t| t.id == id)
        || s.blocked.iter().any(|t| t.id == id)
}

/// espera a que termine el proceso `pid` y devuelve su codigo de salida (u64::MAX si no existe)
pub fn wait_child(pid: usize) -> u64 {
    let g = irq::save();
    let s = sched();
    let ret = if let Some(i) = s.exited.iter().position(|e| e.0 == pid) {
        s.exited.remove(i).1
    } else if pid == s.current.as_ref().unwrap().id || !is_alive(s, pid) {
        ERR
    } else {
        s.current.as_mut().unwrap().wait = Some(Wait::Child(pid));
        switch_away(Mode::Block);
        sched().current.as_ref().unwrap().ret
    };
    irq::restore(g);
    ret
}

/// bloquea la tarea actual hasta que `wake_input` la despierte.
pub fn wait_input() {
    let g = irq::save();
    sched().current.as_mut().unwrap().wait = Some(Wait::Input);
    switch_away(Mode::Block);
    irq::restore(g);
}

/// despierta a las tareas que esperan entrada de la consola (se llama desde la irq)
pub fn wake_input() {
    let s = sched();
    let mut i = 0;
    while i < s.blocked.len() {
        if s.blocked[i].wait == Some(Wait::Input) {
            let mut t = s.blocked.swap_remove(i);
            t.wait = None;
            t.wakes = t.wakes.saturating_add(1);
            s.ready.push_back(t);
            NEED.store(true, Ordering::Relaxed); // que el lector corra en cuanto acabe la irq
        } else {
            i += 1;
        }
    }
}

/// bloquea la tarea actual hasta que `wake_disk` la despierte. quien llama debe tener las
/// interrupciones enmascaradas y haber comprobado que la peticion aun no ha terminado.
pub fn wait_disk() {
    sched().current.as_mut().unwrap().wait = Some(Wait::Disk);
    switch_away(Mode::Block);
}

/// espera el turno para usar la cola; irq debe estar enmascarada.
pub fn wait_disk_free() {
    wait_turn(Wait::DiskFree);
}

pub fn wait_pipe(id: usize, end: usize) {
    wait_turn(Wait::Pipe(id, end));
}

pub fn wake_pipe(id: usize, end: usize) {
    if wake_turn(Wait::Pipe(id, end)) {
        NEED.store(true, Ordering::Relaxed);
    }
}

pub fn wait_graphical_input() {
    wait_turn(Wait::GraphicalInput);
}

pub fn wake_graphical_input() {
    if wake_turn(Wait::GraphicalInput) {
        NEED.store(true, Ordering::Relaxed);
    }
}

pub fn wait_gpu() {
    wait_turn(Wait::Gpu);
}

pub fn wake_gpu() {
    if wake_turn(Wait::Gpu) {
        NEED.store(true, Ordering::Relaxed);
    }
}

pub fn wait_fs() {
    wait_turn(Wait::Fs);
}

fn wait_turn(reason: Wait) {
    sched().current.as_mut().unwrap().wait = Some(reason);
    switch_away(Mode::Block);
}

/// despierta a quienes esperan el turno; irq debe estar enmascarada.
pub fn wake_disk_free() {
    wake_turn(Wait::DiskFree);
}

pub fn wake_fs() {
    wake_turn(Wait::Fs);
}

fn wake_turn(reason: Wait) -> bool {
    let reason = Some(reason);
    let s = sched();
    let mut woke = false;
    let mut i = 0;
    while i < s.blocked.len() {
        if s.blocked[i].wait == reason {
            let mut t = s.blocked.swap_remove(i);
            t.wait = None;
            t.wakes = t.wakes.saturating_add(1);
            s.ready.push_back(t);
            woke = true;
        } else {
            i += 1;
        }
    }
    woke
}

/// despierta a las tareas que esperan al disco (se llama desde la irq)
pub fn wake_disk() {
    let s = sched();
    let mut i = 0;
    while i < s.blocked.len() {
        if s.blocked[i].wait == Some(Wait::Disk) {
            let mut t = s.blocked.swap_remove(i);
            t.wait = None;
            t.wakes = t.wakes.saturating_add(1);
            s.ready.push_back(t);
            NEED.store(true, Ordering::Relaxed);
        } else {
            i += 1;
        }
    }
}

/// llamado por el timer en cada tick
pub fn on_tick() {
    NEED.store(true, Ordering::Relaxed);
}

/// llamado al final del manejador de irq, ya hecho el EOI
pub fn preempt_check() {
    if NEED.swap(false, Ordering::Relaxed) {
        switch_away(Mode::Ready);
    }
}
