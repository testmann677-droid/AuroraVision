//! Reporting a bug: opens GitHub's page for it with what this PC is filled in, and shows the log. Nothing is sent by the app.

use std::io::Read;
use std::path::PathBuf;
use std::sync::OnceLock;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};
use windows::core::{HSTRING, w};

const PAGE: &str = "https://github.com/testmann677-droid/AuroraVision/issues/new?body=";

pub fn log_file() -> PathBuf {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| {
        let file = crate::data_folder().join("log.txt");
        let mut start = Vec::new();
        let _ = std::fs::File::open(&file).and_then(|f| f.take(21).read_to_end(&mut start));
        // Another program in this folder may have one too, and long ones get cut.
        if is_own(&start) { file } else { crate::data_folder().join("aurora-log.txt") }
    })
    .clone()
}

/// Every line starts with a time and two spaces.
fn is_own(start: &[u8]) -> bool {
    start.is_empty() || start.len() == 21 && start[4] == b'-' && start[13] == b':' && start.ends_with(b"  ")
}

/// Opens the folder of the log, with the log selected.
pub fn show_log() {
    unsafe {
        let file = ILCreateFromPathW(&HSTRING::from(log_file().as_path()));
        if !file.is_null() {
            let _ = SHOpenFolderAndSelectItems(file, None, 0);
            ILFree(Some(file));
        }
    }
}

/// Shows the log too, ready to be dragged into the page that opens.
pub fn open_page() {
    show_log();
    // The log is not filled in, because it can have folder names in it and the page is public.
    let body = format!(
        "**What happened?**\n\n\n**What did you do just before?**\n\n\n**Log**\nDrag `{}` here. Its folder just opened. Have a look at it first, it can have folder names in it.\n\n\n**This PC**\nAurora Vision {}\nWindows build {}\n{}\n",
        log_file().file_name().unwrap_or_default().display(),
        crate::update::VERSION,
        windows_build(),
        graphics_cards().join(", "),
    );
    crate::open((PAGE.to_owned() + &encode(&body)).as_ref());
}

fn windows_build() -> String {
    let mut text = [0u16; 16];
    let mut size = size_of_val(&text) as u32;
    let key = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    let _ = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key, w!("CurrentBuildNumber"), RRF_RT_REG_SZ, None, Some(text.as_mut_ptr() as _), Some(&mut size)) };
    until_zero(&text)
}

fn graphics_cards() -> Vec<String> {
    let mut names = Vec::new();
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else { return names };
        let mut n = 0;
        while let Ok(card) = factory.EnumAdapters1(n) {
            if let Ok(about) = card.GetDesc1() {
                let name = until_zero(&about.Description);
                if about.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0 && !names.contains(&name) {
                    names.push(name);
                }
            }
            n += 1;
        }
    }
    names
}

fn until_zero(text: &[u16]) -> String {
    String::from_utf16_lossy(text.split(|c| *c == 0).next().unwrap_or_default())
}

/// Text as a part of an address.
fn encode(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_safe_in_an_address() {
        assert_eq!(encode("RTX 2060\n& é#"), "RTX%202060%0A%26%20%C3%A9%23");
    }

    #[test]
    fn knows_this_pc() {
        assert!(windows_build().parse::<u32>().unwrap() >= 10240);
        assert!(graphics_cards().iter().all(|name| !name.is_empty()));
    }
}
