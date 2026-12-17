// gestor de memoria fisica: bitmap de paginas de 4 KiB (1 = ocupada).
// admite rangos contiguos, que se necesitan para buffers de DMA y el framebuffer.
// dos zonas: kernel (solo EL1) y usuario (accesible desde EL0), segun el mapa de mmu.rs.
// el extremo superior procede del mapa de ram que valida la mmu.

use crate::mmu::{self, KERNEL_ZONE_END, MAX_RAM, RAM_BASE};
use core::ptr::{addr_of, addr_of_mut};

pub const PAGE: usize = 4096;
const MAX_PAGES: usize = MAX_RAM / PAGE;

fn npages() -> usize {
    (mmu::ram_end() - RAM_BASE) / PAGE
}

#[derive(Clone, Copy)]
pub enum Zone {
    Kernel = 0,
    User = 1,
}

extern "C" {
    static __stack_top: u8;
}

struct ZoneState {
    lo: usize, // paginas [lo, hi)
    hi: usize,
    hint: usize,
}

static mut BITMAP: [u64; MAX_PAGES / 64] = [0; MAX_PAGES / 64];
static mut ZONES: [ZoneState; 2] = [
    ZoneState { lo: 0, hi: 0, hint: 0 },
    ZoneState { lo: 0, hi: 0, hint: 0 },
];
static mut FREE: usize = 0;

unsafe fn bitmap() -> &'static mut [u64; MAX_PAGES / 64] {
    &mut *addr_of_mut!(BITMAP)
}

unsafe fn zones() -> &'static mut [ZoneState; 2] {
    &mut *addr_of_mut!(ZONES)
}

unsafe fn used(p: usize) -> bool {
    bitmap()[p / 64] >> (p % 64) & 1 == 1
}

unsafe fn set(p: usize, v: bool) {
    if v {
        bitmap()[p / 64] |= 1 << (p % 64);
    } else {
        bitmap()[p / 64] &= !(1 << (p % 64));
    }
}

fn page_of(addr: usize) -> usize {
    (addr - RAM_BASE) / PAGE
}

fn align_up(a: usize) -> usize {
    (a + PAGE - 1) & !(PAGE - 1)
}

pub fn init() {
    // una sola vez, antes de habilitar interrupciones. el arranque pone a
    // cero el bitmap en bss y ambas zonas cubren [kfirst, npages).
    unsafe {
        let kfirst = page_of(align_up(addr_of!(__stack_top) as usize));
        for p in 0..kfirst {
            set(p, true);
        }
        let kend = page_of(KERNEL_ZONE_END);
        let ufirst = kend;
        let z = zones();
        z[0] = ZoneState { lo: kfirst, hi: kend, hint: kfirst };
        z[1] = ZoneState { lo: ufirst, hi: npages(), hint: ufirst };
        FREE = npages() - kfirst;
    }
}

/// reserva `n` paginas contiguas en la zona; devuelve la direccion fisica (= virtual)
pub fn alloc_zone(zone: Zone, n: usize) -> Option<usize> {
    unsafe {
        let z = &mut zones()[zone as usize];
        let len = z.hi - z.lo;
        let mut run = 0;
        let mut start = 0;
        for off in 0..len {
            let p = z.lo + (z.hint - z.lo + off) % len;
            if p == z.lo {
                run = 0;
            }
            if used(p) {
                run = 0;
                continue;
            }
            if run == 0 {
                start = p;
            }
            run += 1;
            if run == n {
                for q in start..start + n {
                    set(q, true);
                }
                FREE -= n;
                z.hint = if start + n < z.hi { start + n } else { z.lo };
                return Some(RAM_BASE + start * PAGE);
            }
        }
        None
    }
}

/// paginas del kernel (heap, pilas)
pub fn alloc_pages(n: usize) -> Option<usize> {
    alloc_zone(Zone::Kernel, n)
}

pub fn free_pages(addr: usize, n: usize) {
    unsafe {
        let start = page_of(addr);
        for q in start..start + n {
            set(q, false);
        }
        FREE += n;
        for z in zones().iter_mut() {
            if start >= z.lo && start < z.hi && start < z.hint {
                z.hint = start;
            }
        }
    }
}

/// marca como ocupado un rango fisico que no debe entregarse (por ejemplo el DTB)
pub fn reserve(addr: usize, len: usize) {
    unsafe {
        let first = page_of(addr & !(PAGE - 1));
        let last = page_of(align_up(addr + len));
        for p in first..last.min(npages()) {
            if !used(p) {
                set(p, true);
                FREE -= 1;
            }
        }
    }
}

pub fn free_kib() -> usize {
    unsafe { FREE * PAGE / 1024 }
}

pub fn total_kib() -> usize {
    (mmu::ram_end() - RAM_BASE) / 1024
}

/// páginas libres y ocupadas, incluidas las regiones reservadas del kernel.
pub fn zone_counts(user: bool) -> (u32, u32) {
    let g = crate::irq::save();
    let boundary = page_of(KERNEL_ZONE_END) / 64;
    let (start, end) = if user { (boundary, npages().div_ceil(64)) } else { (0, boundary) };
    let mut allocated = 0;
    // la sección crítica impide que se modifique el mapa durante la medición.
    let words = unsafe { &bitmap()[start..end] };
    for (index, &word) in words.iter().enumerate() {
        let remaining = (npages() - (index + start) * 64).min(64);
        allocated += (word & (u64::MAX >> (64 - remaining))).count_ones();
    }
    let total = (npages().min(end * 64) - start * 64) as u32;
    crate::irq::restore(g);
    (total - allocated, allocated)
}
