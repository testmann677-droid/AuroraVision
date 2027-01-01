# Draws the Aurora Vision mark and packs it into app.res, logo.png and AuroraVision.ico.
# Run tools/make_icon.py (Python with Pillow) for the icons and Windows resources.
# Icon 1 is the app. Near the clock, 2 is recording, 3 is on and 4 is off. 5 is in the settings window.
$ErrorActionPreference = 'Stop'
python (Join-Path (Split-Path $PSScriptRoot -Parent) 'tools\make_icon.py')
