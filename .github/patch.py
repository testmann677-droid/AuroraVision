import pathlib

p = pathlib.Path('installer/src/main.rs')
s = p.read_text()
old = '                let cmd = format!("/c ping 127.0.0.1 -n 2 > nul & del /f /q \\"{path}\\"");\n                let _ = hidden(Command::new("cmd").args(["/c", &cmd]));\n'
new = ('                let folder = exe.parent().map(|p| p.display().to_string()).unwrap_or_default();\n'
       '                let cmd = format!("ping 127.0.0.1 -n 2 > nul & del /f /q \\"{path}\\" & rmdir \\"{folder}\\"");\n'
       '                let _ = Command::new("cmd").args(["/c", &cmd]).spawn();\n')
assert old in s, 'cmd anchor'
s = s.replace(old, new)
old2 = '                            let finished = advance(&mut a);\n                            if finished {\n                                a.progress = 1.0;\n                            }\n'
new2 = '                            let finished = advance(&mut a);\n                            if finished {\n                                a.progress = 1.0;\n                                a.page = if a.uninstall { Page::Removed } else { Page::Done };\n                            }\n'
assert old2 in s, 'timer anchor'
s = s.replace(old2, new2)
p.write_text(s)

w = pathlib.Path('scripts/windows-e2e.ps1')
t = w.read_text()
old3 = '    [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr hwnd);\n'
new3 = old3 + '    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls, string title);\n'
assert old3 in t, 'iswindow anchor'
t = t.replace(old3, new3)
old4 = '    $app = $win.MainWindowHandle\n'
new4 = ('    $app = [IntPtr]::Zero\n'
        '    for ($i = 0; $i -lt 60 -and $app -eq [IntPtr]::Zero; $i++) {\n'
        "        $app = [Native]::FindWindowW('AuroraVisionSettings', $null)\n"
        '        if ($app -eq [IntPtr]::Zero) { Start-Sleep -Milliseconds 250 }\n'
        '    }\n')
assert old4 in t, 'app anchor'
t = t.replace(old4, new4)
old5 = '    $inst = $iwin.MainWindowHandle\n'
new5 = ('    $inst = [IntPtr]::Zero\n'
        '    for ($i = 0; $i -lt 60 -and $inst -eq [IntPtr]::Zero; $i++) {\n'
        "        $inst = [Native]::FindWindowW('AuroraVisionSetup', $null)\n"
        '        if ($inst -eq [IntPtr]::Zero) { Start-Sleep -Milliseconds 250 }\n'
        '    }\n')
assert old5 in t, 'inst anchor'
t = t.replace(old5, new5)
w.write_text(t)
print('patch ok')
