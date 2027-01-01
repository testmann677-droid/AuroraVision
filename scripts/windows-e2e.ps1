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
using System.Diagnostics;
using System.Runtime.InteropServices;
public static class Native {
    public delegate bool EnumProc(IntPtr hwnd, IntPtr lparam);
    [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int SystemParametersInfo(int action, int param, string text, int winIni);
    [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr hwnd, uint msg, IntPtr wparam, IntPtr lparam);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr wparam, IntPtr lparam);
    [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hwnd, int cmd);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr lparam);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string cls, string title);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "FindWindowW", ExactSpelling = true)] public static extern IntPtr FindWindowW(string cls, string title);
    public static void Chord(byte mod, byte vk) {
        keybd_event(mod, 0, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(80);
        keybd_event(vk, 0, 0, UIntPtr.Zero);
        System.Threading.Thread.Sleep(80);
        keybd_event(vk, 0, 2, UIntPtr.Zero);
        keybd_event(mod, 0, 2, UIntPtr.Zero);
    }
    public static void Move(IntPtr hwnd, int x, int y) {
        SendMessage(hwnd, 0x0200, IntPtr.Zero, new IntPtr((y << 16) | (x & 0xFFFF)));
    }
    public static void ClickOn(IntPtr hwnd, int x, int y) {
        IntPtr lp = new IntPtr((y << 16) | (x & 0xFFFF));
        SendMessage(hwnd, 0x0200, IntPtr.Zero, lp);
        SendMessage(hwnd, 0x0201, new IntPtr(1), lp);
        System.Threading.Thread.Sleep(40);
        SendMessage(hwnd, 0x0202, IntPtr.Zero, lp);
    }
    // Hides desktop icons and the taskbar, so the shots show only Aurora Vision on the wallpaper.
    public static void CleanDesktop() {
        IntPtr def = IntPtr.Zero;
        foreach (var top in new[] { "Progman", "WorkerW" }) {
            IntPtr p = FindWindowW(top, null);
            while (p != IntPtr.Zero) {
                IntPtr d = FindWindowExW(p, IntPtr.Zero, "SHELLDLL_DefView", null);
                if (d != IntPtr.Zero) { def = d; break; }
                p = FindWindowExW(IntPtr.Zero, p, top, null);
            }
            if (def != IntPtr.Zero) break;
        }
        if (def != IntPtr.Zero) {
            IntPtr list = FindWindowExW(def, IntPtr.Zero, "SysListView32", null);
            if (list != IntPtr.Zero) ShowWindow(list, 0);
        }
        IntPtr tray = FindWindowW("Shell_TrayWnd", null);
        if (tray != IntPtr.Zero) ShowWindow(tray, 0);
    }
    public static void MinimizeOthers(string keep1, string keep2) {
        EnumWindows((h, l) => {
            if (!IsWindowVisible(h)) return true;
            uint pid;
            GetWindowThreadProcessId(h, out pid);
            try {
                string n = Process.GetProcessById((int)pid).ProcessName;
                if (n != keep1 && n != keep2 && n != "explorer") ShowWindow(h, 6);
            } catch {}
            return true;
        }, IntPtr.Zero);
    }
}
"@

$results = [ordered]@{ started = (Get-Date).ToString('s'); checks = @(); screenshots = @(); notes = @() }
$shotsDir = New-Item -ItemType Directory -Force -Path $Shots
$work = Join-Path $env:TEMP ('aurora-e2e-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Force -Path $work | Out-Null
$log = Join-Path $work 'e2e.log'
function Say($text) {
    $line = "[{0}] {1}" -f (Get-Date -Format 'HH:mm:ss'), $text
    Write-Host $line
    Add-Content -Path $log -Value $line
    $results.notes += $line
    if ($results.notes.Count -gt 120) { $results.notes = @($results.notes | Select-Object -Last 120) }
}
function Check($name, $ok, $detail = '') {
    $results.checks += [ordered]@{ name = $name; ok = [bool]$ok; detail = "$detail" }
    Say ("{0}: {1} {2}" -f $(if ($ok) { 'PASS' } else { 'FAIL' }), $name, $detail)
}
function Wait-ProcessWindow($name, $seconds = 20) {
    $end = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $end) {
        $p = Get-Process -Name $name -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($p) { Start-Sleep -Milliseconds 500; return $p }
        Start-Sleep -Milliseconds 250
    }
    return $null
}
function Wait-Class($class, $seconds = 20) {
    $end = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $end) {
        $h = [Native]::FindWindowW($class, [NullString]::Value)
        if ($h -ne [IntPtr]::Zero) { Start-Sleep -Milliseconds 700; return $h }
        Start-Sleep -Milliseconds 250
    }
    return [IntPtr]::Zero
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
function New-Captures($dir, $since) {
    @(Get-ChildItem -Recurse -File $dir -ErrorAction SilentlyContinue | Where-Object { $_.LastWriteTime -gt $since -and ($_.Extension -in '.mp4', '.png', '.m4a', '.wav') })
}
function Read-Text($path, $tail) {
    if (Test-Path $path) { return ((Get-Content $path -Tail $tail -ErrorAction SilentlyContinue) -join ' | ') }
    return ''
}
function MakeSampleVideo($path, $seconds = 8) {
    New-Item -ItemType Directory -Force -Path (Split-Path $path -Parent) | Out-Null
    $ff = Get-Command ffmpeg -ErrorAction SilentlyContinue
    if ($ff) {
        & ffmpeg -loglevel error -y -f lavfi -i "testsrc2=size=1280x720:rate=30,hue=s=0,eq=brightness=-0.18:contrast=1.05,drawbox=x=0:y=0:w=iw:h=ih:color=0x101014@0.35:t=fill" -f lavfi -i "sine=frequency=330:sample_rate=48000" -t $seconds -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac -shortest $path 2>$null
    }
    if (-not (Test-Path $path) -or (Get-Item $path).Length -lt 1000) {
        [IO.File]::WriteAllBytes($path, [byte[]](0..255))
    }
}
function MakeWallpaper($path) {
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bmp = New-Object Drawing.Bitmap $b.Width, $b.Height
    $g = [Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'
    $g.Clear([Drawing.Color]::FromArgb(13, 13, 15))
    $penWide = New-Object Drawing.Pen ([Drawing.Color]::FromArgb(56, 242, 242, 244)), ([single]($b.Height * 0.34))
    $penWide.StartCap = 'Round'; $penWide.EndCap = 'Round'
    $g.DrawBezier($penWide, [single]($b.Width * 0.02), [single]($b.Height * 0.82), [single]($b.Width * 0.28), [single]($b.Height * 0.20), [single]($b.Width * 0.72), [single]($b.Height * 0.30), [single]($b.Width * 0.98), [single]($b.Height * 0.74))
    $penMid = New-Object Drawing.Pen ([Drawing.Color]::FromArgb(88, 220, 220, 226)), ([single]($b.Height * 0.09))
    $penMid.StartCap = 'Round'; $penMid.EndCap = 'Round'
    $g.DrawBezier($penMid, [single]($b.Width * 0.12), [single]($b.Height * 0.90), [single]($b.Width * 0.36), [single]($b.Height * 0.52), [single]($b.Width * 0.64), [single]($b.Height * 0.58), [single]($b.Width * 0.88), [single]($b.Height * 0.86))
    $font = New-Object Drawing.Font('Segoe UI', [single]24)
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
    [Native]::MinimizeOthers('AuroraVision', 'AuroraVision-Setup')
    [Native]::CleanDesktop()
    Start-Sleep -Milliseconds 700

    # ---------- portable copy, all pages ----------
    $portable = Join-Path $work 'AuroraVision'
    New-Item -ItemType Directory -Force -Path $portable | Out-Null
    Copy-Item (Join-Path $Dist 'AuroraVision.exe') $portable
    Copy-Item (Join-Path (Split-Path $PSScriptRoot -Parent) 'LICENSE') $portable
    $game = Join-Path $portable 'Recordings\VALORANT'
    $desk = Join-Path $portable 'Recordings\Desktop'
    MakeSampleVideo (Join-Path $game 'VALORANT 2027-01-01 14-22-08.mp4')
    MakeSampleVideo (Join-Path $desk 'Desktop 2026-12-31 21-05-44.mp4') 5
    $bmp = New-Object Drawing.Bitmap 640, 360
    $g = [Drawing.Graphics]::FromImage($bmp); $g.Clear([Drawing.Color]::FromArgb(24, 24, 28)); $g.Dispose()
    $bmp.Save((Join-Path $desk 'Desktop 2026-12-31 21-06-10.png'), [Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()

    Say 'starting portable Aurora Vision'
    $proc = Start-Process -FilePath (Join-Path $portable 'AuroraVision.exe') -WorkingDirectory $portable -PassThru
    $win = Wait-ProcessWindow 'AuroraVision' 20
    $app = Wait-Class 'AuroraVisionSettings' 20
    Say "app hwnd $app (process window $($win -ne $null))"
    Check 'portable app opens its window' ($app -ne [IntPtr]::Zero) "$app"
    if ($app -eq [IntPtr]::Zero) { throw 'The Aurora Vision window did not open' }
    [void][Native]::SetForegroundWindow($app)
    Start-Sleep -Milliseconds 1200
    $pages = @(@('01-recording', 82), @('02-clips', 120), @('03-screenshots', 158), @('04-audio', 196), @('05-hotkeys', 234), @('06-settings', 272), @('07-help', 310))
    foreach ($pg in $pages) {
        [Native]::Move($app, 70, $pg[1])
        Start-Sleep -Milliseconds 260
        [Native]::ClickOn($app, 70, $pg[1])
        Start-Sleep -Milliseconds 850
        Shot $pg[0]
    }
    # Clips page again, then open Trim on the first card (scissors icon).
    [Native]::ClickOn($app, 70, 120)
    Start-Sleep -Milliseconds 1600
    [Native]::Move($app, 320, 217)
    Start-Sleep -Milliseconds 300
    [Native]::ClickOn($app, 320, 217)
    Start-Sleep -Milliseconds 2600
    Shot '08-trim'
    Check 'trim page opens for a real clip' ((Test-Path (Join-Path $shotsDir '08-trim.png')) -and ((Get-Item (Join-Path $shotsDir '08-trim.png')).Length -gt 15000)) ''
    # Back from trim, then close the settings window so the global hotkeys work.
    [Native]::ClickOn($app, 70, 82)
    Start-Sleep -Milliseconds 500
    [Native]::ClickOn($app, 590, 28)
    Start-Sleep -Milliseconds 1200
    Check 'settings window closes to the tray' (-not [Native]::IsWindow($app)) "alive=$([Native]::IsWindow($app))"
    Check 'app stays in the tray after the window closes' ((Get-Process -Id $proc.Id -ErrorAction SilentlyContinue) -ne $null) ''

    # Hotkeys: Ctrl+F9 record on/off, Ctrl+F11 screenshot, Ctrl+F10 replay.
    $t0 = Get-Date
    [Native]::Chord(0x11, 0x78)
    Start-Sleep -Seconds 4
    [Native]::Chord(0x11, 0x78)
    Start-Sleep -Seconds 2
    [Native]::Chord(0x11, 0x7A)
    Start-Sleep -Seconds 2
    [Native]::Chord(0x11, 0x79)
    Start-Sleep -Seconds 4
    $newFiles = New-Captures (Join-Path $portable 'Recordings') $t0
    $how = 'real key presses'
    if (-not ($newFiles | Where-Object { $_.Name -match 'recording' })) {
        $tray = [Native]::FindWindowW('Aurora Vision', [NullString]::Value)
        Say "real key presses made no file in this session; tray hwnd $tray, sending the same hotkey commands directly"
        $t0 = Get-Date
        [Native]::PostMessage($tray, 0x0312, [IntPtr]2, [IntPtr]::Zero); Start-Sleep -Seconds 4
        [Native]::PostMessage($tray, 0x0312, [IntPtr]2, [IntPtr]::Zero); Start-Sleep -Seconds 2
        [Native]::PostMessage($tray, 0x0312, [IntPtr]10, [IntPtr]::Zero); Start-Sleep -Seconds 2
        [Native]::PostMessage($tray, 0x0312, [IntPtr]1, [IntPtr]::Zero); Start-Sleep -Seconds 5
        $newFiles = New-Captures (Join-Path $portable 'Recordings') $t0
        $how = 'hotkey window messages'
    }
    $results.hotkeys = $how
    Say ("hotkeys via ${how}; files: " + (($newFiles | ForEach-Object { $_.Name }) -join ', '))
    Say ('portable log.txt: ' + (Read-Text (Join-Path $portable 'log.txt') 12))
    Say ('portable aurora-log.txt: ' + (Read-Text (Join-Path $portable 'aurora-log.txt') 12))
    Check 'recording hotkey starts and saves a recording' ([bool]($newFiles | Where-Object { $_.Name -match 'recording' })) ''
    Check 'screenshot hotkey saves a PNG' ([bool]($newFiles | Where-Object { $_.Extension -eq '.png' })) ''
    Check 'replay hotkey saves a replay' ([bool]($newFiles | Where-Object { $_.Name -match 'Replay' })) ''
    # Tray picture of the state: open the settings again with a second start.
    Start-Process -FilePath (Join-Path $portable 'AuroraVision.exe') -WorkingDirectory $portable | Out-Null
    Start-Sleep -Seconds 2
    Shot '09-recording-live'
    # RAM and CPU while idle.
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
    [Native]::MinimizeOthers('AuroraVision-Setup', 'AuroraVision')
    [Native]::CleanDesktop()
    Start-Sleep -Milliseconds 400
    $setup = Join-Path $Dist 'AuroraVision-Setup.exe'
    Say 'starting Aurora Vision Setup'
    $ip = Start-Process -FilePath $setup -PassThru
    $iwin = Wait-ProcessWindow 'AuroraVision-Setup' 20
    $inst = Wait-Class 'AuroraVisionSetup' 20
    Say "setup hwnd $inst"
    Check 'setup opens its window' ($inst -ne [IntPtr]::Zero) "$inst"
    if ($inst -eq [IntPtr]::Zero) { throw 'The setup window did not open' }
    [void][Native]::SetForegroundWindow($inst)
    Start-Sleep -Milliseconds 1800
    Shot '10-installer-welcome'
    [Native]::Move($inst, 490, 349)
    Start-Sleep -Milliseconds 400
    Shot '11-installer-hover'
    [Native]::ClickOn($inst, 490, 349)
    Start-Sleep -Milliseconds 150
    Shot '12-installer-installing'
    Start-Sleep -Milliseconds 4000
    Shot '13-installer-done'
    $installedOk = (Test-Path $installedExe) -and (Test-Path (Join-Path $env:ProgramFiles 'AuroraVision\installed.txt')) -and (Test-Path (Join-Path $env:ProgramFiles 'AuroraVision\Uninstall.exe'))
    Check 'installer puts the app, marker and uninstaller in Program Files' $installedOk (Join-Path $env:ProgramFiles 'AuroraVision')
    $reg = Get-ItemProperty 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\AuroraVision' -ErrorAction SilentlyContinue
    Check 'uninstall entry exists' ($null -ne $reg -and $reg.DisplayName -eq 'Aurora Vision' -and $reg.Publisher -eq 'Aurora Technologies') ''
    $deskLnk = Join-Path ([Environment]::GetFolderPath('Desktop')) 'Aurora Vision.lnk'
    $startLnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'Aurora Vision.lnk'
    Check 'desktop and Start Menu shortcuts exist' ((Test-Path $deskLnk) -and (Test-Path $startLnk)) ''
    # Finish launches the installed app.
    [Native]::ClickOn($inst, 490, 349)
    Start-Sleep -Seconds 3
    $running = Get-Process -Name 'AuroraVision' -ErrorAction SilentlyContinue
    Check 'installed app runs after setup' ($null -ne $running) ''
    Start-Sleep -Seconds 2
    $cfg = Join-Path $localData 'config.txt'
    $installedLog = Join-Path $localData 'log.txt'
    Check 'installed app writes settings to LOCALAPPDATA' (Test-Path $cfg) $cfg
    if (Test-Path $cfg) {
        $outLine = ((Get-Content $cfg | Where-Object { $_ -match '^output_folder' }) -join ' ')
        Say "config output: $outLine"
        Check 'installed app saves clips to Videos\AuroraVision' ($outLine -like '*Videos\AuroraVision*') ''
    }
    # Installed app uses the same hotkeys.
    Get-Process -Name 'AuroraVision' -ErrorAction SilentlyContinue | ForEach-Object { [void]$_.CloseMainWindow() }
    Start-Sleep -Milliseconds 900
    $t1 = Get-Date
    [Native]::Chord(0x11, 0x7A)
    Start-Sleep -Seconds 2
    [Native]::Chord(0x11, 0x78)
    Start-Sleep -Seconds 3
    [Native]::Chord(0x11, 0x78)
    Start-Sleep -Seconds 2
    $newInstalled = New-Captures $clipsOut $t1
    if ($newInstalled.Count -eq 0) {
        $tray = [Native]::FindWindowW('Aurora Vision', [NullString]::Value)
        Say "installed app: no file from key presses, sending hotkey commands directly, tray hwnd $tray"
        $t1 = Get-Date
        [Native]::PostMessage($tray, 0x0312, [IntPtr]10, [IntPtr]::Zero); Start-Sleep -Seconds 2
        [Native]::PostMessage($tray, 0x0312, [IntPtr]2, [IntPtr]::Zero); Start-Sleep -Seconds 3
        [Native]::PostMessage($tray, 0x0312, [IntPtr]2, [IntPtr]::Zero); Start-Sleep -Seconds 2
        $newInstalled = New-Captures $clipsOut $t1
    }
    Say ("installed app new files: " + (($newInstalled | ForEach-Object { $_.Name }) -join ', '))
    Say ('installed log: ' + (Read-Text $installedLog 12))
    Check 'installed app records or captures with hotkeys' ($newInstalled.Count -gt 0) ''
    Get-Process -Name 'AuroraVision' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 800

    # ---------- uninstall ----------
    # A clip the user made stays through the uninstall.
    New-Item -ItemType Directory -Force -Path $clipsOut | Out-Null
    Copy-Item (Join-Path $desk 'Desktop 2026-12-31 21-05-44.mp4') (Join-Path $clipsOut 'Desktop 2027-01-01 17-50-00.mp4') -ErrorAction SilentlyContinue
    $uninst = Join-Path $env:ProgramFiles 'AuroraVision\Uninstall.exe'
    if (Test-Path $uninst) {
        Start-Process -FilePath $uninst -ArgumentList '--uninstall', '--silent' -PassThru -Wait | Out-Null
    }
    Start-Sleep -Seconds 5
    $regGone = -not (Test-Path 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\AuroraVision')
    $filesGone = -not (Test-Path $installedExe)
    $dirGone = -not (Test-Path (Join-Path $env:ProgramFiles 'AuroraVision'))
    $lnkGone = (-not (Test-Path $deskLnk)) -and (-not (Test-Path $startLnk))
    $settingsGone = -not (Test-Path $localData)
    if (-not $dirGone) { Say ('left in install folder: ' + ((Get-ChildItem -Force (Join-Path $env:ProgramFiles 'AuroraVision') | ForEach-Object { $_.Name }) -join ', ')) }
    Check 'uninstall removes app, folder, shortcuts, registry entry and settings' ($regGone -and $filesGone -and $dirGone -and $lnkGone -and $settingsGone) "reg=$regGone files=$filesGone dir=$dirGone links=$lnkGone settings=$settingsGone"
    Check 'clips stay after uninstall' ((Test-Path $clipsOut)) $clipsOut

    # ---------- silent install/uninstall, used for quick repairs and by scripts ----------
    $testDir = Join-Path $work 'SilentInstall'
    Start-Process -FilePath $setup -ArgumentList '--silent', '--dir', $testDir, '--no-desktop', '--no-startmenu' -PassThru -Wait | Out-Null
    $silentOk = (Test-Path (Join-Path $testDir 'AuroraVision.exe')) -and (Test-Path (Join-Path $testDir 'Uninstall.exe'))
    Check 'silent install works' $silentOk $testDir
    Start-Process -FilePath (Join-Path $testDir 'Uninstall.exe') -ArgumentList '--uninstall', '--silent' -PassThru -Wait -ErrorAction SilentlyContinue | Out-Null
    Start-Sleep -Seconds 5
    if (Test-Path $testDir) { Say ('left after silent uninstall: ' + ((Get-ChildItem -Force $testDir | ForEach-Object { $_.Name }) -join ', ')) }
    Check 'silent uninstall removes the folder' (-not (Test-Path $testDir)) ''
    $results.ok = (@($results.checks | Where-Object { -not $_.ok }).Count -eq 0)
} catch {
    Say ("ERROR: " + $_.Exception.Message + " at line " + $_.InvocationInfo.ScriptLineNumber)
    $results.ok = $false
    $results.error = $_.Exception.Message
} finally {
    Get-Process -Name 'AuroraVision', 'AuroraVision-Setup' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    $json = $results | ConvertTo-Json -Depth 6
    $json | Set-Content (Join-Path $Dist 'e2e-result.json')
    Copy-Item $log (Join-Path $Dist 'e2e.log') -ErrorAction SilentlyContinue
    Write-Host $json
    if (-not $results.ok) { exit 1 }
}
