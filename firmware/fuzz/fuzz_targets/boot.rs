#![no_main]
libfuzzer_sys::fuzz_target!(|data: &[u8]| obc_fuzz::boot::run(data));
