## Aurora Vision 1.0.0

First Aurora Vision release. The whole app is rebuilt under our own brand, with the same recorder features as before.

### New look

- New GUI on every page: Recording, Clips, Trim, Screenshots, Audio, Hotkeys, Settings and Help.
- Only black, dark grey, grey and white. No blue, no orange, no accent colour and no gradients.
- Content boxes are about 59% darker than the window background. One button style, one slider style and one card style everywhere.
- Bigger, readable text. No helper text under buttons and no how-to text outside Help.
- Rounded corners on the window, panels, buttons, menus and popups.
- Short animations for page changes, hover, switches, the tray menu, lists and the update popup. Timers stop when the motion ends, so idle CPU stays at zero.
- No glass or blur. The background is solid, so Windows does no blur work.
- New Aurora mark: a black tile with a lean white aurora arc. Real multi-size `.ico` from 16 to 256 px for the exe, window, tray and installer.

### Branding and files

- App name Aurora Vision, exe `AuroraVision.exe`, installer `AuroraVision-Setup.exe`.
- New registry key `HKCU\Software\AuroraVision`, autostart entry `Aurora Vision`, settings file `config.txt` in `%LOCALAPPDATA%\AuroraVision` when installed (next to the exe for a portable copy), clips in `Videos\AuroraVision` when installed.
- Updater and GitHub links point to `testmann677-droid/AuroraVision`.
- Dated release tags like `aurora-vision-v1.0.0-2027-01-01-1800`. Every older release keeps its files.

### Installer and updater

- New Aurora Vision Setup in the same dark style: asks for admin, lets you pick the folder (default Program Files), makes Start Menu and desktop shortcuts, adds an uninstall entry.
- Uninstall removes the app, shortcuts, registry entry and settings. Clips stay in `Videos\AuroraVision`.
- Updater reads the new release tags, checks the SHA-256 of `AuroraVision.exe`, replaces the app in place and keeps settings and hotkeys.

### Tests

- Unit tests run on the Windows build.
- The Windows desktop test launches the app, takes full-screen screenshots of every page and the installer, tests all hotkeys, installs, runs the installed app and uninstalls.
- Idle memory and CPU are measured on the runner; see the test results below.
