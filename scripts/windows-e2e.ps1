# Runs Aurora Vision 1.1.0 on a real Windows desktop, like the GitHub windows-latest runner.
# It hides the desktop icons, the taskbar and other windows, puts up a clean wallpaper, starts the app,
# opens every page and every dropdown, opens the trim page with a real clip, saves a setting, opens the
# tray menu, shows the update card and notifications, installs with the setup (all wizard pages), runs the
# installed app and removes it again with the uninstall wizard. Every screen is saved as a full 1024x768
# shot, uncropped. Every result is written to dist\e2e-result.json. A failed check is a hard failure.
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
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int SystemParametersInfo(int action, int param, string text, int winIni);
    [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr hwnd, uint msg, IntPtr wparam, IntPtr lparam);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr wparam, IntPtr lparam);
    [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hwnd, int cmd);
    [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr hwnd, int x, int y, int w, int h, bool repaint);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr lparam);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string cls, string title);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "FindWindowW", ExactSpelling = true)] public static extern IntPtr FindWindowW(string cls, string title);
    public struct RECT { public int Left, Top, Right, Bottom; }
    public static void Move(IntPtr hwnd, int x, int y) {
        SendMessage(hwnd, 0x0200, IntPtr.Zero, new IntPtr((y << 16) | (x & 0xFFFF)));
    }
    // Posted, not sent: a click on a dropdown opens a menu with its own message loop, so a sent click would block.
    public static void PostClick(IntPtr hwnd, int x, int y) {
        IntPtr lp = new IntPtr((y << 16) | (x & 0xFFFF));
        PostMessage(hwnd, 0x0200, IntPtr.Zero, lp);
        System.Threading.Thread.Sleep(30);
        PostMessage(hwnd, 0x0201, new IntPtr(1), lp);
        System.Threading.Thread.Sleep(40);
        PostMessage(hwnd, 0x0202, IntPtr.Zero, lp);
    }
    public static void PostDrag(IntPtr hwnd, int x1, int y1, int x2, int y2) {
        IntPtr start = new IntPtr((y1 << 16) | (x1 & 0xFFFF));
        PostMessage(hwnd, 0x0200, IntPtr.Zero, start);
        System.Threading.Thread.Sleep(40);
        PostMessage(hwnd, 0x0201, new IntPtr(1), start);
        System.Threading.Thread.Sleep(80);
        for (int i = 1; i <= 8; i++) {
            int x = x1 + (x2 - x1) * i / 8;
            int y = y1 + (y2 - y1) * i / 8;
            PostMessage(hwnd, 0x0200, new IntPtr(1), new IntPtr((y << 16) | (x & 0xFFFF)));
            System.Threading.Thread.Sleep(30);
        }
        PostMessage(hwnd, 0x0202, IntPtr.Zero, new IntPtr((y2 << 16) | (x2 & 0xFFFF)));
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
    // Hides every other window: the runner's terminal and agent windows stay out of the shots.
    public static void HideOthers(string keep1, string keep2, string keep3) {
        EnumWindows((h, l) => {
            if (!IsWindowVisible(h)) return true;
            uint pid;
            GetWindowThreadProcessId(h, out pid);
            try {
                string n = Process.GetProcessById((int)pid).ProcessName;
                if (n != keep1 && n != keep2 && n != keep3 && n != "explorer") ShowWindow(h, 0);
            } catch {}
            return true;
        }, IntPtr.Zero);
    }
}
"@

$results = [ordered]@{ started = (Get-Date).ToString('s'); version = ''; checks = @(); screenshots = @(); notes = @() }
if (Test-Path $Shots) { Remove-Item -Recurse -Force $Shots -ErrorAction SilentlyContinue }
$shotsDir = New-Item -ItemType Directory -Force -Path $Shots
$work = Join-Path $env:TEMP ('aurora-e2e-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Force -Path $work | Out-Null
$log = Join-Path $work 'e2e.log'
$script:AppDpi = 96
$script:SetupDpi = 96
$script:WallpaperPath = Join-Path $work 'wallpaper.png'
function Say($text) {
    $line = "[{0}] {1}" -f (Get-Date -Format 'HH:mm:ss'), $text
    Write-Host $line
    Add-Content -Path $log -Value $line
    $results.notes += $line
    if ($results.notes.Count -gt 400) { $results.notes = @($results.notes | Select-Object -Last 400) }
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
function Wait-Window($class, $seconds = 8) {
    $end = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $end) {
        $h = [Native]::FindWindowW($class, [NullString]::Value)
        if ($h -ne [IntPtr]::Zero -and [Native]::IsWindowVisible($h)) { return $h }
        Start-Sleep -Milliseconds 60
    }
    return [IntPtr]::Zero
}
function Wait-Gone($class, $seconds = 6) {
    $end = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $end) {
        $h = [Native]::FindWindowW($class, [NullString]::Value)
        if ($h -eq [IntPtr]::Zero) { return $true }
        Start-Sleep -Milliseconds 60
    }
    return $false
}
function Wait-Tray($seconds = 6) {
    $end = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $end) {
        $h = [Native]::FindWindowW('Aurora Vision', [NullString]::Value)
        if ($h -ne [IntPtr]::Zero) { return $h }
        Start-Sleep -Milliseconds 80
    }
    return [IntPtr]::Zero
}
function Shot($name) {
    Start-Sleep -Milliseconds 350
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bmp = New-Object Drawing.Bitmap $b.Width, $b.Height
    $g = [Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($b.Location, [Drawing.Point]::Empty, $b.Size)
    $g.Dispose()
    $file = Join-Path $shotsDir ($name + '.png')
    $bmp.Save($file, [Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    $results.screenshots += $name
    Say "shot $name ($($b.Width)x$($b.Height)) $((Get-FileHash $file -Algorithm MD5).Hash.Substring(0, 8))"
}
function New-Captures($dir, $since) {
    @(Get-ChildItem -Recurse -File $dir -ErrorAction SilentlyContinue | Where-Object { $_.LastWriteTime -gt $since -and ($_.Extension -in '.mp4', '.png', '.m4a', '.wav') })
}
function Wait-Capture($dir, $since, $pattern, $seconds) {
    $end = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $end) {
        $hit = New-Captures $dir $since | Where-Object { $_.Name -match $pattern } | Select-Object -First 1
        if ($hit) { return $hit }
        Start-Sleep -Milliseconds 300
    }
    return $null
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
function MakeSampleShot($path, $label, $tone) {
    New-Item -ItemType Directory -Force -Path (Split-Path $path -Parent) | Out-Null
    $bmp = New-Object Drawing.Bitmap 960, 540
    $g = [Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'
    $rect = New-Object Drawing.Rectangle 0, 0, 960, 540
    $grad = New-Object Drawing.Drawing2D.LinearGradientBrush $rect, ([Drawing.Color]::FromArgb($tone, $tone, ($tone + 3))), ([Drawing.Color]::FromArgb(12, 12, 14)), 90.0
    $g.FillRectangle($grad, $rect); $grad.Dispose()
    $pen = New-Object Drawing.Pen ([Drawing.Color]::FromArgb(64, 230, 230, 236)), 2
    for ($i = 0; $i -lt 6; $i++) {
        $g.DrawArc($pen, 140 + $i * 30, 90 + $i * 18, 620, 380, 200, 120)
    }
    $pen.Dispose()
    $font = New-Object Drawing.Font('Segoe UI', [single]34, [Drawing.FontStyle]::Regular)
    $brush = New-Object Drawing.SolidBrush ([Drawing.Color]::FromArgb(210, 240, 240, 244))
    $g.DrawString($label, $font, $brush, [single]44, [single]430)
    $font.Dispose(); $brush.Dispose(); $g.Dispose()
    $bmp.Save($path, [Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
}
function MakeWallpaper($path) {
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bmp = New-Object Drawing.Bitmap $b.Width, $b.Height
    $g = [Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'
    $rect = New-Object Drawing.Rectangle 0, 0, $b.Width, $b.Height
    $grad = New-Object Drawing.Drawing2D.LinearGradientBrush $rect, ([Drawing.Color]::FromArgb(26, 26, 30)), ([Drawing.Color]::FromArgb(9, 9, 11)), 90.0
    $g.FillRectangle($grad, $rect); $grad.Dispose()
    # Faint contour waves, the same idea as the Aurora Vision glass background.
    for ($i = 0; $i -lt 12; $i++) {
        $alpha = 34 - [int]($i * 2.2)
        if ($alpha -lt 8) { $alpha = 8 }
        $pen = New-Object Drawing.Pen ([Drawing.Color]::FromArgb($alpha, 238, 238, 244)), ([single]1.1)
        $pts = New-Object System.Collections.Generic.List[Drawing.PointF]
        for ($k = 0; $k -le 72; $k++) {
            $u = $k / 72.0
            $x = $u * $b.Width
            $base = $b.Height * (0.10 + 0.80 * $i / 11.0)
            $y = $base + [Math]::Sin($u * 5.8 + $i * 0.62) * $b.Height * 0.045 + [Math]::Cos($u * 2.3 - $i * 0.75) * $b.Height * 0.022
            $pts.Add([Drawing.PointF]::new([single]$x, [single]$y))
        }
        $g.DrawCurve($pen, $pts.ToArray(), 0.5)
        $pen.Dispose()
    }
    # A soft lens-like ring in the top right corner.
    $ring = New-Object Drawing.Pen ([Drawing.Color]::FromArgb(26, 238, 238, 244)), ([single]28)
    $g.DrawEllipse($ring, [single]($b.Width * 0.72), [single](-$b.Height * 0.16), [single]($b.Height * 0.62), [single]($b.Height * 0.62))
    $ring.Dispose()
    $g.Dispose()
    $bmp.Save($path, [Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    [void][Native]::SystemParametersInfo(20, 0, $path, 3)
}
function Center-Settings($hwnd) {
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $r = [Native+RECT]::new()
    [void][Native]::GetWindowRect($hwnd, [ref]$r)
    $w = $r.Right - $r.Left
    $h = $r.Bottom - $r.Top
    $x = [int](($b.Width - $w) / 2)
    $y = [int](($b.Height - $h) / 2)
    [void][Native]::MoveWindow($hwnd, $x, $y, $w, $h, $true)
    $script:AppDpi = [int][math]::Round($w * 96.0 / 1000.0)
    Say "settings window $w x $h at $x,$y, scale $($script:AppDpi)/96"
}
function Scale-Setup($hwnd) {
    $r = [Native+RECT]::new()
    [void][Native]::GetWindowRect($hwnd, [ref]$r)
    $w = $r.Right - $r.Left
    $script:SetupDpi = [int][math]::Round($w * 96.0 / 640.0)
    Say "setup window $w x $($r.Bottom - $r.Top) at $($r.Left),$($r.Top), scale $($script:SetupDpi)/96"
}
function LC($lx, $ly) {
    return @([int][math]::Round($lx * $script:AppDpi / 96.0), [int][math]::Round($ly * $script:AppDpi / 96.0))
}
function ClickLogical($hwnd, $lx, $ly) {
    $p = LC $lx $ly
    [Native]::PostClick($hwnd, $p[0], $p[1])
    Start-Sleep -Milliseconds 120
}
function DragLogical($hwnd, $x1, $y1, $x2, $y2) {
    $a = LC $x1 $y1
    $b = LC $x2 $y2
    [Native]::PostDrag($hwnd, $a[0], $a[1], $b[0], $b[1])
    Start-Sleep -Milliseconds 120
}
function SetupClick($hwnd, $lx, $ly) {
    $x = [int][math]::Round($lx * $script:SetupDpi / 96.0)
    $y = [int][math]::Round($ly * $script:SetupDpi / 96.0)
    [Native]::PostClick($hwnd, $x, $y)
    Start-Sleep -Milliseconds 60
}
function SetupMove($hwnd, $lx, $ly) {
    $x = [int][math]::Round($lx * $script:SetupDpi / 96.0)
    $y = [int][math]::Round($ly * $script:SetupDpi / 96.0)
    [Native]::Move($hwnd, $x, $y)
}
function Shot-Menu($name, $hwnd, $lx, $ly) {
    ClickLogical $hwnd $lx $ly
    $menu = Wait-Window 'AuroraVisionMenu' 4
    if ($menu -eq [IntPtr]::Zero) {
        Check "dropdown $name opens" $false 'menu window not found'
        return
    }
    Start-Sleep -Milliseconds 420
    Shot $name
    Check "dropdown $name opens" $true ''
    [void][Native]::PostMessage($menu, 0x8000, [IntPtr]::Zero, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 320
}
function Close-Notification {
    $n = [Native]::FindWindowW('AuroraVisionNotification', [NullString]::Value)
    if ($n -ne [IntPtr]::Zero) {
        [void][Native]::PostMessage($n, 16, [IntPtr]::Zero, [IntPtr]::Zero)
        [void](Wait-Gone 'AuroraVisionNotification' 3)
    }
}
function ShotLogo($logoPath, $name) {
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $full = New-Object Drawing.Bitmap $b.Width, $b.Height
    $g = [Drawing.Graphics]::FromImage($full)
    $g.InterpolationMode = 'HighQualityBicubic'
    $wall = [Drawing.Image]::FromFile($script:WallpaperPath)
    $g.DrawImage($wall, 0, 0, $b.Width, $b.Height)
    $wall.Dispose()
    $logo = [Drawing.Image]::FromFile($logoPath)
    $size = [int]($b.Height * 0.54)
    $x = [int](($b.Width - $size) / 2)
    $y = [int](($b.Height - $size) / 2)
    $g.DrawImage($logo, $x, $y, $size, $size)
    $logo.Dispose()
    $g.Dispose()
    $preview = Join-Path $work 'logo-preview.png'
    $full.Save($preview, [Drawing.Imaging.ImageFormat]::Png)
    $full.Dispose()
    $form = New-Object System.Windows.Forms.Form
    $form.FormBorderStyle = 'None'
    $form.StartPosition = 'Manual'
    $form.Bounds = New-Object Drawing.Rectangle 0, 0, $b.Width, $b.Height
    $form.TopMost = $true
    $form.BackgroundImage = [Drawing.Image]::FromFile($preview)
    $form.BackgroundImageLayout = 'Stretch'
    $form.Show()
    $form.Activate()
    $form.Refresh()
    Start-Sleep -Milliseconds 700
    Shot $name
    $form.Close()
    $form.Dispose()
}

try {
    $root = Split-Path $PSScriptRoot -Parent
    $version = (Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
    $results.version = $version
    $installedExe = Join-Path $env:ProgramFiles 'AuroraVision\AuroraVision.exe'
    $localData = Join-Path $env:LOCALAPPDATA 'AuroraVision'
    $clipsOut = Join-Path $env:USERPROFILE 'Videos\AuroraVision'
    $deskLnk = Join-Path ([Environment]::GetFolderPath('Desktop')) 'Aurora Vision.lnk'
    $startLnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'Aurora Vision.lnk'

    Say "screen $([System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Width)x$([System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Height), ffmpeg: $([bool](Get-Command ffmpeg -ErrorAction SilentlyContinue))"
    MakeWallpaper $script:WallpaperPath
    Start-Sleep -Milliseconds 1200
    [Native]::HideOthers('AuroraVision', 'AuroraVision-Setup', 'Uninstall')
    [Native]::CleanDesktop()
    Start-Sleep -Milliseconds 700

    # ---------- portable copy with sample clips and screenshots ----------
    $portable = Join-Path $work 'AuroraVision'
    New-Item -ItemType Directory -Force -Path $portable | Out-Null
    Copy-Item (Join-Path $Dist 'AuroraVision.exe') $portable
    Copy-Item (Join-Path $root 'LICENSE') $portable
    $valorant = Join-Path $portable 'Recordings\VALORANT'
    $desk = Join-Path $portable 'Recordings\Desktop'
    $cs2 = Join-Path $portable 'Recordings\Counter-Strike 2'
    MakeSampleVideo (Join-Path $valorant 'VALORANT 2027-01-01 14-22-08.mp4')
    MakeSampleVideo (Join-Path $valorant 'VALORANT 2027-01-01 14-05-37.mp4') 6
    MakeSampleVideo (Join-Path $desk 'Desktop 2026-12-31 21-05-44.mp4') 5
    MakeSampleVideo (Join-Path $cs2 'Counter-Strike 2 2026-12-30 19-40-10.mp4') 6
    MakeSampleShot (Join-Path $desk 'Desktop 2026-12-31 21-06-10.png') 'Aurora shot 1' 34
    MakeSampleShot (Join-Path $valorant 'VALORANT 2027-01-01 14-23-19.png') 'Aurora shot 2' 28
    MakeSampleShot (Join-Path $desk 'Desktop 2026-12-31 21-07-02.png') 'Aurora shot 3' 40
    MakeSampleShot (Join-Path $cs2 'Counter-Strike 2 2026-12-30 19-41-00.png') 'Aurora shot 4' 24

    # The update card gets a made-up newer version. The app reads it only in this test.
    $updateJson = Join-Path $work 'update.json'
    @{
        tag_name = 'aurora-vision-v9.9.9-2027-01-01-0000'
        body = "- A cleaner Aurora glass settings window`n- New camera-lens logo and notifications`n- Faster clip trimming`n- Small layout fixes on small screens"
        assets = @(@{ name = 'AuroraVision.exe'; digest = ('sha256:' + ('0' * 64)) })
    } | ConvertTo-Json -Depth 5 | Set-Content -Path $updateJson -Encoding UTF8
    $env:AURORA_VISION_SHOW_IN_CAPTURE = '1'
    $env:AURORA_VISION_UPDATE_JSON = $updateJson

    Say 'starting portable Aurora Vision'
    $proc = Start-Process -FilePath (Join-Path $portable 'AuroraVision.exe') -WorkingDirectory $portable -PassThru
    $app = Wait-Window 'AuroraVisionSettings' 25
    Say "settings hwnd $app"
    Check 'portable app opens its window' ($app -ne [IntPtr]::Zero) "$app"
    if ($app -eq [IntPtr]::Zero) { throw 'The Aurora Vision window did not open' }
    [void][Native]::SetForegroundWindow($app)
    Start-Sleep -Milliseconds 500
    Center-Settings $app
    Start-Sleep -Milliseconds 900

    # Close the settings at once, so the update card appears on the clean desktop.
    ClickLogical $app 964 38
    Start-Sleep -Milliseconds 700
    Check 'settings window closes to the tray' (-not [Native]::IsWindow($app)) "alive=$([Native]::IsWindow($app))"
    Check 'app stays in the tray after the window closes' ((Get-Process -Id $proc.Id -ErrorAction SilentlyContinue) -ne $null) ''

    $popup = Wait-Window 'AuroraVisionNewVersion' 15
    if ($popup -ne [IntPtr]::Zero) {
        Start-Sleep -Milliseconds 1200
        Shot 'update-popup'
    }
    Check 'update popup opens for a newer version' ($popup -ne [IntPtr]::Zero) "$popup"
    if ($popup -ne [IntPtr]::Zero) {
        [void][Native]::PostMessage($popup, 16, [IntPtr]::Zero, [IntPtr]::Zero)
        [void](Wait-Gone 'AuroraVisionNewVersion' 4)
    }
    Start-Sleep -Milliseconds 700
    Close-Notification

    # The tray icon opens the settings again with a left click.
    $tray = Wait-Tray 6
    [void][Native]::PostMessage($tray, 0x8001, [IntPtr]::Zero, [IntPtr]514)
    $app = Wait-Window 'AuroraVisionSettings' 8
    if ($app -ne [IntPtr]::Zero) { [void][Native]::SetForegroundWindow($app) }
    Check 'tray left click opens the settings again' ($app -ne [IntPtr]::Zero) "$app"
    if ($app -eq [IntPtr]::Zero) { throw 'The settings window did not open from the tray' }
    Start-Sleep -Milliseconds 900
    Center-Settings $app

    # ---------- all seven pages ----------
    $pages = @(
        @('01-recording', 282, 800),
        @('02-clips', 351, 3000),
        @('03-screenshots', 431, 3000),
        @('04-audio', 514, 1000),
        @('05-hotkeys', 582, 800),
        @('06-settings', 663, 800),
        @('07-help', 733, 800)
    )
    foreach ($pg in $pages) {
        ClickLogical $app $pg[1] 38
        Start-Sleep -Milliseconds $pg[2]
        Shot $pg[0]
    }
    $pageHashes = @()
    foreach ($pg in $pages) { $pageHashes += (Get-FileHash (Join-Path $shotsDir ($pg[0] + '.png')) -Algorithm MD5).Hash }
    Check 'all seven pages switch and show different content' (($pageHashes | Select-Object -Unique).Count -eq 7) ''

    # ---------- every dropdown ----------
    ClickLogical $app 282 38
    Start-Sleep -Milliseconds 700
    Shot-Menu 'dropdown-01-storage' $app 790 220
    Shot-Menu 'dropdown-02-what-to-record' $app 790 304
    Shot-Menu 'dropdown-03-resolution' $app 790 352
    Shot-Menu 'dropdown-04-frame-rate' $app 790 400
    Shot-Menu 'dropdown-05-quality' $app 790 640

    ClickLogical $app 514 38
    Start-Sleep -Milliseconds 800
    Shot-Menu 'dropdown-06-pc-sound' $app 790 160
    Shot-Menu 'dropdown-07-pc-device' $app 790 208
    # The microphone lists can be picked only while recording the microphone.
    ClickLogical $app 926 520
    Start-Sleep -Milliseconds 500
    Shot-Menu 'dropdown-08-mic-device' $app 790 412
    Shot-Menu 'dropdown-09-mic-file' $app 790 568
    ClickLogical $app 926 520
    Start-Sleep -Milliseconds 500

    ClickLogical $app 663 38
    Start-Sleep -Milliseconds 800
    Shot-Menu 'dropdown-10-discord-format' $app 790 424

    ClickLogical $app 351 38
    Start-Sleep -Milliseconds 2800
    Shot-Menu 'dropdown-11-games-filter' $app 731 96

    # ---------- trim page with a real clip ----------
    ClickLogical $app 351 38
    Start-Sleep -Milliseconds 1600
    ClickLogical $app 178 324
    Start-Sleep -Milliseconds 3400
    Shot '08-trim'
    Check 'trim page opens for a real clip' ((Test-Path (Join-Path $shotsDir '08-trim.png')) -and ((Get-Item (Join-Path $shotsDir '08-trim.png')).Length -gt 20000)) ''
    # Drag the start of the clip to a quarter of its length.
    DragLogical $app 33 714 264 714
    Start-Sleep -Milliseconds 1100
    Shot '08b-trim-cut'
    # Back to the clips page.
    ClickLogical $app 814 759
    Start-Sleep -Milliseconds 900

    # ---------- settings save ----------
    ClickLogical $app 282 38
    Start-Sleep -Milliseconds 800
    $cfg = Join-Path $portable 'config.txt'
    ClickLogical $app 926 496
    Start-Sleep -Milliseconds 500
    ClickLogical $app 923 762
    Start-Sleep -Milliseconds 1500
    $tray = Wait-Tray 6
    $savedOff = (Test-Path $cfg) -and ((Get-Content $cfg -Raw) -match '(?m)^mouse = off')
    Check 'settings save writes the new value to config.txt' $savedOff $cfg
    ClickLogical $app 926 496
    Start-Sleep -Milliseconds 500
    ClickLogical $app 923 762
    Start-Sleep -Milliseconds 1500
    $tray = Wait-Tray 6
    $restored = (Test-Path $cfg) -and ((Get-Content $cfg -Raw) -match '(?m)^mouse = on')
    Check 'settings save again restores the value' $restored ''

    # ---------- close settings, tray menu ----------
    ClickLogical $app 964 38
    Start-Sleep -Milliseconds 900
    Check 'settings window closes to the tray after saving' (-not [Native]::IsWindow($app)) "alive=$([Native]::IsWindow($app))"
    Check 'app stays in the tray after the window closes' ((Get-Process -Id $proc.Id -ErrorAction SilentlyContinue) -ne $null) ''

    [void][Native]::SetCursorPos(512, 250)
    Start-Sleep -Milliseconds 200
    $tray = Wait-Tray 6
    [void][Native]::PostMessage($tray, 0x8001, [IntPtr]::Zero, [IntPtr]517)
    $menu = Wait-Window 'AuroraVisionMenu' 4
    if ($menu -ne [IntPtr]::Zero) {
        Start-Sleep -Milliseconds 500
        Shot 'tray-menu'
    }
    Check 'tray menu opens from a right click' ($menu -ne [IntPtr]::Zero) "$menu"
    if ($menu -ne [IntPtr]::Zero) {
        [void][Native]::PostMessage($menu, 0x8000, [IntPtr]::Zero, [IntPtr]::Zero)
        Start-Sleep -Milliseconds 350
    }

    # ---------- notifications ----------
    Close-Notification
    $tray = Wait-Tray 6
    $t0 = Get-Date
    [void][Native]::PostMessage($tray, 786, [IntPtr]10, [IntPtr]::Zero)
    $notif = Wait-Window 'AuroraVisionNotification' 8
    if ($notif -ne [IntPtr]::Zero) {
        Start-Sleep -Milliseconds 950
        Shot 'toast-01-screenshot-saved'
    }
    $shotSaved = [bool](New-Captures (Join-Path $portable 'Recordings') $t0 | Where-Object { $_.Extension -eq '.png' } | Select-Object -First 1)
    Check 'screenshot hotkey shows a notification and saves a PNG' (($notif -ne [IntPtr]::Zero) -and $shotSaved) ''
    Close-Notification
    Start-Sleep -Milliseconds 500

    $tray = Wait-Tray 6
    $t1 = Get-Date
    [void][Native]::PostMessage($tray, 786, [IntPtr]2, [IntPtr]::Zero)
    $notif = Wait-Window 'AuroraVisionNotification' 8
    if ($notif -ne [IntPtr]::Zero) {
        Start-Sleep -Milliseconds 700
        Shot 'toast-02-recording-started'
    }
    Check 'recording hotkey shows a notification' ($notif -ne [IntPtr]::Zero) ''
    Close-Notification
    Start-Sleep -Milliseconds 2600
    [void][Native]::PostMessage($tray, 786, [IntPtr]2, [IntPtr]::Zero)
    $recording = Wait-Capture (Join-Path $portable 'Recordings') $t1 'recording' 18
    Check 'recording hotkey starts and saves a recording' ($null -ne $recording) ''
    Close-Notification
    Start-Sleep -Milliseconds 800

    $tray = Wait-Tray 6
    $t2 = Get-Date
    [void][Native]::PostMessage($tray, 786, [IntPtr]1, [IntPtr]::Zero)
    $replay = Wait-Capture (Join-Path $portable 'Recordings') $t2 'Replay' 22
    $notif = Wait-Window 'AuroraVisionNotification' 8
    if ($notif -ne [IntPtr]::Zero) {
        Start-Sleep -Milliseconds 750
        Shot 'toast-03-replay-saved'
    }
    Check 'replay hotkey shows a notification and saves a replay' (($null -ne $replay) -and ($notif -ne [IntPtr]::Zero)) ''
    Close-Notification

    Say ('portable log.txt: ' + (Read-Text (Join-Path $portable 'log.txt') 10))
    Get-Process -Name 'AuroraVision' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 900
    $env:AURORA_VISION_UPDATE_JSON = $null
    Remove-Item Env:AURORA_VISION_UPDATE_JSON -ErrorAction SilentlyContinue

    # ---------- the camera-lens logo on the wallpaper ----------
    [Native]::HideOthers('AuroraVision', 'AuroraVision-Setup', 'Uninstall')
    [Native]::CleanDesktop()
    Start-Sleep -Milliseconds 400
    ShotLogo (Join-Path $root 'icon\logo.png') '00-camera-lens-logo'

    # ---------- installer: welcome, hover, installing, done ----------
    $setup = Join-Path $Dist 'AuroraVision-Setup.exe'
    Say 'starting Aurora Vision Setup'
    $ip = Start-Process -FilePath $setup -PassThru
    $inst = Wait-Window 'AuroraVisionSetup' 20
    Say "setup hwnd $inst"
    Check 'setup opens its window' ($inst -ne [IntPtr]::Zero) "$inst"
    if ($inst -eq [IntPtr]::Zero) { throw 'The setup window did not open' }
    [void][Native]::SetForegroundWindow($inst)
    Start-Sleep -Milliseconds 1000
    Scale-Setup $inst
    Shot 'installer-01-welcome'
    SetupMove $inst 545 404
    Start-Sleep -Milliseconds 450
    Shot 'installer-02-welcome-hover'
    SetupClick $inst 545 404
    Start-Sleep -Milliseconds 140
    Shot 'installer-03-installing'
    Start-Sleep -Milliseconds 4500
    Shot 'installer-04-done'
    $installedOk = (Test-Path $installedExe) -and (Test-Path (Join-Path $env:ProgramFiles 'AuroraVision\installed.txt')) -and (Test-Path (Join-Path $env:ProgramFiles 'AuroraVision\Uninstall.exe'))
    Check 'installer puts the app, marker and uninstaller in Program Files' $installedOk (Join-Path $env:ProgramFiles 'AuroraVision')
    $reg = Get-ItemProperty 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\AuroraVision' -ErrorAction SilentlyContinue
    Check 'uninstall entry exists' ($null -ne $reg -and $reg.DisplayName -eq 'Aurora Vision' -and $reg.Publisher -eq 'Aurora Technologies') ''
    Check 'desktop and Start Menu shortcuts exist' ((Test-Path $deskLnk) -and (Test-Path $startLnk)) ''

    # Finish launches the installed app.
    SetupClick $inst 545 404
    Start-Sleep -Seconds 3
    $running = Get-Process -Name 'AuroraVision' -ErrorAction SilentlyContinue
    Check 'installed app runs after setup' ($null -ne $running) ''
    Start-Sleep -Seconds 2
    $cfgInstalled = Join-Path $localData 'config.txt'
    Check 'installed app writes settings to LOCALAPPDATA' (Test-Path $cfgInstalled) $cfgInstalled
    if (Test-Path $cfgInstalled) {
        $outLine = ((Get-Content $cfgInstalled | Where-Object { $_ -match '^output_folder' }) -join ' ')
        Say "config output: $outLine"
        Check 'installed app saves clips to Videos\AuroraVision' ($outLine -like '*Videos\AuroraVision*') ''
    }
    Get-Process -Name 'AuroraVision' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 900

    # ---------- uninstall wizard: remove, removing, removed ----------
    New-Item -ItemType Directory -Force -Path $clipsOut | Out-Null
    Copy-Item (Join-Path $desk 'Desktop 2026-12-31 21-05-44.mp4') (Join-Path $clipsOut 'Desktop 2027-01-01 17-50-00.mp4') -ErrorAction SilentlyContinue
    $uninst = Join-Path $env:ProgramFiles 'AuroraVision\Uninstall.exe'
    Say 'starting Aurora Vision uninstaller'
    Start-Process -FilePath $uninst -ArgumentList '--uninstall' | Out-Null
    $inst2 = Wait-Window 'AuroraVisionSetup' 20
    Check 'uninstall wizard opens its window' ($inst2 -ne [IntPtr]::Zero) "$inst2"
    if ($inst2 -ne [IntPtr]::Zero) {
        [void][Native]::SetForegroundWindow($inst2)
        Start-Sleep -Milliseconds 1000
        Scale-Setup $inst2
        Shot 'installer-05-remove-welcome'
        SetupClick $inst2 545 404
        Start-Sleep -Milliseconds 150
        Shot 'installer-06-removing'
        Start-Sleep -Milliseconds 4500
        Shot 'installer-07-removed'
        SetupClick $inst2 545 404
        Start-Sleep -Milliseconds 800
        [void](Wait-Gone 'AuroraVisionSetup' 5)
    }
    Start-Sleep -Seconds 4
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
    Get-Process -Name 'AuroraVision', 'AuroraVision-Setup', 'Uninstall' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Remove-Item Env:AURORA_VISION_UPDATE_JSON -ErrorAction SilentlyContinue
    $results.finished = (Get-Date).ToString('s')
    $json = $results | ConvertTo-Json -Depth 6
    New-Item -ItemType Directory -Force -Path $Dist | Out-Null
    $json | Set-Content (Join-Path $Dist 'e2e-result.json')
    Copy-Item $log (Join-Path $Dist 'e2e.log') -ErrorAction SilentlyContinue
    Write-Host $json
    if (-not $results.ok) { exit 1 }
}
