<p align="center">
  <img src="assets/logo/ngemu-text.svg" alt="ngemu" width="420">
</p>

An SNK Neo Geo (MVS, AES, and Neo Geo CD / CDZ) emulator in Rust, written from
scratch and part of [emuforge](https://emuforge.org), with its own built-in
MVS/AES and Neo Geo CD BIOS replacements.

It has only just been started: `docs/status.md` says what works.

- **Documentation:** <https://emuforge.org/emulators/ngemu/docs/>
- **What games do on it:** <https://emuforge.org/emulators/ngemu/compatibility/>
- **All-in-one app:** [emuforge](https://emuforge.org/frontend/) runs ngemu and every other emuforge core on Linux, macOS, Windows, Android, and iOS.
- **Self-hosted library:** [emuserver](https://emuforge.org/server/) serves your games in any browser, streams from your server (including on-demand disc streaming for Neo Geo CD), and syncs saves with the emuforge app.
- **In the browser:** [wasmemu](https://emuforge.org/web/) embeds WebAssembly emuforge cores on websites and web apps via hosted `stable` and `nightly` channels at `wasmemu.emuforge.org`.
- **To help,** with an agent or without, start from the
  [harness](https://github.com/emuforge/harness).

ngemu builds on the public hardware research of many people, which
`ATTRIBUTION.md` credits. You need your own games. None are here, and please do
not ask for any.

MPL-2.0 (`COPYING`).
