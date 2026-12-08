#![no_std]
#![no_main]
//! Starry OS: a Linux-compatible monolithic kernel built on ArceOS.

extern crate alloc;

/// Startup script run by the init process.
///
/// It is embedded into the kernel so that the OS can boot with nothing but the
/// competition test image attached (see `src/init.sh`).
pub const INIT_SCRIPT: &str = include_str!("init.sh");

#[unsafe(no_mangle)]
fn main() {
    starry_kernel::entry::init(INIT_SCRIPT, &[]);
}

#[cfg(feature = "vf2")]
extern crate axplat_riscv64_visionfive2;
