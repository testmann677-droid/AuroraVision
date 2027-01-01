## Aurora Vision 1.1.0

A full visual redo in the Aurora style. The recorder features are the same, but the whole interface now uses a clean glass look with the new camera-lens logo.

### New look

- **Clean glass everywhere**: the settings window, tray menu, dropdown lists, update popup and installer now use dark frosted glass over a subtle contour and fade background, like the other Aurora apps.
- **New layout**: the settings window is wider and easier to read. Pages sit in a pill bar at the top, each group is a glass card, and all controls line up in clean rows.
- **No clipping**: long values, dropdown names, paths, clip names and the Save/Cancel footer have room now. The window opens at a size that fits a 1080p screen and still scales down to fit smaller ones.
- **One control style**: standard rounded cards, glass dropdown pills, smooth sliders, switches, keycap-style hotkey buttons and one white primary button on every page.
- **Contour and fade background**: faint topographic lines and a soft dark fade give the glass depth without colour, blur blobs or noise.
- **New camera-lens logo**: a white camera lens with clean rings and a soft highlight on a rounded tile with a dark fade background. Multi-size `.ico` from 16 to 256 px for the exe, window, tray, popup and installer.
- **New tray menu and popup**: both match the app glass, with rounded corners, clearer rows, keycap shortcuts and no clipped text.
- **Installer in the same style**: Aurora Vision Setup uses the same glass, contour fade, camera-lens logo, folder card, shortcut switches and progress steps.

### Branding and files

- App name Aurora Vision, exe `AuroraVision.exe`, installer `AuroraVision-Setup.exe`.
- Registry key `HKCU\Software\AuroraVision`, autostart entry `Aurora Vision`.
- The installed app keeps settings in `%LOCALAPPDATA%\AuroraVision` and clips in `Videos\AuroraVision`. A portable copy keeps both next to the exe.
- Updater and GitHub links point to `testmann677-droid/AuroraVision`.
- Dated release tags like `aurora-vision-v1.1.0-2027-01-01-2000`. Every older release keeps its files.

### Installer and updater

- Aurora Vision Setup asks for admin, lets you pick the folder (default Program Files), makes Start Menu and desktop shortcuts, and adds an uninstall entry.
- Uninstall removes the app, shortcuts, registry entry and settings. Clips stay in `Videos\AuroraVision`.
- The updater reads the release tags, checks the SHA-256 of `AuroraVision.exe`, downloads it, and replaces the app in place. For a copy in Program Files it asks Windows for admin permission. Settings and hotkeys stay.

### What was checked

- The Windows build runner compiled the app and installer and passed the unit tests.
- The app was not run on the build runner for this release. Please test it on your PC and report anything that is wrong.
- No new CPU, RAM or FPS numbers were measured for this build. The numbers in the upstream recorder README (about 259 MB RAM with a 60 second 1440p60 replay in memory, and 0.14% CPU) are from an older version on the author's PC.

### Credits

- Aurora Vision ™ — Aurora Technologies.
