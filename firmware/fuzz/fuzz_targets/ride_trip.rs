#![no_main]
libfuzzer_sys::fuzz_target!(|data: &[u8]| obc_fuzz::ride_trip::run(data));
