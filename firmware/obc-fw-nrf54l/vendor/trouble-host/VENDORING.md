# Vendored `trouble-host`: provenance

The BLE host of the board image. The board crate redirects every `trouble-host` dependency here
with a `[patch.crates-io]` entry in `firmware/obc-fw-nrf54l/Cargo.toml`, and the `att` fuzz
target in `firmware/fuzz` builds this copy. The BLE sensor simulator keeps the crates.io release.

| | |
|---|---|
| Upstream | [embassy-rs/trouble](https://github.com/embassy-rs/trouble), `host/` |
| Version | **0.8.0**, the version `Cargo.lock` resolved before vendoring |
| crates.io checksum | `19a566cc37ceaff5cc2a6ff8cc02debd1ee6b95d59ced8830d005da8b080cbe9` |
| Upstream commit | `42e3e04de00db3951b126741e1f3602bfdf5df47` (the published crate's `.cargo_vcs_info.json`) |
| License | **Apache-2.0 OR MIT**: [`LICENSE-APACHE`](LICENSE-APACHE) and [`LICENSE-MIT`](LICENSE-MIT) from the repository at that commit |

`src/`, `build.rs` and `README.md` are the published crate's files. `Cargo.toml` is the upstream
`Cargo.toml.orig` with the `path` of `trouble-host-macros` dropped, `readme` pointed at the
README beside it, and an empty `[workspace]` table added. The crate's `tests/`, `gen_config.py`
and `Cargo.lock` are left out. The commit that added this directory holds the pristine copy, so
`git diff <that commit> -- firmware/obc-fw-nrf54l/vendor/trouble-host` is the whole local fork.

## Local changes

1. **Short ATT PDUs** (`att.rs`, `attribute_server.rs`, `host.rs`): a backport of upstream
   [`8f41fabb26`](https://github.com/embassy-rs/trouble/commit/8f41fabb26) as it is, which is on
   upstream main after 0.8.0. A request shorter than its fixed fields, a Read By Group Type request
   with a 128-bit UUID, an empty PDU, an Error Response without its code, a Read By Type response
   with an item length below 2 and a Read Multiple request with less than one handle are refused
   with the codec error. Before, each panicked the host, from any connected peer.
2. **An error of one link ends that link** (`security_manager/mod.rs`, `connection_manager.rs`):
   an encryption event the pairing state machine does not expect or for a link that is going
   away, a full security event queue at a Long Term Key request, and a failed Long Term Key reply
   or Enable Encryption command request a disconnect of that link. Before, each ended the host
   runner, and with it the whole stack.
3. **Switching advertising or scanning off** (`host.rs`, control loop): an HCI error of the
   disable command is logged and the waiting advertiser or scanner is released, as for a failed
   connection cancel. Before, it ended the host runner.

Change 1 goes away with the first release that has it. Changes 2 and 3 are not upstream.
