# Build Aurora Vision

You need [Rust](https://rustup.rs) and Python with Pillow for the icon tools. No Visual Studio, Windows SDK or MinGW.

```
rustup toolchain install 1.101.0-x86_64-pc-windows-gnu --profile minimal --target x86_64-pc-windows-gnullvm
rustup default 1.101.0-x86_64-pc-windows-gnu
rustup component add rust-mingw --target x86_64-pc-windows-gnullvm
cargo build --release
```

The app is then `target\x86_64-pc-windows-gnullvm\release\aurora-vision.exe`. `cargo test` runs the tests.

`python tools/make_icon.py` redraws the icon, the logo and the Windows resources (icon, version, installer manifest). Run it again after you change the version in `Cargo.toml` and the installer's `Cargo.toml`.

`powershell -ExecutionPolicy Bypass -File scripts/build.ps1` builds everything: `dist\AuroraVision.exe`, `dist\AuroraVision-Setup.exe` and `dist\AuroraVision-<version>.zip`.

`powershell -ExecutionPolicy Bypass -File scripts/windows-e2e.ps1` runs the desktop test on Windows: it opens every page, takes full-screen screenshots, tests the hotkeys, installs, runs the installed app and uninstalls. The GitHub Actions workflow `.github/workflows/release.yml` runs it on every release.
