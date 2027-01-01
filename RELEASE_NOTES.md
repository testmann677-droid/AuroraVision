## Aurora Vision 1.0.0

First public Aurora Vision release. The whole app is under our own brand, with the same recorder features as before.

### New look

- New GUI on every page: Recording, Clips, Trim, Screenshots, Audio, Hotkeys, Settings and Help, plus the update popup, tray menu and new version window.
- Only black, dark grey, grey and white. No blue and no accent colour.
- Content boxes are about 59% darker than the window background. One button style, one slider style and one card style everywhere.
- Bigger, readable text. No helper text under buttons and no how-to text outside Help.
- Rounded corners on the window, panels, buttons, menus and popups.
- Short animations for page changes, hover, switches, the tray menu and popups. Timers stop when the motion ends, so idle CPU stays near zero.
- No glass, blur, gradients or noise.
- New Aurora mark: a black tile with a lean white aurora arc. Multi-size `.ico` from 16 to 256 px for the exe, window, tray and installer.

### Branding and files

- App name Aurora Vision, exe `AuroraVision.exe`, installer `AuroraVision-Setup.exe`.
- Registry key `HKCU\Software\AuroraVision`, autostart entry `Aurora Vision`.
- The installed app keeps settings in `%LOCALAPPDATA%\AuroraVision` and clips in `Videos\AuroraVision`. A portable copy keeps both next to the exe.
- Updater and GitHub links point to `testmann677-droid/AuroraVision`.
- Dated release tags like `aurora-vision-v1.0.0-2027-01-01-1800`. Every older release keeps its files.

### Installer and updater

- New Aurora Vision Setup in the same dark style: asks for admin, lets you pick the folder (default Program Files), makes Start Menu and desktop shortcuts, adds an uninstall entry.
- Uninstall removes the app, shortcuts, registry entry and settings. Clips stay in `Videos\AuroraVision`.
- The updater reads the new release tags, checks the SHA-256 of `AuroraVision.exe`, downloads it, and replaces the app in place. For a copy in Program Files it asks Windows for admin permission. Settings and hotkeys stay.

### What was checked

- The Windows build runner compiled the app and installer and passed the unit tests.
- The app was not started on the build runner for this release. Please test it on your PC and report anything that is wrong.
- No new CPU, RAM or FPS numbers were measured for this build. The numbers in the upstream recorder README (about 259 MB RAM with a 60 second 1440p60 replay in memory, and 0.14% CPU) are from an older version on the author's PC.

### Credits

- Aurora Vision ™ — Aurora Technologies.
- The recorder core is based on the MIT-licensed Crust project by kleo6647. See `LICENSE` and `THIRD-PARTY.md`.
