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
    flows: [Flow; 2],
}

// un flujo por proceso. el dueño cero indica una ranura libre.
struct Flow {
    sequence: u64,
    peer: u64,
    owner: u64,
    port: u16,
    next_port: u16,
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
            flows: [const {
                Flow {
                    sequence: 0,
                    peer: 0,
                    owner: 0,
                    port: 0,
                    next_port: 0,
                    txid: [0; 2],
                    answer: [0; 512],
                    answer_len: 0,
                    router: None,
                }
            }; 2],
        };
        mmio.write(virtio::STATUS, ready | virtio::ST_DRIVER_OK);
        for flow in &mut dev.flows {
            flow.next_port = crate::timer::count() as u16;
        }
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

    fn own(&self) -> Option<usize> {
        let pid = crate::sched::current_id() as u64;
        self.flows.iter().position(|f| f.owner == pid)
    }

    fn request(&mut self) -> Option<u64> {
        let index = self
            .own()
            .or_else(|| self.flows.iter().position(|f| f.owner == 0))?;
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
        self.sequence += 1;
        let f = &mut self.flows[index];
        f.owner = crate::sched::current_id() as u64;
        f.sequence = self.sequence;
        f.router = None;
        f.port = 0;
        f.peer = 0;
        f.answer_len = 0;
        self.post(TX);
        Some(self.sequence)
    }

    // un flujo por dueño. ip y puertos se fijan al abrir y son propiedad del proceso.
    fn send(&mut self, data: &[u8], peer: u64, token: u64) -> Option<u64> {
        let index = self.own()?;
        let tcp = peer != 0;

        if !self.returned(TX) {
            return None;
        }
        let flow = &mut self.flows[index];
        let router = flow.router?;
        let (proto, dst, port, flags, header, payload) = if tcp {
            let flags = *data.get(8)?;
            if !(9..=449).contains(&data.len())
                || (!matches!(peer as u16, 80 | 443 | 8080) && peer != (0x0a000202 << 16 | 8081))
                || peer >> 48 != 0
                || !matches!(flags, 2 | 16 | 17 | 24)
                || (token == 0 && flags != 2)
                || (flags != 24 && data.len() != 9)
            {
                return None;
            }
            (
                6u8,
                (peer >> 16) as u32,
                peer as u16,
                flags,
                if flags == 2 { 24 } else { 20 },
                &data[9..],
            )
        } else {
            if !(12..=512).contains(&data.len()) {
                return None;
            }
            flow.txid = [data[0], data[1]];
            (17, 0x0a000203, 53, 0, 8, data)
        };
        if token == 0 {
            // reservar la paridad de cada ranura y evitar reutilizar el último puerto.
            flow.next_port = flow.next_port.wrapping_add(1);
            flow.port = 0xc000 | ((flow.next_port & 0x1fff) << 1) | index as u16;
            self.sequence += 1;
            flow.sequence = self.sequence;
            flow.peer = peer;
            flow.answer_len = 0;
        } else if token != flow.sequence || flow.peer != peer {
            return None;
        }
        let len = (header + payload.len()) as u16;
        let base = self.page + HALF;
        // tx devuelto y longitud acotada a 520 bytes de transporte.
        let p = unsafe {
            ((base + 8) as *mut u32).write((HEADER + 34) as u32 + u32::from(len));
            core::slice::from_raw_parts_mut((base + BUFFER + HEADER) as *mut u8, 554)
        };
        p[..6].copy_from_slice(&router);
        p[6..12].copy_from_slice(&self.mac);
        p[12..30].copy_from_slice(&[
            8, 0, 0x45, 0, 0, 0, 0, 0, 0x40, 0, 64, proto, 0, 0, 10, 0, 2, 15,
        ]);
        p[30..34].copy_from_slice(&dst.to_be_bytes());
        p[16..18].copy_from_slice(&(20 + len).to_be_bytes());
        let sum = checksum(&p[14..34], 0);
        p[24..26].copy_from_slice(&sum.to_be_bytes());
        p[34..36].copy_from_slice(&flow.port.to_be_bytes());
        p[36..38].copy_from_slice(&port.to_be_bytes());
        let at = if tcp {
            p[38..46].copy_from_slice(&data[..8]);
            p[46..58].copy_from_slice(&[
                (header * 4) as u8,
                flags,
                1,
                184,
                0,
                0,
                0,
                0,
                2,
                4,
                1,
                184,
            ]);
            50
        } else {
            p[38..40].copy_from_slice(&len.to_be_bytes());
            p[40..42].fill(0);
            40
        };
        p[34 + header..34 + len as usize].copy_from_slice(payload);
        let sum = checksum(&p[34..34 + len as usize], pseudo(dst, proto, len));
        p[at..at + 2].copy_from_slice(&if sum == 0 && !tcp { 65535 } else { sum }.to_be_bytes());
        let id = flow.sequence;
        self.post(TX);
        Some(id)
    }

    fn accept(&mut self, p: &[u8]) {
        if p.len() < 54 {
            return;
        }
        // la paridad selecciona la ranura, el puerto completo valida la trama.
        let flow = &mut self.flows[usize::from(p[37] & 1)];
        if flow.port == 0
            || p[..6] != self.mac
            || p[12..15] != [8, 0, 0x45]
            || p[20] & !0x40 != 0
            || p[21] != 0
            || p[30..34] != LOCAL
            || p[36..38] != flow.port.to_be_bytes()
            || checksum(&p[14..34], 0) != 0
        {
            return;
        }
        let tcp = flow.peer != 0;
        let (proto, dst, port) = if tcp {
            (6, (flow.peer >> 16) as u32, flow.peer as u16)
        } else {
            (17, 0x0a000203, 53)
        };
        if p[23] != proto || p[26..30] != dst.to_be_bytes() || p[34..36] != port.to_be_bytes() {
            return;
        }
        let Some(len) = u16::from_be_bytes([p[16], p[17]]).checked_sub(20) else {
            return;
        };
        let Some(segment) = p.get(34..34 + len as usize) else {
            return;
        };
        if len < 20
            || len > 520
            || ((tcp || p[40..42] != [0, 0]) && checksum(segment, pseudo(dst, proto, len)) != 0)
        {
            return;
        }
        let bytes = if tcp {
            if len > 512 {
                return;
            }
            let h = usize::from(segment[12] >> 4) * 4;
            if h < 20 || h > segment.len() {
                return;
            }
            // un segmento con datos puede sustituir una confirmación sin datos.
            if flow.answer_len != 0
                && (flow.answer[13] != 16
                    || flow.answer_len != usize::from(flow.answer[12] >> 4) * 4)
            {
                return;
            }
            segment
        } else {
            if p[38..40] != len.to_be_bytes() || p[42..44] != flow.txid {
                return;
            }
            flow.port = 0;
            &segment[8..]
        };
        flow.answer_len = bytes.len();
        flow.answer[..bytes.len()].copy_from_slice(bytes);
        crate::sched::wake_network(flow.sequence);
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
                    // la puerta de enlace es la misma para todos los solicitantes.
                    for flow in &mut self.flows {
                        if flow.owner != 0 && flow.router.is_none() {
                            flow.router = p[6..12].try_into().ok();
                            crate::sched::wake_network(flow.sequence);
                        }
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
        if dev.returned(TX) {
            crate::sched::wake_network(TX_READY);
        }
    }
    true
}

const TX_READY: u64 = u64::MAX;

// un descriptor compartido. dormir con plazo si la dma aún lo retiene.
// se llama con irq enmascaradas y se comprueba de nuevo antes de escribir.
fn wait_tx() {
    // la referencia termina antes de ceder la cpu.
    let busy = unsafe { &*addr_of_mut!(NIC) }
        .as_ref()
        .is_some_and(|d| !d.returned(TX));
    if busy {
        crate::sched::wait_network(TX_READY, 2);
    }
}

pub fn gateway(token: u64) -> Option<u64> {
    let guard = irq::save();
    if token == 0 {
        wait_tx();
    }
    // serializa el acceso con el manejador de interrupciones del mismo núcleo.
    let nic = unsafe { &mut *addr_of_mut!(NIC) };
    if token == 0 && nic.is_none() {
        *nic = Device::new();
    }
    let result = nic.as_mut().and_then(|dev| {
        if token == 0 {
            dev.request()
        } else {
            let flow = &dev.flows[dev.own()?];
            Some((flow.sequence == token && flow.router.is_some()) as u64)
        }
    });
    irq::restore(guard);
    result
}

fn pseudo(dst: u32, proto: u8, len: u16) -> u32 {
    0x0a00 + 0x020f + (dst >> 16) + (dst & 65535) + u32::from(proto) + u32::from(len)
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

pub fn transfer(buf: &mut [u8], token: u64, peer: u64) -> Option<u64> {
    let guard = irq::save();
    if token == 0 || peer != 0 {
        wait_tx();
    }
    // el mismo bloqueo que protege las colas frente a la irq.
    let nic = unsafe { &mut *addr_of_mut!(NIC) };
    let result = nic.as_mut().and_then(|dev| {
        if token == 0 || peer != 0 {
            return dev.send(buf, peer, token);
        }
        let index = dev.own()?;
        let dev = &mut dev.flows[index];
        if token != dev.sequence {
            return None;
        }
        let n = dev.answer_len;
        buf.get_mut(..n)?.copy_from_slice(&dev.answer[..n]);
        if dev.peer != 0 {
            dev.answer_len = 0;
        }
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
        let dev = &dev.flows[dev.own()?];
        if dev.sequence != token || token == 0 {
            None
        } else if dev.port != 0 && dev.answer_len == 0 {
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

// cancela solo el flujo del llamante. también se ejecuta si falla en el0.
pub fn release() {
    let guard = irq::save();
    // irq enmascarada y la dma usa memoria del dispositivo.
    if let Some(dev) = unsafe { &mut *addr_of_mut!(NIC) } {
        if let Some(i) = dev.own() {
            dev.flows[i].port = 0;
            dev.flows[i].owner = 0;
        }
    }
    irq::restore(guard);
}
