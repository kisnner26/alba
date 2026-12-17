// dns clásico sobre udp: una pregunta ipv4 y un máximo de 512 bytes.
pub fn query(name: &str, id: u16, out: &mut [u8; 512]) -> Option<usize> {
    out[..12].fill(0);
    out[..2].copy_from_slice(&id.to_be_bytes());
    out[2] = 1;
    out[5] = 1;
    let name = name.strip_suffix('.').unwrap_or(name);
    if name.len() > 253 {
        return None;
    }
    let mut end = 12;
    for label in name.split('.') {
        if !(1..=63).contains(&label.len())
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return None;
        }
        out[end] = label.len() as u8;
        end += 1;
        out[end..end + label.len()].copy_from_slice(label.as_bytes());
        end += label.len();
    }
    out[end..end + 5].copy_from_slice(&[0, 0, 1, 0, 1]);
    Some(end + 5)
}

fn word(p: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_be_bytes(p.get(i..i + 2)?.try_into().ok()?))
}

// expande solo referencias hacia atrás con un límite de saltos.
fn expand(p: &[u8], mut pos: usize, buf: &mut [u8; 255]) -> Option<(usize, usize)> {
    let mut end = None;
    let mut n = 0;
    let mut jumps = 0;
    loop {
        let len = *p.get(pos)? as usize;
        if len >= 192 {
            let offset = (word(p, pos)? & 0x3fff) as usize;
            jumps += 1;
            if offset < 12 || offset >= pos || jumps > 16 {
                return None;
            }
            end.get_or_insert(pos + 2);
            pos = offset;
        } else {
            if len > 63 {
                return None;
            }
            buf.get_mut(n..n + 1 + len)?
                .copy_from_slice(p.get(pos..pos + 1 + len)?);
            n += 1 + len;
            pos += 1 + len;
            if len == 0 {
                return Some((end.unwrap_or(pos), n));
            }
        }
    }
}

pub fn answer(request: &[u8], p: &[u8]) -> Option<[u8; 4]> {
    if request.len() < 17
        || p.len() > 512
        || p.get(..2)? != request.get(..2)?
        || word(p, 2)? & 0xfa4f != 0x8000
        || word(p, 4)? != 1
        || !p
            .get(12..request.len())?
            .eq_ignore_ascii_case(&request[12..])
    {
        return None;
    }
    let mut name = [0; 255];
    let mut owner = [0; 255];
    let (_, mut n) = expand(request, 12, &mut name)?;
    let mut pos = request.len();
    for _ in 0..word(p, 6)? {
        let (h, m) = expand(p, pos, &mut owner)?;
        let next = h + 10;
        let size = word(p, h + 8)? as usize;
        pos = next + size;
        let data = p.get(next..pos)?;
        if word(p, h + 2)? != 1 || !owner[..m].eq_ignore_ascii_case(&name[..n]) {
            continue;
        }
        match word(p, h)? {
            1 => return data.try_into().ok(),
            5 => {
                let (end, count) = expand(p, next, &mut name)?;
                if end != pos {
                    return None;
                }
                n = count;
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn labels() {
        let mut b = [0; 512];
        for s in ["", "a..b", "-x", "a-", "h/x", &"x".repeat(64)] {
            assert!(query(s, 1, &mut b).is_none());
        }
        assert_eq!(query("example.org.", 1, &mut b), Some(29));
    }
    #[test]
    fn reply() {
        let mut b = [0; 512];
        let n = query("example.org", 1, &mut b).unwrap();
        let q = &b[..n];
        let mut p = q.to_vec();
        p[2] = 0x81;
        p[7] = 2;
        p.extend([192, 12, 0, 5, 0, 1, 0, 0, 0, 1, 0, 4, 1, b'x', 192, 12]);
        p.extend([
            192,
            (n + 12) as u8,
            0,
            1,
            0,
            1,
            0,
            0,
            0,
            1,
            0,
            4,
            1,
            2,
            3,
            4,
        ]);
        assert_eq!(answer(q, &p), Some([1, 2, 3, 4]));
        for end in 0..p.len() {
            assert_eq!(answer(q, &p[..end]), None);
        }
        for i in [0, 2, 3, 5, 13, n + 1, n + 16 + 1] {
            p[i] ^= 2;
            assert_eq!(answer(q, &p), None);
            p[i] ^= 2;
        }
        p[n + 1] = n as u8;
        assert_eq!(answer(q, &p), None);
    }
}
