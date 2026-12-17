#![no_std]
#![no_main]
#[path = "../resolve.rs"]
mod resolver;
use resolver::resolve;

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
