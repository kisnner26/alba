pub fn gateway() -> Result<(), &'static str> {
    let arp = alba::syscall(29, 0, 0, 0, 0);
    if arp == u64::MAX {
        return Err("sin adaptador");
    }
    alba::syscall(31, arp, 0, 0, 0);
    if alba::syscall(29, arp, 0, 0, 0) != 1 {
        return Err("sin puerta de enlace");
    }
    Ok(())
}
