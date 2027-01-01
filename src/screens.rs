//! The monitors that can be recorded.

use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::{ERROR_SUCCESS, POINT};
use windows::Win32::Graphics::Dxgi::Common::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1, IDXGIOutput, IDXGIOutput6};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::*;
use windows::core::{Interface, PCWSTR};

pub struct Screen {
    /// The model and the port, which stay the same when the PC restarts or another monitor is plugged in.
    /// Windows has a longer id, but it is empty when the driver of the monitor has a problem.
    pub id: String,
    pub name: String,
    /// Its left top corner on the desktop.
    corner: POINT,
    pub hz: i32,
}

/// Every monitor that is on. Takes a few milliseconds, so not for every frame.
pub fn all() -> Vec<Screen> {
    let mut found = Vec::new();
    unsafe {
        let (mut paths, mut modes) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes) != ERROR_SUCCESS {
            return found;
        }
        let mut path = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
        let mut mode = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut paths, path.as_mut_ptr(), &mut modes, mode.as_mut_ptr(), None) != ERROR_SUCCESS {
            return found;
        }
        for p in &path[..paths as usize] {
            let Some(source) = mode.get(p.sourceInfo.Anonymous.modeInfoIdx as usize) else { continue };
            let corner = source.Anonymous.sourceMode.position;
            let mut names = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
            names.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                size: size_of_val(&names) as u32,
                adapterId: p.targetInfo.adapterId,
                id: p.targetInfo.id,
            };
            if DisplayConfigGetDeviceInfo(&mut names.header) != 0 {
                continue;
            }
            let text = |t: &[u16]| String::from_utf16_lossy(t.split(|c| *c == 0).next().unwrap());
            let rate = p.targetInfo.refreshRate;
            found.push(Screen {
                id: format!("{:04x}-{:04x}-{}", names.edidManufactureId, names.edidProductCodeId, p.targetInfo.id),
                name: text(&names.monitorFriendlyDeviceName),
                corner: POINT { x: corner.x, y: corner.y },
                hz: (rate.Numerator as f64 / rate.Denominator.max(1) as f64).round() as i32,
            });
        }
    }
    name_apart(&mut found);
    found
}

/// The screen of a laptop has no name, and two monitors can have the same one.
fn name_apart(screens: &mut [Screen]) {
    for s in screens.iter_mut().filter(|s| s.name.is_empty()) {
        s.name = "Built-in screen".into();
    }
    let names: Vec<_> = screens.iter().map(|s| s.name.clone()).collect();
    for (n, s) in screens.iter_mut().enumerate() {
        if names.iter().filter(|m| **m == names[n]).count() > 1 {
            s.name = format!("{} ({})", names[n], names[..=n].iter().filter(|m| **m == names[n]).count());
        }
    }
}

pub fn main() -> HMONITOR {
    unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) }
}

/// The refresh rate of a monitor.
pub fn rate(monitor: HMONITOR) -> i32 {
    unsafe {
        let mut about = MONITORINFOEXW::default();
        about.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
        let known = GetMonitorInfoW(monitor, &mut about.monitorInfo).as_bool()
            && EnumDisplaySettingsW(PCWSTR(about.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode).as_bool();
        if known { mode.dmDisplayFrequency as i32 } else { 60 }
    }
}

/// The monitor to record and its refresh rate: the wanted one, or the main one while that is not plugged in.
pub fn find(wanted: &str) -> (HMONITOR, i32) {
    if !wanted.is_empty()
        && let Some(s) = all().into_iter().find(|s| s.id == wanted)
    {
        return (unsafe { MonitorFromPoint(s.corner, MONITOR_DEFAULTTOPRIMARY) }, s.hz);
    }
    unsafe {
        let dc = GetDC(None);
        let hz = GetDeviceCaps(Some(dc), VREFRESH);
        ReleaseDC(None, dc);
        (main(), hz)
    }
}

/// The graphics card a monitor is connected to, how many cards come before it, and the connection.
pub fn card(monitor: HMONITOR) -> Option<(u32, IDXGIAdapter1, IDXGIOutput)> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let cards = (0..).map_while(|n| Some((n, factory.EnumAdapters1(n).ok()?)));
        cards.into_iter().find_map(|(n, card)| {
            let mut outputs = (0..).map_while(|m| card.EnumOutputs(m).ok());
            let output = outputs.find(|o| o.GetDesc().is_ok_and(|d| d.Monitor == monitor))?;
            Some((n, card, output))
        })
    }
}

/// Whether a monitor shows HDR now. Clips don't have it.
pub fn is_hdr(wanted: &str) -> bool {
    let output = card(find(wanted).0).and_then(|c| c.2.cast::<IDXGIOutput6>().ok());
    output.and_then(|o| unsafe { o.GetDesc1() }.ok()).is_some_and(|d| d.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020)
}

/// Makes the windows sharp on every monitor. Windows 10 before version 1703 only knows one scale for all of them.
pub fn be_sharp() {
    unsafe {
        if SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_err() {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
        }
    }
}

/// The scale of a monitor, where 96 is 100%.
pub fn dpi(monitor: HMONITOR) -> i32 {
    let (mut x, mut y) = (96, 96);
    let _ = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) };
    x as i32
}

/// How many pixels a monitor has.
pub fn size(wanted: &str) -> (u32, u32) {
    let mut about = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = unsafe { GetMonitorInfoW(find(wanted).0, &mut about) };
    let r = about.rcMonitor;
    ((r.right - r.left) as u32, (r.bottom - r.top) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unnamed_and_equal_monitors_can_be_told_apart() {
        let screen = |name: &str| Screen { id: String::new(), name: name.into(), corner: POINT::default(), hz: 60 };
        let mut screens = ["", "LG", "Dell", "LG"].map(screen);
        name_apart(&mut screens);
        assert_eq!(screens.map(|s| s.name), ["Built-in screen", "LG (1)", "Dell", "LG (2)"]);
    }

    /// Needs a monitor, which the PC that builds the releases may not have.
    #[test]
    #[ignore]
    fn finds_the_monitors_of_this_pc() {
        let start = std::time::Instant::now();
        let screens = all();
        println!("{:?}", start.elapsed());
        for s in &screens {
            println!("{} at {},{} {} Hz {}", s.name, s.corner.x, s.corner.y, s.hz, s.id);
        }
        assert!(screens.iter().all(|s| !s.id.is_empty()));
        assert!(screens.iter().any(|s| find(&s.id).0 == main()));
        assert_eq!(find("not plugged in").0, main());
    }
}
