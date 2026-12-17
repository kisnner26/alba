#![no_std]
#![no_main]
#[path = "../resolve.rs"]
mod resolver;
#[path = "../tcp.rs"]
mod tcp;

fn get(host: &str, path: &str) -> Result<(), &'static str> {
    if !path.starts_with('/') || !path.bytes().all(|x| x.is_ascii_graphic() && x != b'#') {
        return Err("ruta invalida");
    }
    let relay = host.strip_prefix("https://");
    let (name, port) = if relay.is_some() {
        ("10.0.2.2", 8080)
    } else if let Some(n) = host.strip_suffix(":8080") {
        (n, 8080)
    } else {
        (host, 80)
    };
    let ip = if let Ok(addr) = name.parse::<core::net::Ipv4Addr>() {
        resolver::gateway()?;
        addr.octets()
    } else {
        resolver::resolve(name)?
    };
    let mut request = [0; 440];
    let mut n = 0;
    let parts = if let Some(url) = relay {
        if url.is_empty()
            || !url
                .bytes()
                .all(|b| b.is_ascii_graphic() && !b"?#@".contains(&b))
            || path != "/"
        {
            return Err("use https://dominio/ruta sin parametros");
        }
        alba::write(b"tls externo: lector local del anfitrion\n");
        ["ALBA/1 ", url, "\n", "", ""]
    } else {
        [
            "GET ",
            path,
            " HTTP/1.0\r\nHost: ",
            host,
            "\r\nConnection: close\r\nAccept-Encoding: identity\r\n\r\n",
        ]
    };
    for part in parts {
        let end = n + part.len();
        request
            .get_mut(n..end)
            .ok_or("peticion larga")?
            .copy_from_slice(part.as_bytes());
        n = end;
    }
    // filtra controles de terminal, incluso si el servidor los parte entre segmentos.
    let mut out = [0; 440];
    let mut seen = false;
    tcp::request(ip, port, &request[..n], |bytes| {
        seen = true;
        let mut len = 0;
        for &b in bytes {
            if b == b'\r' {
                continue;
            }
            out[len] = match b {
                b'\n' | b'\t' | 32..=126 => b,
                _ => b'?',
            };
            len += 1;
        }
        alba::write(&out[..len]);
    })?;
    if !seen {
        return Err("sin respuesta");
    }
    alba::write(b"\n");
    Ok(())
}
#[no_mangle]
pub extern "C" fn _start(argc: usize, argv: *const *const u8) -> ! {
    let mut args = alba::args(argc, argv).skip(1);
    let Some(host) = args.next() else {
        alba::println!("uso: web dominio /ruta");
        alba::exit(1)
    };
    if let Err(e) = get(host, args.next().unwrap_or("/")) {
        alba::println!("web: {}", e);
        alba::exit(1);
    }
    alba::exit(0)
}
