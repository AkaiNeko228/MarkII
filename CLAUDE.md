# Mark II: notes for Claude

Mark II is a PC monitor written in Rust:
- `crates/markii-core` is the sensors, alerts, RGB (OpenRGB SDK) and LAN server.
- `crates/markii-gpui` is the GPUI desktop app.
- `android/` is the Android, Quest and Pico companion app.
- `sensors/` is the Windows LibreHardwareMonitor helper.

## Working with the owner
- Write to the owner in **Portuguese (Brazil)**. Code, comments and commit messages stay in English. UI text and the README are in Portuguese.
- Commit, push and publish releases **only when the owner says so**. Show the change running first.
- Keep `android/.../MainActivity.kt` uncommitted while it has local changes (the "Usar sem PC" mode is on hold).
- Never commit test media the owner brings (for example the Ubuntu startup sound) or anything kept only in a scratchpad.
- Don't change firewall, security or system settings yourself. Tell the owner what to change.

## Rules the app keeps
- **Nothing runs in the background.** Closing the window ends Mark II and every helper it started: OpenRGB, the VR panel, the LAN server, the sensors helper, previews. See `stop_helpers()` in `crates/markii-gpui/src/main.rs`.
- Logs never contain the pairing PIN or tokens.
- The LAN server is read-only and off by default. Devices pair with a 6-digit PIN and then send `Authorization: Bearer <token>`.
- Builds made outside the release scripts show "beta (teste)". `scripts/package.ps1` and CI set `MARKII_RELEASE=1`.

## Releases
- Bump `version` in both `crates/markii-core/Cargo.toml` and `crates/markii-gpui/Cargo.toml`, and add a `## vX.Y.Z` section to the README.
- Windows zip: `scripts\package.ps1` writes it to `dist/`.
- Before tagging, run `.github/workflows/linux.yml` on `main` (`gh workflow run linux.yml --ref main`) and wait for it to pass.
- Then tag `vX.Y.Z`, push the tag and run `gh release create` with the Windows zip. Publishing triggers `linux.yml` and `android.yml`, which attach the Linux tar.gz and the APK.
- The in-app updater reads `releases/latest`, so a `--prerelease` is not offered to users.

## Ports in progress
- macOS (Intel first) and an iPhone app: see `docs/mac-iphone.md`.
