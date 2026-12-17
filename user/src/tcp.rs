// cliente activo con una petición corta en vuelo y ventana de 440 bytes.
// el núcleo fija el par remoto y verifica las sumas antes de entregar segmentos.
const SYN: u8 = 2;
const FIN: u8 = 1;
const ACK: u8 = 16;
const RST: u8 = 4;
const LIMIT: usize = 440;
type Result<T> = core::result::Result<T, &'static str>;

struct Stream {
    peer: u64,
    token: u64,
    seq: u32,
    next: u32,
}

impl Stream {
    fn send(&mut self, flags: u8, data: &[u8]) -> Result<()> {
        let mut b = [0; 9 + LIMIT];
        b[..4].copy_from_slice(&self.seq.to_be_bytes());
        b[4..8].copy_from_slice(&self.next.to_be_bytes());
        b[8] = flags;
        b[9..]
            .get_mut(..data.len())
            .ok_or("peticion larga")?
            .copy_from_slice(data);
        let id = alba::syscall(
            32,
            b.as_mut_ptr() as u64,
            (9 + data.len()) as u64,
            self.token,
            self.peer,
        );
        if id == u64::MAX {
            return Err("envio interrumpido");
        }
        self.token = id;
        Ok(())
    }
    fn receive<'a>(&self, b: &'a mut [u8; 512]) -> Result<Option<&'a [u8]>> {
        alba::syscall(31, self.token, 0, 0, 0);
        let n = alba::syscall(30, b.as_mut_ptr() as u64, 512, self.token, 0) as usize;
        if n == 0 {
            return Ok(None);
        }
        let p = b
            .get(..n)
            .filter(|p| p.len() >= 20)
            .ok_or("conexion interrumpida")?;
        Ok(Some(p))
    }
}

fn number(bytes: &[u8]) -> u32 {
    u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

pub fn request(
    ip: [u8; 4],
    port: u16,
    request: &[u8],
    mut output: impl FnMut(&[u8]),
) -> Result<()> {
    let mut s = Stream {
        peer: (u32::from_be_bytes(ip) as u64) << 16 | u64::from(port),
        token: 0,
        seq: alba::clock_us() as u32,
        next: 0,
    };
    let mut buf = [0; 512];
    let mut phase = SYN;
    let mut tries = 0;
    let mut total = 0;
    let mut transmit = true;
    let mut closing = false;
    let start = alba::clock_us();
    while alba::clock_us().wrapping_sub(start) < 30_000_000 {
        let payload = if phase == 24 { request } else { &[] };
        let advance = if phase & (SYN | FIN) != 0 {
            1
        } else {
            payload.len() as u32
        };
        if transmit {
            if tries == 3 {
                break;
            }
            tries += 1;
            s.send(phase, payload)?;
        }
        transmit = false;
        let Some(p) = s.receive(&mut buf)? else {
            transmit = true;
            continue;
        };
        let seq = number(&p[4..]);
        let ack = number(&p[8..]);
        let flags = p[13];
        let end = s.seq.wrapping_add(advance);
        if flags & RST != 0 {
            if (phase == SYN && flags & ACK != 0 && ack == end) || (phase != SYN && seq == s.next) {
                return Err("conexion rechazada");
            }
            continue;
        }
        if flags & ACK == 0 {
            continue;
        }
        if phase == SYN {
            if flags & (SYN | FIN) != SYN || ack != end {
                continue;
            }
            if usize::from(u16::from_be_bytes([p[14], p[15]])) < request.len() {
                return Err("ventana insuficiente");
            }
            s.seq = end;
            s.next = seq.wrapping_add(1);
            phase = 24;
            transmit = true;
            tries = 0;
            continue;
        }
        let h = usize::from(p[12] >> 4) * 4;
        let data = p.get(h..).ok_or("cabecera tcp invalida")?;
        if data.len() > LIMIT {
            return Err("segmento largo");
        }
        // la resta modular también cubre una retransmisión al cruzar el cero.
        // un salto hacia delante queda fuera del segmento recibido.
        let skip = s.next.wrapping_sub(seq) as usize;
        if flags & SYN != 0
            || skip > data.len()
            || (skip != 0 && skip == data.len() && flags & FIN == 0)
        {
            s.send(ACK, &[])?;
            continue;
        }
        if ack != end {
            continue;
        }
        if closing {
            if flags & FIN != 0 {
                s.next = s.next.wrapping_add(1);
                s.seq = end;
                s.send(ACK, &[])?;
            }
            return Ok(());
        }
        s.seq = end;
        phase = ACK;
        let bytes = &data[skip..];
        if !bytes.is_empty() {
            total += bytes.len();
            if total > 65536 {
                return Err("respuesta mayor de 64 kib");
            }
            output(bytes);
            s.next = s.next.wrapping_add(bytes.len() as u32);
            tries = 0;
        }
        if flags & FIN != 0 {
            s.next = s.next.wrapping_add(1);
            closing = true;
            phase = FIN | ACK;
            tries = 0;
        }
        transmit = closing || !bytes.is_empty();
    }
    Err("tiempo agotado")
}
