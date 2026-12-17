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
    owner: u64,
    port: u16,
    txid: [u8; 2],
    answer: [u8; 512],
    answer_len: usize,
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
            owner: 0,
            port: 0,
            txid: [0; 2],
            answer: [0; 512],
            answer_len: 0,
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
        packet[32..38].fill(0);
        self.port = 0;
        self.owner = 0;
        self.router = None;
        self.sequence += 1;
        self.post(TX);
        Some(self.sequence)
    }

    // una consulta de hasta 512 bytes al resolvedor de la red de usuario de qemu.
    fn query(&mut self, data: &[u8]) -> Option<u64> {
        let router = self.router?;
        if !self.returned(TX) || !(12..=512).contains(&data.len()) {
            return None;
        }
        let base = self.page + HALF;
        // tx está devuelto. la cabecera virtio permanece a cero.
        let p = unsafe {
            ((base + 8) as *mut u32).write((HEADER + 42 + data.len()) as u32);
            core::slice::from_raw_parts_mut((base + BUFFER + HEADER) as *mut u8, 554)
        };
        self.port = 0xc000 | (crate::timer::count() as u16 & 0x3fff);
        p[..6].copy_from_slice(&router);
        p[6..12].copy_from_slice(&self.mac);
        p[12..34].copy_from_slice(&[
            8, 0, 0x45, 0, 0, 0, 0, 0, 0x40, 0, 64, 17, 0, 0, 10, 0, 2, 15, 10, 0, 2, 3,
        ]);
        p[16..18].copy_from_slice(&(28 + data.len() as u16).to_be_bytes());
        let sum = checksum(&p[14..34], 0);
        p[24..26].copy_from_slice(&sum.to_be_bytes());
        p[34..36].copy_from_slice(&self.port.to_be_bytes());
        p[36..38].copy_from_slice(&53u16.to_be_bytes());
        let len = 8 + data.len() as u16;
        p[38..40].copy_from_slice(&len.to_be_bytes());
        p[40..42].fill(0);
        p[42..42 + data.len()].copy_from_slice(data);
        let sum = checksum(&p[34..42 + data.len()], pseudo(len));
        p[40..42].copy_from_slice(&if sum == 0 { u16::MAX } else { sum }.to_be_bytes());
        self.sequence += 1;
        self.owner = crate::sched::current_id() as u64;
        self.answer_len = 0;
        self.txid = [data[0], data[1]];
        self.post(TX);
        Some(self.sequence)
    }

    fn accept(&mut self, p: &[u8]) {
        if p.len() < 54
            || self.port == 0
            || p[..6] != self.mac
            || p[12..15] != [8, 0, 0x45]
            || p[20] & !0x40 != 0
            || p[21] != 0
            || p[23] != 17
            || p[26..30] != [10, 0, 2, 3]
            || p[30..34] != LOCAL
            || p[34..36] != [0, 53]
            || p[36..38] != self.port.to_be_bytes()
            || p[42..44] != self.txid
            || checksum(&p[14..34], 0) != 0
        {
            return;
        }
        let len = u16::from_be_bytes([p[38], p[39]]);
        if !(20..=520).contains(&len)
            || p[16..18] != (len + 20).to_be_bytes()
            || p.len() < 34 + len as usize
        {
            return;
        }
        let udp = &p[34..34 + len as usize];
        if p[40..42] != [0, 0] && checksum(udp, pseudo(len)) != 0 {
            return;
        }
        self.answer_len = len as usize - 8;
        self.answer[..self.answer_len].copy_from_slice(&udp[8..]);
        self.port = 0;
        crate::sched::wake_network(self.sequence);
    }
    fn receive(&mut self) {
        if !self.returned(RX) {
            return;
        }
        // solo se lee la longitud validada de la trama devuelta, dentro de la mitad de recepción.
        unsafe {
            let id = ((self.page + USED + 4) as *const u32).read_volatile();
            let len = ((self.page + USED + 8) as *const u32).read_volatile() as usize;
            if id == 0 && (HEADER + 42..=HALF - BUFFER).contains(&len) {
                let p = core::slice::from_raw_parts(
                    (self.page + BUFFER + HEADER) as *const u8,
                    len - HEADER,
                );
                if p[12..14] == [8, 0] {
                    self.accept(p);
                } else if p[..6] == self.mac
                    && p[12..22] == [8, 6, 0, 1, 8, 0, 6, 4, 0, 2]
                    && p[6..12] == p[22..28]
                    && p[6] & 1 == 0
                    && p[6..12] != [0; 6]
                    && p[28..32] == ROUTER
                    && p[32..38] == self.mac
                    && p[38..42] == LOCAL
                {
                    self.router = p[6..12].try_into().ok();
                    if self.port == 0 {
                        crate::sched::wake_network(self.sequence);
                    }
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

// suma de la pseudocabecera ipv4 para 10.0.2.15 y 10.0.2.3, en ambos sentidos.
fn pseudo(len: u16) -> u32 {
    0x0a00 + 0x020f + 0x0a00 + 0x0203 + 17 + u32::from(len)
}

fn checksum(data: &[u8], mut sum: u32) -> u16 {
    let mut words = data.chunks_exact(2);
    for pair in &mut words {
        sum += u16::from_be_bytes([pair[0], pair[1]]) as u32;
    }
    if let [last] = words.remainder() {
        sum += (*last as u32) << 8;
    }
    while sum > 65535 {
        sum = (sum & 65535) + (sum >> 16);
    }
    !sum as u16
}

pub fn dns(buf: &mut [u8], token: u64) -> Option<u64> {
    let guard = irq::save();
    // el mismo bloqueo que protege las colas frente a la irq.
    let nic = unsafe { &mut *addr_of_mut!(NIC) };
    let result = nic.as_mut().and_then(|dev| {
        if token == 0 {
            return dev.query(buf);
        }
        if dev.owner != crate::sched::current_id() as u64 || token != dev.sequence {
            return None;
        }
        let n = dev.answer_len;
        buf.get_mut(..n)?.copy_from_slice(&dev.answer[..n]);
        Some(n as u64)
    });
    irq::restore(guard);
    result
}

// comprobar y dormir bajo la misma máscara evita perder la respuesta entre
// ambas operaciones. ninguna referencia al dispositivo cruza el cambio de tarea.
pub fn wait(token: u64) {
    let guard = irq::save();
    // la irq y las otras tareas no pueden modificar nic en esta sección.
    let delay = unsafe { &*addr_of_mut!(NIC) }.as_ref().and_then(|dev| {
        if dev.sequence != token || token == 0 {
            None
        } else if dev.port != 0 {
            Some(30)
        } else if dev.router.is_none() {
            Some(2)
        } else {
            None
        }
    });
    if let Some(ticks) = delay {
        crate::sched::wait_network(token, ticks);
    }
    irq::restore(guard);
}
