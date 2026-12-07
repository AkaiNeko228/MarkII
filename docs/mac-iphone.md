# Mark II on Mac and iPhone

The owner has a borrowed **Intel Mac** and an **iPhone with a free Apple ID**, meaning no paid developer account. Work happens in a Claude session on that Mac with this repository cloned. Do the Mac app first, then the iPhone app.

Read `CLAUDE.md` first: the same rules apply here, including that nothing runs in the background, and that commits and releases happen only when the owner says so.

## 0. Set up the Mac

```sh
xcode-select --install                 # command line tools
# the full Xcode (App Store) is needed for the iPhone app and for GPUI's Metal shaders
curl https://sh.rustup.rs -sSf | sh    # Rust
brew install gh                        # optional: releases and CI from the Mac
git clone https://github.com/AkaiNeko228/MarkII.git && cd MarkII
cargo build -p markii-gpui --release
```

If the build stops on Metal shader compilation, check that the full Xcode is selected (`sudo xcode-select -s /Applications/Xcode.app`).

**The borrowed Mac runs macOS 13.7 Ventura (Intel).**
- The App Store only offers Xcode versions that need a newer macOS. On Ventura, the newest Xcode is **15.2**. Download it from developer.apple.com/download/all with the free Apple ID (`Xcode_15.2.xip`), unpack it, and move it to `/Applications`.
- Xcode 15.2 ships the iOS 17.2 SDK. An iPhone on a much newer iOS may refuse apps from it ("iOS version not supported"). Try this early with an empty SwiftUI app. If it fails, the iPhone app has to be built on a Mac with a newer macOS.
- Build the Mac app with `MACOSX_DEPLOYMENT_TARGET=13.0` so it runs on Ventura and later.

## 1. Mac app (Intel)

GPUI runs on macOS natively. The gaps are the platform-specific parts. Today they are either `cfg(windows)` or `cfg(target_os = "linux")`, and some `cfg(not(target_os = "linux"))` branches assume Windows.

| Area | Today | Mac plan |
|---|---|---|
| System info (`pcinfo::collect`) | `cfg(not(linux))` runs **PowerShell** | Add a `pcinfo_mac.rs`. Use `sysctl` (cpu brand, cores), `system_profiler SPHardwareDataType SPDisplaysDataType SPMemoryDataType -json` (model, GPUs, RAM) and `diskutil`/sysinfo (disks). Keep it `cfg(target_os = "macos")`. |
| Temperatures and fans (`lhm.rs` `run`) | Windows: LHM helper. Linux: `linux::Reader`. Other systems: "sistema não suportado" | Read the **SMC** through IOKit on Intel: CPU `TC0P`/`TC0D`/`TCXC`, GPU `TG0P`/`TG0D`, fans `FNum` and `F{n}Ac`. A small `mac.rs` reader with the same output as `linux::Reader` keeps the rest of the code unchanged. Check a crate such as `macsmc` before writing raw IOKit calls. |
| GPU load | NVML (NVIDIA) and LHM | NVML is absent on Mac. Read `PerformanceStatistics` → "Device Utilization %" from `IOAccelerator` (`ioreg -r -c IOAccelerator -d 1` shows it). |
| VR panel (`vr.rs`) | SteamVR via OpenVR | Not available on Mac. Hide the VR button and settings on macOS. |
| RGB (OpenRGB) | Ships `OpenRGB.exe` / AppImage | Leave it off on Mac at first (hide or show "não disponível no Mac"). |
| Tray | `tray-icon` on Windows only | `tray-icon` also supports macOS. Optional. |
| Updater (`update.rs`) | Installs on Windows | On Mac, show "Ver no GitHub" (`can_install()` is already false off Windows). The asset suffix needs a macOS entry. |
| Window helpers (`main.rs` `mod win`) | Windows only | The Mac only needs focus detection for the slower animation when behind other windows. `NSApp.isActive` works, or keep the animation running at full speed. |

Packaging:
- Build a `Mark II.app` bundle: `Info.plist`, an icon made from `app-icon.svg`, and the binary in `Contents/MacOS`.
- Zip it as `MarkII-vX.Y.Z-macos-x64.zip`.
- It is unsigned: the first time, the user right-clicks it and picks **Abrir**.
- Add a `macos.yml` workflow that attaches the zip to releases, like `linux.yml`. GitHub retired the `macos-13` runner. Use an Intel runner label that still exists (check the GitHub docs), or build `--target x86_64-apple-darwin` on an Apple Silicon runner.

Done when:
- Mark II opens on the Mac and shows CPU load, temperature, RAM, disks and fans.
- Closing the window ends everything.
- Release builds show no "teste".

### Benchmark and stress test on the Mac

The Benchmark sheet (⏱ button) and its experimental "Teste de stress" tab are on `main`. The code is:
- `crates/markii-core/src/bench.rs`: benchmark (CPU 1 core / all cores, memory copy, disk write/read).
- `crates/markii-core/src/stress.rs` and `gpu_stress.rs`: stress loads, the CSV of every reading, temperature cut-offs.
- `crates/markii-gpui/src/bench_view.rs` and `stress_view.rs`: the screens.

On the Mac:
- **GPU load**: wgpu uses Metal there (`metal` feature in `markii-core/Cargo.toml`).
- **Uncached disk read**: `open_uncached` in `bench.rs` drops the file's cached pages and sets `F_NOCACHE`.
- **Readings for the CSV**: `stress::readings()` reads `Telemetry`, so whatever the SMC reader fills in (temperatures, fans, CPU power from `PCPC`/`PC0C` if present) shows up in the file without more work.
- **Keep the rules**: the test stops when the sheet or Mark II closes (`stop_helpers()` stops both), and it stays marked experimental.

### GPUs and RAM on the Mac (v0.9.1)

`mac.rs` lists every GPU `system_profiler` reports, so a Mac with two shows the Dedicada / Integrada / As duas switch. The memory voltage comes from the SMC key `VM0R`. macOS doesn't report timings: the panel shows the standard CL for the speed.

Checked on 2026-12-07 on a MacBookPro9,2 (13", Intel HD 4000, macOS 13.7), with the ignored tests `full_run` and `short_run`:
- GPU stress runs through Metal on the HD 4000, with no errors.
- Disk: the benchmark reads about 507 MB/s and writes about 493 MB/s; the stress load runs at about 478 MB/s. The temporary files are removed.
- Memory: 7.4 GB tested, no errors.
- `VM0R` doesn't exist on this model, so the memory voltage stays empty.

Still to check: the two-GPU panel (needs a Mac with two GPUs) and the stress screens in the app, including the temperature cut-offs.

## 2. iPhone app

The iPhone app is a SwiftUI app in `ios/` (an Xcode project). Like the Android app, it reads a PC running Mark II over the local network.

The protocol is in `crates/markii-core/src/remote.rs` (header comment). The Android client is `android/app/src/main/java/com/akaineko/markii/Api.kt`:
- `GET /v1/hello` → `{"app":"markii","v":1,"host":...}`. This is the "is it Mark II?" check.
- `POST /v1/pair {"pin":"123456","device":"iPhone"}` → `{"token":...}`. Store the token in the **Keychain**.
- `GET /v1/snapshot` with `Authorization: Bearer <token>` → a Snapshot JSON, polled about once a second. Its fields are in `crates/markii-core/src/snapshot.rs`; `Snap.from` in `Api.kt` shows the optional ones.
- The default port is **47820**. The user types the PC's address, which Mark II shows in Configurações.
- Later: deck (`/v1/deck`, `/v1/press`), virtual monitor (`/v1/screen`, `/v1/input`).

Info.plist:
- `NSAppTransportSecurity` → `NSAllowsLocalNetworking = true`, because Mark II speaks plain HTTP on the LAN.
- `NSLocalNetworkUsageDescription` in Portuguese, for example "Para ler o Mark II do seu PC na rede local."

Look:
- Same themes and colors as Android `Theme.kt` and GPUI `theme.rs`.
- Panels: CPU, GPU, RAM, temperatures, alerts.

Installing with a free Apple ID:
1. In Xcode → Signing, pick the "Personal Team".
2. On the iPhone, turn on Settings → Privacy & Security → **Developer Mode**.
3. Run the app from Xcode.

The app stops opening after **7 days**, and running it again from Xcode renews it. There is no IPA for the GitHub releases without a paid account, so ship the source only.

Done when: the iPhone pairs with the PIN and shows the PC's live numbers on the same Wi-Fi.
