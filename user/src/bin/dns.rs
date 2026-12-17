#![no_std]
#![no_main]
#[path = "../dns.rs"]
mod dns;

fn resolve(name: &str) -> Result<[u8; 4], &'static str> {
    let mut packet = [0; 512];
    let size = dns::query(name, alba::clock_us() as u16, &mut packet).ok_or("dominio invalido")?;
    let arp = alba::syscall(29, 0, 0, 0, 0);
    if arp == u64::MAX {
        return Err("sin adaptador");
    }
    alba::sleep(2);
    if alba::syscall(29, arp, 0, 0, 0) != 1 {
        return Err("sin puerta de enlace");
    }
    let token = alba::syscall(30, packet.as_mut_ptr() as u64, size as u64, 0, 0);
    if token == u64::MAX {
        return Err("no se pudo consultar");
    }
    let mut reply = [0; 512];
    for delay in [2, 8, 20] {
        alba::sleep(delay);
        let n = alba::syscall(30, reply.as_mut_ptr() as u64, 512, token, 0) as usize;
        if n != 0 {
            let bytes = reply.get(..n).ok_or("consulta interrumpida")?;
            return dns::answer(&packet[..size], bytes).ok_or("sin respuesta ipv4 valida");
        }
    }
    Err("tiempo agotado")
}

#[no_mangle]
pub extern "C" fn _start(argc: usize, argv: *const *const u8) -> ! {
    let name = alba::args(argc, argv).nth(1).unwrap_or("");
    match resolve(name) {
        Ok([a, b, c, d]) => {
            alba::println!("{} {}.{}.{}.{}", name, a, b, c, d);
            alba::exit(0)
        }
        Err(reason) => {
            alba::println!("dns: {}", reason);
            alba::exit(1)
        }
    }
}
