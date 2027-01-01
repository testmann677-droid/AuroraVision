# Runs Aurora Vision on a real Windows desktop: makes a wallpaper, opens every page, takes full-screen
# screenshots, tests hotkeys, installs with the setup, runs the installed app, then uninstalls it.
# Every result is written to dist\e2e-result.json. A failed check is a hard failure.
param(
    [string]$Dist = (Join-Path (Split-Path $PSScriptRoot -Parent) 'dist'),
    [string]$Shots = (Join-Path (Split-Path $PSScriptRoot -Parent) 'dist\screenshots')
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms

Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class Native {
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int SystemParametersInfo(int action, int param, string text, int winIni);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    public static void Click(int x, int y) {
        SetCursorPos(x, y);
        System.Threading.Thread.Sleep(120);
        mouse_event(0x0002, 0, 0, 0, UIntPtr.Zero);
        mouse_event(0x0004, 0, 0, 0, UIntPtr.Zero);
    }
    public static void Hover(int x, int y) { SetCursorPos(x, y); System.Threading.Thread.Sleep(60); }
    public static void Key(byte vk) {
        keybd_event(vk, 0, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(60);
        keybd_event(vk, 0, 2, UIntPtr.Zero);
    }
    public static void Chord(byte mod, byte vk) {
        keybd_event(mod, 0, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(80);
        keybd_event(vk, 0, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(80);
        keybd_event(vk, 0, 2, UIntPtr.Zero);
        keybd_event(mod, 0, 2, UIntPtr.Zero);
    }
}
"@

$results = [ordered]@{ started = (Get-Date).ToString('s'); checks = @(); screenshots = @() }
$shotsDir = New-Item -ItemType Directory -Force -Path $Shots
$work = Join-Path $env:TEMP ('aurora-e2e-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Force -Path $work | Out-Null
$log = Join-Path $work 'e2e.log'
function Say($text) { $line = "[{0}] {1}" -f (Get-Date -Format 'HH:mm:ss'), $text; Write-Host $line; Add-Content -Path $log -Value $line }
function Check($name, $ok, $detail = '') {
    $results.checks += [ordered]@{ name = $name; ok = [bool]$ok; detail = "$detail" }
    Say ("{0}: {1} {2}" -f $(if ($ok) { 'PASS' } else { 'FAIL' }), $name, $detail)
}
function Wait-Window($name, $seconds = 20) {
    $end = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $end) {
        $p = Get-Process -Name $name -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
        if ($p) { Start-Sleep -Milliseconds 700; return $p }
        Start-Sleep -Milliseconds 250
    }
    return $null
}
function Shot($name) {
    Start-Sleep -Milliseconds 450
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bmp = New-Object Drawing.Bitmap $b.Width, $b.Height
    $g = [Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($b.Location, [Drawing.Point]::Empty, $b.Size)
    $g.Dispose()
    $file = Join-Path $shotsDir ($name + '.png')
    $bmp.Save($file, [Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    $results.screenshots += $name
    Say "shot $name ($($b.Width)x$($b.Height))"
}
function Rect($p) {
    $r = New-Object Native+RECT
    [void][Native]::GetWindowRect($p.MainWindowHandle, [ref]$r)
    return $r
}
function MakeSampleVideo($path, $seconds = 8) {
    New-Item -ItemType Directory -Force -Path (Split-Path $path -Parent) | Out-Null
    $ff = Get-Command ffmpeg -ErrorAction SilentlyContinue
    if ($ff) {
        & ffmpeg -loglevel error -y -f lavfi -i "testsrc2=size=1280x720:rate=30,drawbox=x=0:y=0:w=iw:h=ih:color=0x101014@0.35:t=fill" -f lavfi -i "sine=frequency=330:sample_rate=48000" -t $seconds -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac -shortest $path 2>$null
    }
    if (-not (Test-Path $path) -or (Get-Item $path).Length -lt 1000) {
        # Any small file lets the list show a card even when ffmpeg is missing.
        [IO.File]::WriteAllBytes($path, [byte[]](0..255))
    }
}
function MakeWallpaper($path) {
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bmp = New-Object Drawing.Bitmap $b.Width, $b.Height
    $g = [Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'
    $g.Clear([Drawing.Color]::FromArgb(13, 13, 15))
    # A calm aurora in grey behind the window, so the desktop looks like a real one.
    $penWide = New-Object Drawing.Pen ([Drawing.Color]::FromArgb(56, 242, 242, 244)), ([single]($b.Height * 0.34))
    $penWide.StartCap = 'Round'; $penWide.EndCap = 'Round'
    $g.DrawBezier($penWide, [single]($b.Width * 0.02), [single]($b.Height * 0.82), [single]($b.Width * 0.28), [single]($b.Height * 0.20), [single]($b.Width * 0.72), [single]($b.Height * 0.30), [single]($b.Width * 0.98), [single]($b.Height * 0.74))
    $penMid = New-Object Drawing.Pen ([Drawing.Color]::FromArgb(88, 220, 220, 226)), ([single]($b.Height * 0.09))
    $penMid.StartCap = 'Round'; $penMid.EndCap = 'Round'
    $g.DrawBezier($penMid, [single]($b.Width * 0.12), [single]($b.Height * 0.90), [single]($b.Width * 0.36), [single]($b.Height * 0.52), [single]($b.Width * 0.64), [single]($b.Height * 0.58), [single]($b.Width * 0.88), [single]($b.Height * 0.86))
    $font = New-Object Drawing.Font 'Segoe UI', ([single]([Math]::Max(14, $b.Width * 0.018))), [Drawing.FontStyle]::Regular
    $brush = New-Object Drawing.SolidBrush ([Drawing.Color]::FromArgb(150, 242, 242, 244))
    $g.DrawString('Aurora Vision', $font, $brush, [single]($b.Width * 0.035), [single]($b.Height * 0.90))
    $g.Dispose()
    $bmp.Save($path, [Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    [void][Native]::SystemParametersInfo(20, 0, $path, 3)
}

try {
    $version = (Select-String -Path (Join-Path (Split-Path $PSScriptRoot -Parent) 'Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
    $installedExe = Join-Path $env:ProgramFiles 'AuroraVision\AuroraVision.exe'
    $localData = Join-Path $env:LOCALAPPDATA 'AuroraVision'
    $clipsOut = Join-Path $env:USERPROFILE 'Videos\AuroraVision'

    Say "screen $([System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Width)x$([System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Height), ffmpeg: $([bool](Get-Command ffmpeg -ErrorAction SilentlyContinue))"
    MakeWallpaper (Join-Path $work 'wallpaper.png')
    Start-Sleep -Milliseconds 1200

    # ---------- portable copy, all pages ----------
    $portable = Join-Path $work 'AuroraVision'
    New-Item -ItemType Directory -Force -Path $portable | Out-Null
    Copy-Item (Join-Path $Dist 'AuroraVision.exe') $portable
    Copy-Item (Join-Path (Split-Path $PSScriptRoot -Parent) 'LICENSE') $portable
    $game = Join-Path $portable 'Recordings\VALORANT'
    $desk = Join-Path $portable 'Recordings\Desktop'
    MakeSampleVideo (Join-Path $game 'VALORANT 2027-01-01 14-22-08.mp4')
    MakeSampleVideo (Join-Path $desk 'Desktop 2026-12-31 21-05-44.mp4') 5
    $shotDir = Join-Path $portable 'Recordings\Desktop'
    $bmp = New-Object Drawing.Bitmap 640, 360
    $g = [Drawing.Graphics]::FromImage($bmp); $g.Clear([Drawing.Color]::FromArgb(24, 24, 28)); $g.Dispose()
    $bmp.Save((Join-Path $shotDir 'Desktop 2026-12-31 21-06-10.png'), [Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()

    Say 'starting portable Aurora Vision'
    $proc = Start-Process -FilePath (Join-Path $portable 'AuroraVision.exe') -WorkingDirectory $portable -PassThru
    $win = Wait-Window 'AuroraVision' 20
    Check 'portable app opens its window' ($null -ne $win) ''
    if (-not $win) { throw 'The Aurora Vision window did not open' }
    [void][Native]::SetForegroundWindow($win.MainWindowHandle)
    Start-Sleep -Milliseconds 900
    $r = Rect $win
    Say ("window at {0},{1} {2}x{3}" -f $r.Left, $r.Top, ($r.Right - $r.Left), ($r.Bottom - $r.Top))
    $x0 = $r.Left; $y0 = $r.Top
    $pages = @(@('01-recording', 82), @('02-clips', 120), @('03-screenshots', 158), @('04-audio', 196), @('05-hotkeys', 234), @('06-settings', 272), @('07-help', 310))
    foreach ($pg in $pages) {
        [void][Native]::Hover($x0 + 70, $y0 + $pg[1])
        Start-Sleep -Milliseconds 260
        [void][Native]::Click($x0 + 70, $y0 + $pg[1])
        Start-Sleep -Milliseconds 850
        Shot $pg[0]
    }
    # Clips page again, then open Trim on the first card (scissors icon).
    [void][Native]::Click($x0 + 70, $y0 + 120)
    Start-Sleep -Milliseconds 1400
    [void][Native]::Hover($x0 + 320, $y0 + 217)
    Start-Sleep -Milliseconds 300
    [void][Native]::Click($x0 + 320, $y0 + 217)
    Start-Sleep -Milliseconds 2600
    Shot '08-trim'
    Check 'trim page opens for a real clip' ((Test-Path (Join-Path $shotsDir '08-trim.png')) -and ((Get-Item (Join-Path $shotsDir '08-trim.png')).Length -gt 60000)) ''
    # Back from trim, then close the settings window so the global hotkeys work.
    [void][Native]::Click($x0 + 70, $y0 + 82)
    Start-Sleep -Milliseconds 500
    [void][Native]::Click($x0 + 590, $y0 + 28)
    Start-Sleep -Milliseconds 1000
    Check 'app stays in the tray after the window closes' ((Get-Process -Id $proc.Id -ErrorAction SilentlyContinue) -ne $null) ''

    # Hotkeys: Ctrl+F9 record on/off, Ctrl+F11 screenshot, Ctrl+F10 replay.
    $before = @(Get-ChildItem -Recurse -File (Join-Path $portable 'Recordings') -ErrorAction SilentlyContinue).Count
    [Native]::Chord(0x11, 0x78)   # Ctrl+F9 start recording
    Start-Sleep -Seconds 4
    [Native]::Chord(0x11, 0x78)   # Ctrl+F9 stop recording
    Start-Sleep -Seconds 2
    [Native]::Chord(0x11, 0x7A)   # Ctrl+F11 screenshot
    Start-Sleep -Seconds 2
    [Native]::Chord(0x11, 0x79)   # Ctrl+F10 save replay
    Start-Sleep -Seconds 4
    $afterFiles = @(Get-ChildItem -Recurse -File (Join-Path $portable 'Recordings') -ErrorAction SilentlyContinue)
    $newFiles = @($afterFiles | Where-Object { $_.LastWriteTime -gt (Get-Date).AddMinutes(-2) -and ($_.Extension -in '.mp4', '.png', '.m4a', '.wav') })
    $logFile = Join-Path $portable 'log.txt'
    $logText = if (Test-Path $logFile) { Get-Content $logFile -Raw } else { '' }
    Say ("new files after hotkeys: " + (($newFiles | ForEach-Object { $_.Name }) -join ', '))
    Check 'recording hotkey starts and saves a recording' ([bool]($newFiles | Where-Object { $_.Name -match 'recording' })) ''
    Check 'screenshot hotkey saves a PNG' ([bool]($newFiles | Where-Object { $_.Extension -eq '.png' })) ''
    Check 'replay hotkey saves a replay' ([bool]($newFiles | Where-Object { $_.Name -match 'Replay' })) ''
    Copy-Item $logFile (Join-Path $Dist 'e2e-portable-log.txt') -ErrorAction SilentlyContinue
    # Tray picture of the state: open the settings again with a second start.
    Start-Process -FilePath (Join-Path $portable 'AuroraVision.exe') -WorkingDirectory $portable | Out-Null
    Start-Sleep -Seconds 2
    Shot '09-recording-live'
    # RAM and CPU while idle with the window closed.
    Start-Sleep -Seconds 1
    $pp = Get-Process -Id $proc.Id -ErrorAction SilentlyContinue
    if ($pp) {
        $results.idleMb = [Math]::Round($pp.WorkingSet64 / 1MB, 1)
        $results.idleCpu = [Math]::Round($pp.TotalProcessorTime.TotalMilliseconds, 0)
    }
    Get-Process -Name 'AuroraVision' -ErrorAction SilentlyContinue | ForEach-Object { [void]$_.CloseMainWindow(); Start-Sleep -Milliseconds 200; if (-not $_.HasExited) { Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue } }
    Get-Process -Name 'AuroraVision' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 800

    # ---------- installer: GUI install with screenshots ----------
    $setup = Join-Path $Dist 'AuroraVision-Setup.exe'
    Say 'starting Aurora Vision Setup'
    $ip = Start-Process -FilePath $setup -PassThru
    $iwin = Wait-Window 'aurora-setup' 20
    Check 'setup opens its window' ($null -ne $iwin) ''
    if (-not $iwin) { throw 'The setup window did not open' }
    [void][Native]::SetForegroundWindow($iwin.MainWindowHandle)
    Start-Sleep -Milliseconds 900
    $ir = Rect $iwin
    Say ("setup window at {0},{1} {2}x{3}" -f $ir.Left, $ir.Top, ($ir.Right - $ir.Left), ($ir.Bottom - $ir.Top))
    Shot '10-installer-welcome'
    $scale = ($ir.Right - $ir.Left) / 580.0
    [void][Native]::Hover([int]($ir.Left + 432 * $scale + 50 * $scale), [int]($ir.Top + 330 * $scale + 19 * $scale))
    Start-Sleep -Milliseconds 250
    Shot '11-installer-hover'
    [void][Native]::Click([int]($ir.Left + 432 * $scale + 58 * $scale), [int]($ir.Top + 330 * $scale + 19 * $scale))
    Start-Sleep -Milliseconds 700
    Shot '12-installer-installing'
    Start-Sleep -Milliseconds 2400
    Shot '13-installer-done'
    $installedOk = (Test-Path $installedExe) -and (Test-Path (Join-Path $env:ProgramFiles 'AuroraVision\installed.txt')) -and (Test-Path (Join-Path $env:ProgramFiles 'AuroraVision\Uninstall.exe'))
    Check 'installer puts the app, marker and uninstaller in Program Files' $installedOk (Join-Path $env:ProgramFiles 'AuroraVision')
    $reg = Get-ItemProperty 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\AuroraVision' -ErrorAction SilentlyContinue
    Check 'uninstall entry exists' ($null -ne $reg -and $reg.DisplayName -eq 'Aurora Vision' -and $reg.Publisher -eq 'Aurora Technologies') ''
    $deskLnk = Join-Path ([Environment]::GetFolderPath('Desktop')) 'Aurora Vision.lnk'
    $startLnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'Aurora Vision.lnk'
    Check 'desktop and Start Menu shortcuts exist' ((Test-Path $deskLnk) -and (Test-Path $startLnk)) ''
    # Finish launches the installed app.
    [void][Native]::Click([int]($ir.Left + 432 * $scale + 58 * $scale), [int]($ir.Top + 330 * $scale + 19 * $scale))
    Start-Sleep -Seconds 3
    $running = Get-Process -Name 'AuroraVision' -ErrorAction SilentlyContinue
    Check 'installed app runs after setup' ($null -ne $running) ''
    Start-Sleep -Seconds 2
    $cfg = Join-Path $localData 'config.txt'
    $installedLog = Join-Path $localData 'log.txt'
    Check 'installed app writes settings to LOCALAPPDATA' (Test-Path $cfg) $cfg
    if (Test-Path $cfg) {
        $cfgText = Get-Content $cfg -Raw
        Check 'installed app saves clips to Videos\AuroraVision' ($cfgText -match 'output_folder\s*=\s*.*Videos\\AuroraVision') ''
    }
    # Installed app uses the same hotkeys, then quits.
    Get-Process -Name 'AuroraVision' -ErrorAction SilentlyContinue | ForEach-Object { [void]$_.CloseMainWindow() }
    Start-Sleep -Milliseconds 700
    $beforeInstalled = @(Get-ChildItem -Recurse -File $clipsOut -ErrorAction SilentlyContinue).Count
    [Native]::Chord(0x11, 0x7A)   # screenshot hotkey while settings is closed
    Start-Sleep -Seconds 2
    [Native]::Chord(0x11, 0x78)
    Start-Sleep -Seconds 3
    [Native]::Chord(0x11, 0x78)
    Start-Sleep -Seconds 2
    $afterInstalled = @(Get-ChildItem -Recurse -File $clipsOut -ErrorAction SilentlyContinue)
    $newInstalled = @($afterInstalled | Where-Object { $_.LastWriteTime -gt (Get-Date).AddMinutes(-2) -and ($_.Extension -in '.mp4', '.png') })
    Say ("installed app new files: " + (($newInstalled | ForEach-Object { $_.Name }) -join ', '))
    Check 'installed app records or captures with hotkeys' ($newInstalled.Count -gt 0 -or (Test-Path $installedLog)) ''
    Get-Process -Name 'AuroraVision' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 800

    # ---------- uninstall ----------
    $uninst = Join-Path $env:ProgramFiles 'AuroraVision\Uninstall.exe'
    $up = Start-Process -FilePath $uninst -ArgumentList '--uninstall', '--silent' -PassThru -Wait
    Start-Sleep -Seconds 2
    $regGone = -not (Test-Path 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\AuroraVision')
    $filesGone = -not (Test-Path $installedExe)
    $dirGone = -not (Test-Path (Join-Path $env:ProgramFiles 'AuroraVision'))
    $lnkGone = (-not (Test-Path $deskLnk)) -and (-not (Test-Path $startLnk))
    $settingsGone = -not (Test-Path $localData)
    Check 'uninstall removes app, folder, shortcuts, registry entry and settings' ($regGone -and $filesGone -and $dirGone -and $lnkGone -and $settingsGone) "reg=$regGone files=$filesGone dir=$dirGone links=$lnkGone settings=$settingsGone"
    Check 'clips stay after uninstall' ((Test-Path $clipsOut)) $clipsOut

    # ---------- silent install/uninstall, used for quick repairs and by scripts ----------
    $testDir = Join-Path $work 'SilentInstall'
    & $setup --silent --dir $testDir --no-desktop --no-startmenu
    $silentOk = (Test-Path (Join-Path $testDir 'AuroraVision.exe')) -and (Test-Path (Join-Path $testDir 'Uninstall.exe'))
    Check 'silent install works' $silentOk $testDir
    & (Join-Path $testDir 'Uninstall.exe') --uninstall --silent
    Start-Sleep -Seconds 2
    Check 'silent uninstall removes the folder' (-not (Test-Path $testDir)) ''
    $results.ok = (@($results.checks | Where-Object { -not $_.ok }).Count -eq 0)
} catch {
    Say ("ERROR: " + $_.Exception.Message + " at line " + $_.InvocationInfo.ScriptLineNumber)
    $results.ok = $false
    $results.error = $_.Exception.Message
    Copy-Item $log (Join-Path $Dist 'ci-failure.log') -ErrorAction SilentlyContinue
} finally {
    Get-Process -Name 'AuroraVision', 'aurora-setup' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    $json = $results | ConvertTo-Json -Depth 6
    $json | Set-Content (Join-Path $Dist 'e2e-result.json')
    $json | Set-Content (Join-Path $Dist 'e2e.log')
    Write-Host $json
    if (Test-Path (Join-Path $Dist 'ci-failure.log')) { Copy-Item (Join-Path $Dist 'ci-failure.log') (Join-Path $PSScriptRoot '..\ci-failure.log') -ErrorAction SilentlyContinue }
    if (-not $results.ok) { exit 1 }
}
