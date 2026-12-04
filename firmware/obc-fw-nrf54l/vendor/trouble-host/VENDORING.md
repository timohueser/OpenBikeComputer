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

1. **Upstream fixes for input from a peer**: commits on upstream main after 0.8.0, backported as
   they are. Each removes a panic, undefined behaviour or an endless loop that a peer's bytes reach.
   Where the unit tests of two commits are appended at the same place, both are kept.
   - [`8f41fabb26`](https://github.com/embassy-rs/trouble/commit/8f41fabb26): short ATT PDUs
     (requests shorter than their fixed fields, a Read By Group Type request with a 128-bit UUID,
     an empty PDU, an Error Response without its code, a Read By Type response with an item length
     below 2, a Read Multiple request with less than one handle) are refused, not a panic.
   - [`a45689f`](https://github.com/embassy-rs/trouble/commit/a45689f): the ATT_MTU stays at 23
     or more whatever MTU the peer sends.
   - [`d3ac8a1`](https://github.com/embassy-rs/trouble/commit/d3ac8a1): a reserved result in an
     LE credit based connection response is refused, not decoded into an enum.
   - [`4a86098`](https://github.com/embassy-rs/trouble/commit/4a86098): a Disconnection Request
     or Response must name an open channel of its own link; one for DCID 0 no longer marks a free
     channel slot, which panicked the control runner.
   - [`1707187`](https://github.com/embassy-rs/trouble/commit/1707187): a first K-frame without
     the SDU length disconnects the channel, not a panic.
   - [`02202d9`](https://github.com/embassy-rs/trouble/commit/02202d9) with
     [`a8bd6a8`](https://github.com/embassy-rs/trouble/commit/a8bd6a8): a credit based connection
     request with an MTU or MPS below 23 is refused (MPS 0 divided by zero on send).
   - [`9054a5d`](https://github.com/embassy-rs/trouble/commit/9054a5d): the GATT client checks the
     handles a server returns and stops when a response does not advance.
   - [`251d8b3`](https://github.com/embassy-rs/trouble/commit/251d8b3): a Security Request after
     a rejected bond is answered with Pairing Failed, not an `unwrap` panic.
2. **An error of one link ends that link** (`security_manager/mod.rs`, `connection_manager.rs`):
   an encryption event the pairing state machine does not expect, a full security event queue at
   a Long Term Key request, and a failed Long Term Key reply or Enable Encryption command request
   a disconnect of that link. An encryption event for a link that is already going away is
   ignored. Before, each ended the host runner, and with it the whole stack.
3. **Switching advertising or scanning off** (`host.rs`, control loop): an HCI error of the
   disable command is logged and the waiting advertiser or scanner is released, as for a failed
   connection cancel. Before, it ended the host runner.

The commits of change 1 go away with the first release that has them. Changes 2 and 3 are not
upstream.
