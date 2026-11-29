# VibePaper

[中文](README.md)

VibePaper gives old e-paper readers a second life. It runs QingOS on a mainline Linux kernel.
The first supported device is the Kindle Paperwhite 1 (2012, 256 MB of RAM).

It does not write to any factory partition. Reboot the device and you are back in the stock Kindle system.

## What it does

- **WeRead (微信读书)**: QR-code login, bookshelf, search, table of contents, paging, progress sync, and whole-book download for offline reading.
- **Reader**: reads your own EPUB and TXT files. No network needed.
- Wi‑Fi, frontlight, line spacing and font settings, power key for power-on and power-off.
- Over-the-air updates: two slots, signed releases, automatic rollback after three failed boots.

## How it works

- The kernel is mainline Linux 7.3, not the vendor 2.6.31. The e-paper controller driver and the power key support are carried as patches, because mainline does not have them.
- The new kernel starts from the stock system through kexec. All VibePaper files live on the user storage partition.
- Apps are WebAssembly modules. On 32-bit ARM they run in Pulley, the wasmtime interpreter.
- The whole system uses about 48 MB of RAM.

## Try it

Back up the whole eMMC before you change anything. Read the steps in this order:

1. [docs/jailbreak.md](docs/jailbreak.md): downgrade, jailbreak, connect, back up.
2. [docs/hardware.md](docs/hardware.md): chips and partitions.
3. [docs/waveform.md](docs/waveform.md), [docs/wifi.md](docs/wifi.md): the waveform file and the Wi‑Fi firmware. You take both from your own device. They are not in this repository.
4. [docs/boot.md](docs/boot.md): build the root file system and start VibePaper on the Kindle.
5. [docs/ota.md](docs/ota.md): over-the-air updates.

All kernel sources are in [kernel/](kernel/): six patches, the device tree, the config and the script that builds `boot.img`. The waveform file and the Wi‑Fi firmware are built into `boot.img`, so each device needs its own.

QingOS, which goes into the root file system, is not public yet. You cannot build it from this repository alone for now.

Apps are written in Rust and compiled to WebAssembly. The app SDK is public: [second-state/qingos-sdk](https://github.com/second-state/qingos-sdk).

App notes: [docs/weread.md](docs/weread.md), [docs/reader.md](docs/reader.md). UI notes: [docs/ui.md](docs/ui.md).

## Good to know

- Only the Kindle Paperwhite 1 (model `EY21`) is supported now. Open an issue for other models.
- WeRead has no public API. The app uses the web client's interface. Use it only with your own account.
- You jailbreak and replace the system at your own risk.

## Layout

- `apps/weread/`, `apps/reader/`: the two apps. `crates/pagetext/`: shared text extraction and pagination.
- `kernel/`: kernel patches, device tree, boot. `machine/`: the machine definition. `product/`: product configuration, image build scripts and host-side scripts.
- `docs/`: documentation. The documents are in Chinese for now.

Development status is in [AGENTS.md](AGENTS.md).

## License

MIT, see [LICENSE](LICENSE). The changes to the Linux kernel under `kernel/` are GPL-2.0.
