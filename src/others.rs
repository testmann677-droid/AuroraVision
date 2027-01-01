//! Other recorders that run at the same time: finds them, and closes them when the user clicks.

use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, w};

/// Their names, and their programs in lowercase. Outplayed is a part of Overwolf.
const RECORDERS: [(&str, &[&str]); 3] = [
    ("Medal", &["medal.exe", "medalencoder.exe"]),
    ("OBS", &["obs64.exe", "obs32.exe"]),
    ("Overwolf", &["overwolf.exe", "overwolfbrowser.exe", "overwolfhelper.exe", "overwolfhelper64.exe"]),
];

/// What the settings show, the most useful first.
#[derive(Clone, PartialEq, Debug, Default)]
pub enum Others {
    #[default]
    Nobody,
    /// Apps that can be closed.
    Apps(Vec<&'static str>),
    /// Windows records in the background. That is a setting of Windows.
    Xbox,
    /// Always runs with the NVIDIA app, and does not tell whether it records.
    Nvidia,
}

pub fn look() -> Others {
    let running = programs();
    let is_running = |file: &str| running.iter().any(|(_, name)| name == file);
    let apps: Vec<_> = RECORDERS.iter().filter(|(_, files)| files.iter().any(|f| is_running(f))).map(|r| r.0).collect();
    if !apps.is_empty() {
        Others::Apps(apps)
    } else if xbox_records() {
        Others::Xbox
    } else if is_running("nvidia overlay.exe") {
        Others::Nvidia
    } else {
        Others::Nobody
    }
}

/// Asks the apps to close, like the X of their window does. Some only hide then.
pub fn close(apps: &[&str]) {
    let mut ids = processes(apps);
    unsafe {
        let _ = EnumWindows(Some(close_window), LPARAM(&mut ids as *mut Vec<u32> as isize));
    }
}

unsafe extern "system" fn close_window(window: HWND, ids: LPARAM) -> BOOL {
    unsafe {
        let ids = &*(ids.0 as *const Vec<u32>);
        let mut id = 0;
        GetWindowThreadProcessId(window, Some(&mut id));
        if ids.contains(&id) && IsWindowVisible(window).as_bool() {
            let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    true.into()
}

/// Ends the apps without asking them. What they are recording can break.
pub fn end(apps: &[&str]) {
    for id in processes(apps) {
        unsafe {
            if let Ok(process) = OpenProcess(PROCESS_TERMINATE, false, id) {
                let _ = TerminateProcess(process, 1);
                let _ = CloseHandle(process);
            }
        }
    }
}

fn processes(apps: &[&str]) -> Vec<u32> {
    let files: Vec<_> = RECORDERS.iter().filter(|r| apps.contains(&r.0)).flat_map(|r| r.1).collect();
    programs().into_iter().filter(|(_, name)| files.iter().any(|f| *f == name)).map(|p| p.0).collect()
}

/// Every running program: its id and its file name in lowercase.
fn programs() -> Vec<(u32, String)> {
    let mut all = Vec::new();
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return all };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list, &mut entry).is_ok();
        while more {
            let name = entry.szExeFile.split(|c| *c == 0).next().unwrap_or_default();
            all.push((entry.th32ProcessID, String::from_utf16_lossy(name).to_lowercase()));
            more = Process32NextW(list, &mut entry).is_ok();
        }
        let _ = CloseHandle(list);
    }
    all
}

/// "Record what happened" in the gaming settings of Windows.
fn xbox_records() -> bool {
    let (mut on, mut size) = (0u32, 4u32);
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\GameDVR");
    let _ = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, w!("HistoricalCaptureEnabled"), RRF_RT_REG_DWORD, None, Some(&mut on as *mut _ as _), Some(&mut size)) };
    on == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_programs_of_the_chosen_apps_are_closed() {
        let me = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().to_lowercase();
        assert!(programs().contains(&(std::process::id(), me)));
        assert!(processes(&[]).is_empty());
        assert!(processes(&["Aurora Vision", "explorer.exe"]).is_empty(), "only names on the list count");
        assert!(RECORDERS.iter().flat_map(|r| r.1).all(|f| *f == f.to_lowercase() && f.ends_with(".exe")));
    }
}
