// primitivas de píxel y alfabeto de mapa de bits propio.
pub struct Canvas<'a> {
    pub pixels: &'a mut [u32],
    pub w: usize,
    pub h: usize,
}

impl Canvas<'_> {
    #[inline(never)]
    pub fn line(&mut self, x: i32, y: i32, width: i32, color: u32) {
        if (0..self.h as i32).contains(&y) {
            let start = x.max(0).min(self.w as i32) as usize;
            let end = (x + width).max(start as i32).min(self.w as i32) as usize;
            let pos = y as usize * self.w;
            let span = &mut self.pixels[pos + start..pos + end];
            let opacity = color >> 24;
            if opacity == 0 {
                span.fill(color);
            } else {
                for pixel in span {
                    *pixel = mix(*pixel, color, opacity);
                }
            }
        }
    }

    #[inline(never)]
    pub fn rounded(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, color: u32) {
        for row in 0..h {
            let dy = (r - 1 - row.min(h - 1 - row)).max(0);
            let mut inset = 0;
            while (r - inset) * (r - inset) + dy * dy > r * r {
                inset += 1;
            }
            self.line(x + inset, y + row, w - 2 * inset, color);
        }
    }

    pub fn text(&mut self, x: i32, y: i32, text: &str, scale: i32, color: u32) {
        self.bytes(x, y, text.as_bytes(), scale, color);
    }

    #[inline(never)]
    pub fn bytes(&mut self, mut x: i32, y: i32, text: &[u8], scale: i32, color: u32) {
        for &ch in text {
            for (row, bits) in glyph(ch).into_iter().enumerate() {
                for col in 0..5 {
                    if bits & (16 >> col) != 0 {
                        for dy in 0..scale {
                            self.line(x + col * scale, y + row as i32 * scale + dy, scale, color);
                        }
                    }
                }
            }
            x += 6 * scale;
        }
    }
}

// mezcla los canales rojo y azul en paralelo con un peso de 0 a 256.
pub fn mix(a: u32, b: u32, t: u32) -> u32 {
    let pair = |mask| (((a & mask) * (256 - t) + (b & mask) * t) >> 8) & mask;
    pair(0xff00ff) | pair(0xff00)
}

fn glyph(ch: u8) -> [u8; 7] {
    const FONT: [[u8; 7]; 42] = [
        [0, 0, 14, 1, 15, 17, 15],    // a
        [16, 16, 22, 25, 17, 25, 22], // b
        [0, 0, 14, 17, 16, 17, 14],   // c
        [1, 1, 13, 19, 17, 19, 13],   // d
        [0, 0, 14, 17, 31, 16, 15],   // e
        [6, 9, 8, 30, 8, 8, 8],       // f
        [0, 0, 15, 17, 15, 1, 14],    // g
        [16, 16, 22, 25, 17, 17, 17], // h
        [4, 0, 12, 4, 4, 4, 14],      // i
        [2, 0, 6, 2, 2, 18, 12],      // j
        [16, 16, 18, 20, 24, 20, 18], // k
        [12, 4, 4, 4, 4, 4, 14],      // l
        [0, 0, 26, 21, 21, 21, 21],   // m
        [0, 0, 22, 25, 17, 17, 17],   // n
        [0, 0, 14, 17, 17, 17, 14],   // o
        [0, 0, 30, 17, 30, 16, 16],   // p
        [0, 0, 15, 17, 15, 1, 1],     // q
        [0, 0, 22, 25, 16, 16, 16],   // r
        [0, 0, 15, 16, 14, 1, 30],    // s
        [8, 8, 30, 8, 8, 9, 6],       // t
        [0, 0, 17, 17, 17, 19, 13],   // u
        [0, 0, 17, 17, 17, 10, 4],    // v
        [0, 0, 17, 17, 21, 21, 10],   // w
        [0, 0, 17, 10, 4, 10, 17],    // x
        [0, 0, 17, 17, 15, 1, 14],    // y
        [0, 0, 31, 2, 4, 8, 31],      // z
        [14, 17, 19, 21, 25, 17, 14], // 0
        [4, 12, 4, 4, 4, 4, 14],      // 1
        [14, 17, 1, 2, 4, 8, 31],     // 2
        [30, 1, 1, 14, 1, 1, 30],     // 3
        [2, 6, 10, 18, 31, 2, 2],     // 4
        [31, 16, 16, 30, 1, 1, 30],   // 5
        [6, 8, 16, 30, 17, 17, 14],   // 6
        [31, 1, 2, 4, 8, 8, 8],       // 7
        [14, 17, 17, 14, 17, 17, 14], // 8
        [14, 17, 17, 15, 1, 1, 14],   // 9
        [0, 4, 4, 0, 4, 4, 0],        // :
        [0, 0, 31, 0, 31, 0, 0],      // =
        [0, 0, 0, 31, 0, 0, 0],       // -
        [0, 0, 0, 0, 0, 6, 6],        // .
        [1, 1, 2, 4, 8, 16, 16],      // /
        [10, 20, 0, 22, 25, 17, 17],  // ñ
    ];
    let index = match ch.to_ascii_lowercase() {
        c @ b'a'..=b'z' => c - b'a',
        c @ b'0'..=b'9' => c - b'0' + 26,
        b':' => 36,
        b'=' => 37,
        b'-'..=b'/' => ch - b'-' + 38,
        0x80 => 41,
        _ => return [0; 7],
    };
    FONT[index as usize]
}
