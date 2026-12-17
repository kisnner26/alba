// virtio-net para la red de usuario de qemu. una página bajo demanda:
// dos colas de un descriptor, con un búfer independiente por sentido.
use crate::{
    gic, irq, pmm,
    virtio::{self, Mmio},
};
use core::ptr::addr_of_mut;
use core::sync::atomic::{fence, Ordering};

const RX: usize = 0;
const TX: usize = 1;
const HALF: usize = pmm::PAGE / 2;
const AVAIL: usize = 16;
const USED: usize = 32;
const BUFFER: usize = 64;
const HEADER: usize = 12;
const LOCAL: [u8; 4] = [10, 0, 2, 15];
const ROUTER: [u8; 4] = [10, 0, 2, 2];

struct Device {
    mmio: Mmio,
    page: usize,
    mac: [u8; 6],
    posted: [u16; 2],
    sequence: u64,
    router: Option<[u8; 6]>,
}

static mut NIC: Option<Device> = None;

impl Device {
    fn new() -> Option<Self> {
        let mmio = virtio::find(1)?;
        let ready = mmio.negotiate(1 << 5)?; // virtio_net_f_mac
        let page = pmm::alloc_pages(1)?;
        // página privada de dma, identidad en qemu. las colas aún están inactivas.
        unsafe { core::ptr::write_bytes(page as *mut u8, 0, pmm::PAGE) };
        for queue in [RX, TX] {
            let base = page + queue * HALF;
            if mmio.queue(queue as u32, base, 1, AVAIL, USED).is_none() {
                mmio.write(virtio::STATUS, 0);
                pmm::free_pages(page, 1);
                return None;
            }
            // descriptor cero, la entrada cero del anillo ya apunta a él.
            unsafe {
                (base as *mut u64).write((base + BUFFER) as u64);
                if queue == RX {
                    ((base + 8) as *mut u32).write((HALF - BUFFER) as u32);
                    ((base + 12) as *mut u16).write(2);
                }
            }
        }
        let mut mac = [0; 6];
        mac.copy_from_slice(&mmio.config_u64(0).to_le_bytes()[..6]);
        let mut dev = Self {
            mmio,
            page,
            mac,
            posted: [0; 2],
            sequence: 0,
            router: None,
        };
        mmio.write(virtio::STATUS, ready | virtio::ST_DRIVER_OK);
        dev.post(RX);
        gic::enable(mmio.irq());
        Some(dev)
    }

    fn post(&mut self, q: usize) {
        self.posted[q] = self.posted[q].wrapping_add(1);
        fence(Ordering::SeqCst);
        // cada anillo tiene un solo descriptor y un índice de 16 bits.
        unsafe { ((self.page + q * HALF + AVAIL + 2) as *mut u16).write_volatile(self.posted[q]) };
        fence(Ordering::SeqCst);
        self.mmio.write(virtio::QUEUE_NOTIFY, q as u32);
    }

    fn returned(&self, q: usize) -> bool {
        // el índice cambia por dma; la barrera precede la lectura del búfer.
        let used = unsafe { ((self.page + q * HALF + USED + 2) as *const u16).read_volatile() };
        fence(Ordering::SeqCst);
        used == self.posted[q]
    }

    fn request(&mut self) -> Option<u64> {
        if !self.returned(TX) {
            return None;
        }
        let base = self.page + HALF;
        // el descriptor de envío vuelve a ser nuestro. cabecera virtio sin offloads.
        let packet = unsafe {
            ((base + 8) as *mut u32).write((HEADER + 42) as u32);
            core::slice::from_raw_parts_mut((base + BUFFER + HEADER) as *mut u8, 42)
        };
        packet[..6].fill(255);
        packet[6..12].copy_from_slice(&self.mac);
        packet[12..22].copy_from_slice(&[8, 6, 0, 1, 8, 0, 6, 4, 0, 1]);
        packet[22..28].copy_from_slice(&self.mac);
        packet[28..32].copy_from_slice(&LOCAL);
        packet[38..42].copy_from_slice(&ROUTER);
        self.router = None;
        self.sequence += 1;
        self.post(TX);
        Some(self.sequence)
    }

    fn receive(&mut self) {
        if !self.returned(RX) {
            return;
        }
        // solo se lee el prefijo de una trama devuelta, dentro de la mitad de recepción.
        unsafe {
            let id = ((self.page + USED + 4) as *const u32).read_volatile();
            let len = ((self.page + USED + 8) as *const u32).read_volatile() as usize;
            if id == 0 && (HEADER + 42..=HALF - BUFFER).contains(&len) {
                let p = core::slice::from_raw_parts((self.page + BUFFER + HEADER) as *const u8, 42);
                if p[..6] == self.mac
                    && p[12..22] == [8, 6, 0, 1, 8, 0, 6, 4, 0, 2]
                    && p[6..12] == p[22..28]
                    && p[6] & 1 == 0
                    && p[6..12] != [0; 6]
                    && p[28..32] == ROUTER
                    && p[32..38] == self.mac
                    && p[38..42] == LOCAL
                {
                    self.router = p[6..12].try_into().ok();
                }
            }
        }
        self.post(RX);
    }
}

pub fn irq(id: u32) -> bool {
    // núcleo único con interrupciones enmascaradas.
    let Some(dev) = (unsafe { &mut *addr_of_mut!(NIC) }) else {
        return false;
    };
    if dev.mmio.irq() != id {
        return false;
    }
    let status = dev.mmio.read(virtio::INTERRUPT_STATUS);
    dev.mmio.write(virtio::INTERRUPT_ACK, status);
    if status & 1 != 0 {
        dev.receive();
    }
    true
}

pub fn gateway(token: u64) -> Option<u64> {
    let guard = irq::save();
    // serializa el acceso con el manejador de interrupciones del mismo núcleo.
    let nic = unsafe { &mut *addr_of_mut!(NIC) };
    if token == 0 && nic.is_none() {
        *nic = Device::new();
    }
    let result = nic.as_mut().and_then(|dev| {
        if token == 0 {
            dev.request()
        } else {
            Some((dev.sequence == token && dev.router.is_some()) as u64)
        }
    });
    irq::restore(guard);
    result
}
