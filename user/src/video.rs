// el puente envía una imagen rgb565 en orden de red por petición.
// solo el escritorio toca este búfer, que no cabe en la pila de usuario.
#[path = "gateway.rs"]
mod gateway;
#[path = "tcp.rs"]
mod tcp;
use crate::{flush, Canvas};

const W: usize = 240;
const H: usize = 135;
const SIZE: usize = W * H * 2;
static mut FRAME: [u8; SIZE] = [0; SIZE];

pub fn show(c: &mut Canvas<'_>) -> Result<&'static str, &'static str> {
    gateway::gateway()?;
    let scale = (c.w / W).min((c.h - 64) / H);
    let left = (c.w - W * scale) / 2;
    let top = (c.h - H * scale) / 2;
    c.pixels.fill(0x160f19);
    c.text(24, 12, "alba    video remoto", 1, 0xffc390);
    c.text(24, c.h as i32 - 24, "espacio  pausa     esc  volver", 1, 0xffffff);
    flush(0, 0, c.w as i32, c.h as i32);
    // proceso monohilo, sin llamadas recursivas ni referencias fuera de show.
    let frame = unsafe { &mut *core::ptr::addr_of_mut!(FRAME) };
    let mut first = true;
    loop {
        let mut request = b"ALBA/1 FRAME\n";
        for _ in 0..64 {
            let event = alba::syscall(23, 1, 0, 0, 0);
            if event == u64::MAX {
                break;
            }
            match (event as u16, (event >> 16) as u16, event >> 32) {
                (1, 1, 1) => return Ok("video cerrado"),
                (1, 57, 1) => request = b"ALBA/1 PAUSE\n",
                _ => {}
            }
        }
        let mut n = 0;
        tcp::request([10, 0, 2, 2], 8081, request, |chunk| {
            if let Some(dst) = frame.get_mut(n..n + chunk.len()) {
                dst.copy_from_slice(chunk);
            }
            n += chunk.len();
        })?;
        if n != SIZE {
            return Err("fotograma incompleto");
        }
        for (y, row) in frame.chunks_exact(W * 2).enumerate() {
            let start = (top + y * scale) * c.w + left;
            for (x, pair) in row.chunks_exact(2).enumerate() {
                let v = u32::from(u16::from_be_bytes([pair[0], pair[1]]));
                let rgb = (v & 0xf800) << 8 | (v & 0x07e0) << 5 | (v & 31) << 3;
                let i = start + x * scale;
                c.pixels[i..i + scale].fill(rgb);
            }
            for k in 1..scale {
                c.pixels.copy_within(start..start + W * scale, start + k * c.w);
            }
        }
        if !flush(left as i32, top as i32, (W * scale) as i32, (H * scale) as i32) {
            return Err("pantalla no disponible");
        }
        if first {
            alba::println!("video: listo");
            first = false;
        }
    }
}
