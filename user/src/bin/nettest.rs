//! los hijos comparten la interfaz pero cada uno debe recibir su propia respuesta.
#![no_std]
#![no_main]

#[no_mangle]
pub extern "C" fn _start() -> ! {
    // cancelar la reserva del padre antes de ocupar las dos ranuras.
    let token = alba::syscall(29, 0, 0, 0, 0);
    assert_ne!(token, u64::MAX);
    alba::syscall(33, 0, 0, 0, 0);
    assert_eq!(alba::syscall(29, token, 0, 0, 0), u64::MAX);
    // repetir exige que ambos procesos liberen sus ranuras al terminar.
    for _ in 0..2 {
        let a = alba::exec("dns", &["dns", "alba.test"]).unwrap();
        let b = alba::exec("dns", &["dns", "beta.test"]).unwrap();
        let first = alba::wait(a);
        let second = alba::wait(b);
        if first != 0 || second != 0 {
            alba::exit(1);
        }
    }
    alba::println!("nettest: ok");
    alba::exit(0)
}
