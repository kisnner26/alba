//! escritorio que actualiza la pantalla al recibir eventos.
#![no_std]
#![no_main]

#[path = "../gfx.rs"]
mod gfx;
use gfx::Canvas;
#[cfg(feature = "video")]
#[path = "../video.rs"]
mod video;

#[no_mangle]
pub extern "C" fn _start() -> ! {
    let mode = alba::syscall(20, 0, 0, 0, 0);
    let addr = alba::syscall(21, 0, 0, 0, 0);
    if mode == u64::MAX || addr == u64::MAX {
        alba::exit(1);
    }
    let (w, h) = ((mode >> 32) as usize, mode as u32 as usize);
    if w < 420 || h < 360 {
        alba::exit(1);
    }
    // el kernel mapea y otorga de forma exclusiva las páginas descritas por mode.
    let pixels = unsafe { core::slice::from_raw_parts_mut(addr as *mut u32, w * h) };
    let mut canvas = Canvas { pixels, w, h };
    scene(&mut canvas);
    window(&mut canvas, 0, 0, HOME, &[], false);
    if alba::syscall(22, 0, 0, w as u64, h as u64) != 0 {
        alba::exit(1);
    }
    // comprueba que una actualización pequeña no dependa de refrescar toda la pantalla.
    canvas.rounded(18, 11, 8, 8, 4, 0xff995e);
    if alba::syscall(22, 18, 11, 8, 8) != 0 {
        alba::exit(1);
    }
    alba::println!("desktop: listo");
    interact(&mut canvas);
    alba::exit(0)
}

#[inline(never)]
fn flush(x: i32, y: i32, w: i32, h: i32) -> bool {
    alba::syscall(22, x as u64, y as u64, w as u64, h as u64) == 0
}

fn interact(c: &mut Canvas<'_>) {
    let (width, height) = (c.w as i32, c.h as i32);
    let (mut x, mut y) = (width / 2, height / 2);
    let (mut drawn_x, mut drawn_y) = (x, y);
    let (mut shift, mut spanish, mut pressed) = (false, false, false);
    let (mut window_x, mut window_y) = (0, 0);
    let mut drag = false;
    let mut panel = HOME;
    let mut redraw = false;
    let mut cursor = false;
    let mut reported = [false; 4];
    let mut keys = [b' '; 132];
    let mut notes = false;
    let mut key_len = 0usize;
    let mut saved = [0u32; 36];
    loop {
        let event = alba::syscall(23, 0, 0, 0, 0);
        if event == u64::MAX {
            return;
        }
        let (kind, code, val) = (event as u16, (event >> 16) as u16, (event >> 32) as i32);
        match (kind, code) {
            (3, 0) => x = val.clamp(0, 32767) * (width - 6) / 32767,
            (3, 1) => y = val.clamp(0, 32767) * (height - 6) / 32767,
            (1, 42 | 54) => shift = val != 0,
            (1, 60) if val == 1 => {
                spanish = !spanish;
                if !notes {
                    panel = if spanish { "es latino" } else { "en us" };
                }
                redraw = true;
            }
            (1, 1) if val == 1 && notes => {
                notes = false;
                key_len = 0;
                panel = HOME;
                redraw = true;
            }
            (1, 61) if val == 1 && !notes => {
                notes = true;
                key_len = load_note(&mut keys).unwrap_or_else(|| {
                    notes = false;
                    0
                });
                panel = if notes {
                    "notas f4 guardar esc salir"
                } else {
                    "nota no disponible"
                };
                redraw = true;
            }
            (1, 62) if val == 1 && notes => {
                if save_note(&keys[..key_len]) {
                    panel = "nota guardada";
                    alba::write(b"notas: guardado\n");
                } else {
                    panel = "error al guardar";
                }
                redraw = true;
            }
            #[cfg(feature = "video")]
            (1, 63) if val == 1 && !notes => {
                panel = video::show(c).unwrap_or_else(|error| {
                    alba::println!("video: {}", error);
                    "revise el puente de video"
                });
                alba::syscall(33, 0, 0, 0, 0);
                drag = false;
                pressed = false;
                shift = false;
                cursor = false;
                scene(c);
                window(c, window_x, window_y, panel, &keys[..key_len], false);
                flush(0, 0, width, height);
                alba::println!("video: fin");
            }
            (1, 272) => {
                pressed = val != 0;
                if !pressed {
                    drag = false;
                }
                let left = (width - 420) / 2 + window_x;
                let top = (height - 200) / 2 - 10 + window_y;
                if pressed && (left..left + 420).contains(&x) && (top..top + 42).contains(&y) {
                    drag = true;
                }
                let dock = (width - 188) / 2;
                if pressed && (dock..dock + 188).contains(&x) && (height - 82..height - 30).contains(&y) {
                    if notes {
                        continue; // conserva la sesión de edición hasta volver a abrir la nota.
                    }
                    panel = if x < dock + 94 { "archivos" } else { "consola" };
                    report(&mut reported[2], "entrada: dock");
                    redraw = true;
                }
            }
            (1, _) if val >= 1 => {
                if code == 14 {
                    key_len = key_len.saturating_sub(1);
                } else if let Some(ch) = key(code, shift, spanish) {
                    let max = if notes { keys.len() } else { 24 };
                    if key_len < max {
                        keys[key_len] = ch;
                        key_len += 1;
                    }
                } else {
                    continue;
                }
                redraw = true;
                report(&mut reported[0], "entrada: tecla");
            }
            (0, 0) => {
                let moved = x != drawn_x || y != drawn_y;
                let old = (window_x, window_y);
                if drag && pressed && moved {
                    window_x = (window_x + x - drawn_x).clamp(-((width - 420) / 2), (width - 420) / 2);
                    window_y = (window_y + y - drawn_y).clamp(142 - height / 2, height / 2 - 178);
                    report(&mut reported[3], "entrada: ventana");
                    redraw = true;
                }
                if (redraw || moved) && cursor {
                    pointer(c, drawn_x, drawn_y, &mut saved, false);
                    flush(drawn_x, drawn_y, 6, 6);
                }
                if redraw {
                    let left = (width - 420) / 2 + old.0.min(window_x);
                    let top = (height - 200) / 2 - 10 + old.1.min(window_y);
                    let w = 420 + (window_x - old.0).abs();
                    let h = 205 + (window_y - old.1).abs();
                    landscape(c, left, top, w, h);
                    window(c, window_x, window_y, panel, &keys[..key_len], notes);
                    flush(left, top, w, h);
                }
                if redraw || moved {
                    pointer(c, x, y, &mut saved, true);
                    flush(x, y, 6, 6);
                    cursor = true;
                    drawn_x = x;
                    drawn_y = y;
                    redraw = false;
                }
                if moved {
                    report(&mut reported[1], "entrada: puntero");
                }
            }
            _ => {}
        }
    }
}

const HOME: &str = "escritorio";
const NOTE: &str = "notas.txt";

fn load_note(keys: &mut [u8; 132]) -> Option<usize> {
    let Some(fd) = alba::open(NOTE) else {
        return Some(0);
    };
    let mut raw = [0; 264];
    let n = alba::read(fd, &mut raw);
    let end = alba::read(fd, &mut [0; 1]);
    alba::close(fd);
    let raw = core::str::from_utf8(&raw[..n?]).ok()?;
    if end != Some(0) {
        return None;
    }
    let mut size = 0;
    for ch in raw.chars() {
        let byte = keys.get_mut(size)?;
        *byte = match ch {
            'ñ' | 'Ñ' => 0x80,
            ch if ch.is_ascii() && !ch.is_ascii_control() => ch as u8,
            _ => return None,
        };
        size += 1;
    }
    Some(size)
}

fn save_note(keys: &[u8]) -> bool {
    let mut raw = [0; 264];
    let mut len = 0;
    for &key in keys {
        if key == 0x80 {
            raw[len..len + 2].copy_from_slice("ñ".as_bytes());
            len += 2;
        } else {
            raw[len] = key;
            len += 1;
        }
    }
    alba::syscall(
        25,
        NOTE.as_ptr() as u64,
        NOTE.len() as u64,
        raw.as_ptr() as u64,
        len as u64,
    ) == 0
}

#[inline(never)]
fn report(reported: &mut bool, message: &str) {
    if !*reported {
        *reported = true;
        alba::write(message.as_bytes());
        alba::write(b"\n");
    }
}

#[inline(never)]
fn pointer(c: &mut Canvas<'_>, x: i32, y: i32, saved: &mut [u32; 36], draw: bool) {
    for (i, saved) in saved.iter_mut().enumerate() {
        let pos = (y as usize + i / 6) * c.w + x as usize + i % 6;
        if draw {
            *saved = c.pixels[pos];
            c.pixels[pos] = 0xff995e;
        } else {
            c.pixels[pos] = *saved;
        }
    }
}

fn key(code: u16, shift: bool, spanish: bool) -> Option<u8> {
    let letter = match code {
        2..=11 => {
            let row = if shift {
                if spanish {
                    b"!\"#$%&/()="
                } else {
                    b"!@#$%^&*()"
                }
            } else {
                b"1234567890"
            };
            return Some(row[usize::from(code - 2)]);
        }
        16..=25 => b"qwertyuiop"[usize::from(code - 16)],
        30..=38 => b"asdfghjkl"[usize::from(code - 30)],
        44..=50 => b"zxcvbnm"[usize::from(code - 44)],
        39 if spanish => return Some(0x80),
        39 => return Some(if shift { b':' } else { b';' }),
        57 => b' ',
        _ => return None,
    };
    Some(if shift {
        letter.to_ascii_uppercase()
    } else {
        letter
    })
}

// el cielo y las crestas se reconstruyen solo en la zona descubierta.
// no se guarda una segunda copia del framebuffer.
#[inline(never)]
fn landscape(c: &mut Canvas<'_>, x: i32, y: i32, w: i32, h: i32) {
    use gfx::mix;
    let stride = c.w;
    for row in y.max(0)..(y + h).min(c.h as i32) {
        let v = row * 768 / c.h as i32;
        let sky = mix(0x38162e, 0xff6934, v.min(320) as u32 * 4 / 5);
        for col in x.max(0)..(x + w).min(stride as i32) {
            let u = col * 1024 / stride as i32;
            let d = (u - 790).pow(2) + (v - 236).pow(2);
            let rgb = (|| {
                // las dunas se superponen desde el primer plano para omitir las ocultas.
                for (crest, light, shade) in [
                    (605 + (u - 1120).pow(2) / 3400, 0x86211a, 0x160e19),
                    (540 + (u - 80).pow(2) / 3900, 0xb93419, 0x260e1b),
                    (444 + (u - 990).pow(2) / 4900, 0xe24b1c, 0x481322),
                    (390 + (u - 160).pow(2) / 3600, 0xf86325, 0x701a22),
                    (320 + (u - 860).pow(2) / 4400, 0xff9650, 0xa73526),
                ] {
                    if v >= crest {
                        let depth = (v - crest) as u32;
                        return mix(shade, light, 16384 / (64 + depth * 2));
                    }
                }
                if d < 3600 {
                    0xfff3cc
                } else {
                    mix(sky, 0xffcf75, 2560000 / (d as u32 + 8000))
                }
            })();
            let grain = ((u * 7919 + v * 104729) as u32).wrapping_mul(0x9e3779b9);
            c.pixels[row as usize * stride + col as usize] =
                mix(rgb, 0x140c19, (grain ^ (grain << 13)) >> 29);
        }
    }
}

#[inline(never)]
fn glass(c: &mut Canvas<'_>, x: i32, y: i32, w: i32, h: i32) {
    c.rounded(x, y + 5, w, h, 24, 0x28090012);
    c.rounded(x, y, w, h, 24, 0x38fff3df);
    c.rounded(x + 1, y + 1, w - 2, h - 2, 23, 0xb00d0916);
}

const WHITE: u32 = 0xfff4ea;
const PEACH: u32 = 0xffc69e;

fn scene(c: &mut Canvas<'_>) {
    let (w, h) = (c.w as i32, c.h as i32);
    landscape(c, 0, 0, w, h);
    c.rounded(0, 0, w, 32, 0, 0x271522);
    c.text(36, 8, "alba", 2, WHITE);
    #[cfg(feature = "video")]
    c.text(106, 12, "f5  video", 1, PEACH);
    c.text(w - 154, 12, "f2  teclado    f3  notas", 1, WHITE);
    let x = (w - 188) / 2;
    let y = h - 82;
    glass(c, x, y, 188, 52);
    c.rounded(x + 20, y + 18, 9, 6, 2, PEACH);
    c.rounded(x + 20, y + 21, 17, 12, 2, WHITE);
    c.text(x + 43, y + 22, "archivos", 1, WHITE);
    c.rounded(x + 99, y + 13, 1, 26, 0, 0x55ffffff);
    c.rounded(x + 110, y + 19, 16, 14, 3, WHITE);
    c.line(x + 114, y + 28, 8, 0x281524);
    c.text(x + 132, y + 22, "consola", 1, WHITE);
}

#[inline(never)]
fn window(c: &mut Canvas<'_>, dx: i32, dy: i32, panel: &str, keys: &[u8], notes: bool) {
    let x = (c.w as i32 - 420) / 2 + dx;
    let y = (c.h as i32 - 200) / 2 - 10 + dy;
    glass(c, x, y, 420, 200);
    for i in 0..3 {
        c.rounded(
            x + 20 + i * 14,
            y + 18,
            8,
            8,
            4,
            [0xff805b, PEACH, WHITE][i as usize],
        );
    }
    c.text(x + 370, y + 18, "arm64", 1, PEACH);
    c.line(x + 18, y + 43, 384, 0x25ffffff);
    if notes {
        c.text(x + 24, y + 60, "notas", 3, WHITE);
        for (row, line) in keys.chunks(44).enumerate() {
            c.bytes(x + 24, y + 96 + row as i32 * 15, line, 1, WHITE);
        }
    } else {
        c.text(x + 24, y + 63, "alba", 7, WHITE);
        c.rounded(x + 326, y + 73, 48, 48, 24, PEACH);
        for i in 0..4 {
            c.line(x + 318, y + 99 + i * 6, 64, 0x451923);
        }
        c.bytes(x + 26, y + 133, keys, 1, PEACH);
    }
    c.line(x + 18, y + 156, 384, 0x25ffffff);
    c.text(x + 24, y + 172, panel, 1, WHITE);
}
