<p align="center"><img src="icon/logo.png" width="96" alt="Aurora Vision logo"></p>

<h3 align="center">Aurora Vision</h3>

<p align="center">A very light instant replay and gameplay recorder for Windows, written in Rust.<br>Press a key and the last minute of your game is saved.</p>

<p align="center">A clean glass interface with subtle contour lines and a new camera-lens logo, in the Aurora style.</p>

<p align="center"><a href="https://github.com/testmann677-droid/AuroraVision/releases/latest/download/AuroraVision-Setup.exe">Download the installer</a> · <a href="https://github.com/testmann677-droid/AuroraVision/releases/latest/download/AuroraVision.exe">Download AuroraVision.exe</a> · <a href="https://github.com/testmann677-droid/AuroraVision/releases">All releases</a></p>

One small file, no account, no ads, no watermark. It goes online only to look for a new version. If Discord is open, it can tell Discord on your PC which game you play; you can turn that off.

Aurora Vision ™ — Aurora Technologies.

## What it does

- **Instant replay**: keeps the last 5 seconds to 20 minutes in RAM or on the drive and saves it with one key
- **Recording**: records from the start until you press the key again
- **Screenshots page**: saves a PNG of the screen and keeps every shot with your clips
- **Up to 4K and 240 FPS**, with whole screen, game only, or one chosen game
- **Multi-monitor pick**: choose the monitor, the one you play on, or only the game window
- **Audio**: game sound and microphone selection, Game only or Game + Discord, separate audio tracks, constant quality
- **Clips page**: watch, trim, copy for Discord, or delete clips, also several at once, sorted by game
- **Optimize**: one button that quits Medal, OBS and Overwolf (Outplayed)
- **On and off with one key**, or by itself when a game opens and closes
- **Starts with Windows**, with a clean glass look, contour fade background and white text
- **Your own mix**: game, microphone and notification volume
- **Mouse on or off**, **stretched resolutions** that fill the whole video
- **All hotkeys can be changed**, and there is a tray menu near the clock
- **Built-in updater** that checks the releases on this repository and updates in place

## Download and install

1. [Download AuroraVision-Setup.exe](https://github.com/testmann677-droid/AuroraVision/releases/latest/download/AuroraVision-Setup.exe) and run it. It asks for admin to install to `Program Files\AuroraVision`. You can pick another folder, and it makes Start Menu and desktop shortcuts plus an uninstall entry.
2. Or [download AuroraVision.exe](https://github.com/testmann677-droid/AuroraVision/releases/latest/download/AuroraVision.exe) and keep it in a folder of its own. A portable copy keeps its settings and clips next to it.
3. Open Aurora Vision. The settings open and the app is on.
4. Play, then press **Ctrl+F10** to save the last 60 seconds.

The installed app keeps settings in `%LOCALAPPDATA%\AuroraVision` and clips in `Videos\AuroraVision`, so it works on a read-only Program Files folder. Windows may say "Windows protected your PC", because the app is new and not signed. Click **More info**, then **Run anyway**.

Every release has its own dated tag, for example `aurora-vision-v1.1.0-2027-01-01-2000`. Older releases and their files stay on the [Releases page](https://github.com/testmann677-droid/AuroraVision/releases).

## Hotkeys

You can change every key. Right-click the Aurora Vision icon near the clock, open **Settings**, go to **Hotkeys**, click a key and press the new one.

| Key at first | |
|---|---|
| Ctrl+F10 | Save the replay |
| Ctrl+F9 | Start or stop recording |
| Ctrl+F8 | Turn Aurora Vision on or off |
| Ctrl+F7 | Copy the last clip for Discord |
| Ctrl+F11 | Take a screenshot |
| Ctrl+F6 | Turn the microphone on or off, when it is recorded |

## Pages

- **Recording** — replay length, where the replay is kept, what to record, resolution, frame rate, bit rate, quality, stretch, HEVC and mouse
- **Clips** — every clip sorted by game, with play, trim, copy for Discord and delete
- **Trim** — drag both ends, watch the result and save a shorter clip
- **Screenshots** — every screenshot, with copy and delete
- **Audio** — PC sound, Discord sound, microphone, separate audio and notification volume
- **Hotkeys** — all six keys
- **Settings** — optimize other recorders, save folder, desktop folder, Discord copies, Discord status, priority, start with Windows, auto on/off, updates
- **Help** — report a bug, log file, project page and license

## Build and test

See [BUILDING.md](BUILDING.md). Releases are built and published by GitHub Actions on free Windows runners (`.github/workflows/release.yml`).

## Credits and license

Aurora Vision is released under the MIT license (see [LICENSE](LICENSE)). The recorder core is based on the MIT-licensed Crust project by kleo6647; see [THIRD-PARTY.md](THIRD-PARTY.md). The GUI, branding, installer and updater are Aurora Vision's own.

Aurora Vision ™ — Aurora Technologies.
