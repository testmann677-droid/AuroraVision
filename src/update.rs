//! Looks on GitHub for a newer Aurora Vision and puts it in the place of this one. It looks at every start and once a day, and replaces it only when the user clicks.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
use windows::Win32::System::Threading::{CREATE_NO_WINDOW, GetExitCodeProcess, WaitForSingleObject};
use windows::Win32::UI::Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::{HSTRING, PCWSTR, w};

const LATEST: &str = "https://api.github.com/repos/testmann677-droid/AuroraVision/releases/latest";
const DOWNLOADS: &str = "https://github.com/testmann677-droid/AuroraVision/releases/download";
/// The app itself in a release, next to the zip for people who do not have it yet.
const FILE: &str = "AuroraVision.exe";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A version on GitHub that is newer than this one.
#[derive(Clone, PartialEq, Debug)]
pub struct Release {
    pub version: String,
    /// The tag of the release, like aurora-vision-v1.0.0-2027-01-01-1800.
    tag: String,
    /// What is new, one line each.
    pub changes: Vec<String>,
    sha256: String,
}

/// The version in a release tag. New releases are tagged aurora-vision-v1.2.3-2027-01-01-1800, older ones v1.2.3.
fn version_of(tag: &str) -> Option<&str> {
    let raw = match tag.strip_prefix("aurora-vision-v") {
        Some(rest) => rest.split('-').next()?,
        None => tag.strip_prefix('v')?,
    };
    numbers(raw)?;
    let tag_ok = tag.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    tag_ok.then_some(raw)
}

/// Windows' own curl does the downloading, so no network code is loaded while playing.
fn download(address: &str) -> Result<Vec<u8>, String> {
    let windows = std::env::var_os("SystemRoot").map_or_else(|| "C:\\Windows".into(), PathBuf::from);
    let result = Command::new(windows.join("System32\\curl.exe"))
        .args(["--fail", "--silent", "--show-error", "--location", "--proto", "=https", "--user-agent", "Aurora Vision"])
        .args(["--connect-timeout", "10", "--max-time", "120", "--max-filesize", "50000000", address])
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
        .map_err(|e| e.to_string())?;
    if result.status.success() { Ok(result.stdout) } else { Err(String::from_utf8_lossy(&result.stderr).trim().into()) }
}

/// The first text with this name. Quotes inside of texts have a backslash, so they are never taken for a name.
fn field<'a>(json: &'a str, name: &str) -> Option<&'a str> {
    let after = &json[json.find(&format!("\"{name}\""))? + name.len() + 2..];
    after.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?.split('"').next()
}

/// The whole text with this name, with its quotes and line ends as they were written.
fn long_field(json: &str, name: &str) -> Option<String> {
    let after = &json[json.find(&format!("\"{name}\""))? + name.len() + 2..];
    let mut rest = after.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?.chars();
    let mut text = String::new();
    loop {
        match rest.next()? {
            '"' => return Some(text),
            '\\' => match rest.next()? {
                'n' => text.push('\n'),
                'r' | 't' | 'b' | 'f' => text.push(' '),
                'u' => {
                    let code: String = rest.by_ref().take(4).collect();
                    // Emoji take two of these, and are left out.
                    text.extend(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32));
                }
                c => text.push(c),
            },
            c => text.push(c),
        }
    }
}

/// The list in the text of a release, without the signs for bold and code. Short, so it fits on a small screen.
fn changes(text: &str) -> Vec<String> {
    let items = text.lines().filter_map(|l| l.trim().strip_prefix("- ").or(l.trim().strip_prefix("* ")));
    items.take(6).map(|i| i.replace("**", "").replace(['`', '*'], "").trim().chars().filter(|c| !c.is_control()).take(160).collect()).collect()
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let parts: Option<Vec<u32>> = version.split('.').map(|n| n.parse().ok()).collect();
    parts?.try_into().ok()
}

/// Reads GitHub's answer. None when `current` is the newest.
fn read(json: &str, current: &str) -> Result<Option<Release>, String> {
    let tag = field(json, "tag_name").ok_or("GitHub named no version")?;
    let version = version_of(tag).ok_or("GitHub named a strange version")?;
    if numbers(version).ok_or("GitHub named a strange version")? <= numbers(current).unwrap_or_default() {
        return Ok(None);
    }
    let file = json.split("\"name\"").find(|f| f.trim_start_matches([':', ' ']).starts_with(&format!("\"{FILE}\"")));
    let sha256 = file.and_then(|f| field(f, "digest")).and_then(|d| d.strip_prefix("sha256:"));
    let sha256 = sha256.ok_or_else(|| format!("{version} has no {FILE}"))?.to_lowercase();
    let changes = changes(&long_field(json, "body").unwrap_or_default());
    Ok(Some(Release { version: version.into(), tag: tag.into(), changes, sha256 }))
}

/// Changed every time Aurora Vision has looked for a new version by itself.
fn last_look() -> PathBuf {
    crate::data_folder().join("update.txt")
}

fn is_old(file: &Path) -> bool {
    let age = std::fs::metadata(file).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    age.is_none_or(|a| a.as_secs() >= 24 * 60 * 60)
}

/// Whether the last look was a day ago.
pub fn is_due() -> bool {
    is_old(&last_look())
}

pub fn looked() {
    let _ = std::fs::write(last_look(), "Aurora Vision last looked for a new version when this file was changed.\r\n");
}

pub fn look() -> Result<Option<Release>, String> {
    // Desktop tests on a runner give their own answer, so the update window can be seen without a newer release.
    if let Some(file) = std::env::var_os("AURORA_VISION_UPDATE_JSON") {
        let json = std::fs::read_to_string(file).map_err(|e| format!("Update JSON: {e}"))?;
        return read(&json, VERSION);
    }
    read(&String::from_utf8_lossy(&download(LATEST)?), VERSION)
}

fn sha256(data: &[u8]) -> String {
    let mut hash = [0; 32];
    let _ = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut hash) };
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

/// The new app waits here after it is downloaded. The data folder is always writable, also for the installed app.
fn downloaded() -> PathBuf {
    crate::data_folder().join("AuroraVision.new.exe")
}

/// Where this app goes while the new one takes its place.
fn old_of(app: &Path) -> PathBuf {
    app.with_extension("old.exe")
}

/// Downloads the new app into the data folder, and keeps it only if it is exactly the file on GitHub.
pub fn fetch(release: &Release) -> Result<(), String> {
    let data = download(&format!("{DOWNLOADS}/{}/{FILE}", release.tag))?;
    if sha256(&data) != release.sha256 {
        return Err("The download is damaged".into());
    }
    let new = downloaded();
    if let Some(parent) = new.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&new, data).map_err(|e| e.to_string())
}

/// Windows lets a running app be renamed, but not overwritten.
fn swap(app: &Path, new: &Path) -> std::io::Result<()> {
    let old = old_of(app);
    std::fs::rename(app, &old)?;
    let placed = std::fs::rename(new, app).or_else(|_| std::fs::copy(new, app).and_then(|_| std::fs::remove_file(new)));
    if let Err(e) = placed {
        let _ = std::fs::rename(&old, app);
        return Err(e);
    }
    Ok(())
}

/// Asks Windows for admin permission and replaces the app from there. Program Files is not writable for the
/// running app, so an elevated PowerShell swaps the exe: the running one gets the old name, the new one its place.
fn install_elevated(app: &Path) -> Result<(), String> {
    let new = downloaded();
    let quote = |p: &Path| p.display().to_string().replace('\'', "''");
    let (app_text, new_text, old_text) = (quote(app), quote(&new), quote(&old_of(app)));
    let script = format!(
        "$ErrorActionPreference='Stop'; Move-Item -LiteralPath '{app_text}' -Destination '{old_text}' -Force; try {{ Copy-Item -LiteralPath '{new_text}' -Destination '{app_text}' -Force; Remove-Item -LiteralPath '{new_text}' -Force }} catch {{ Move-Item -LiteralPath '{old_text}' -Destination '{app_text}' -Force; throw }}"
    );
    let powershell = std::env::var_os("SystemRoot")
        .map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from)
        .join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
    let file = HSTRING::from(powershell.to_string_lossy().as_ref());
    let params = HSTRING::from(format!("-NoProfile -NonInteractive -ExecutionPolicy Bypass -WindowStyle Hidden -Command \"{script}\""));
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI;
    info.lpVerb = w!("runas");
    info.lpFile = PCWSTR(file.as_ptr());
    info.lpParameters = PCWSTR(params.as_ptr());
    info.nShow = SW_HIDE.0;
    unsafe { ShellExecuteExW(&mut info) }.map_err(|_| "The update needs administrator permission.".to_string())?;
    if info.hProcess.is_invalid() {
        return Err("The update did not start.".into());
    }
    let mut code = 1u32;
    let finished = unsafe {
        let wait = WaitForSingleObject(info.hProcess, 120_000);
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        wait == WAIT_OBJECT_0
    };
    if !finished {
        return Err("The update took too long.".into());
    }
    if code == 0 { Ok(()) } else { Err("Could not replace AuroraVision.exe. Try again, or run the installer.".into()) }
}

/// Puts the fetched app in the place of this one. It is used from the next start on.
pub fn install() -> Result<(), String> {
    let app = crate::own_path().map_err(|e| e.to_string())?;
    let new = downloaded();
    if !new.exists() {
        return Err("The update is not downloaded yet.".into());
    }
    if app.parent() == Some(crate::data_folder().as_path()) {
        swap(&app, &new).map_err(|e| e.to_string())
    } else {
        install_elevated(&app)
    }
}

/// Goes back to this app, for when the new one does not start.
pub fn undo() {
    if let Ok(app) = crate::own_path() {
        let _ = std::fs::rename(old_of(&app), &app);
    }
}

/// Deletes the version before this one, which may take a moment to end.
pub fn clean_up() {
    let Ok(app) = crate::own_path() else { return };
    let old = old_of(&app);
    for _ in 0..60 {
        if !old.exists() || std::fs::remove_file(&old).is_ok() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// If this fails, run icon/make.ps1.
    #[test]
    fn the_file_details_have_this_version() {
        let version: Vec<u8> = format!("ProductVersion\0{VERSION}\0").encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(include_bytes!("../icon/app.res").windows(version.len()).any(|w| w == version));
    }

    #[test]
    fn only_a_newer_release_with_the_app_counts() {
        let json = |tag: &str| {
            format!(
                r#"{{"tag_name": "{tag}","name":"Aurora Vision","assets":[{{"name":"AuroraVision-1.zip","digest":"sha256:aa"}},
                {{"name": "AuroraVision.exe","uploader":{{"login":"x"}},"digest":"sha256:BB"}}],"body":"\"tag_name\":\"v9.9.9\""}}"#
            )
        };
        let found = Ok(Some(Release { version: "1.10.0".into(), tag: "aurora-vision-v1.10.0-2027-01-01-1800".into(), changes: Vec::new(), sha256: "bb".into() }));
        assert_eq!(read(&json("aurora-vision-v1.10.0-2027-01-01-1800"), "1.9.3"), found);
        assert_eq!(read(&json("v1.10.0"), "1.9.3"), Ok(Some(Release { version: "1.10.0".into(), tag: "v1.10.0".into(), changes: Vec::new(), sha256: "bb".into() })));
        assert_eq!(read(&json("aurora-vision-v1.10.0-2027-01-01-1800"), "1.10.0"), Ok(None));
        assert_eq!(read(&json("v1.10.0"), "2.0.0"), Ok(None));
        for tag in ["1.10.0", "v1.10", "v1/../x", ""] {
            assert!(read(&json(tag), "1.0.0").is_err(), "{tag}");
        }
        assert!(read(&json("v2.0.0").replace("AuroraVision.exe", "other"), "1.0.0").is_err());
        assert!(read("Not found", "1.0.0").is_err());
    }

    #[test]
    fn reads_what_changed() {
        let json = r#"{"tag_name":"v2.0.0","assets":[],"body":"**New**\r\n\r\n- **Update \"button\"**: go to *App*, `x`\r\n* Caf\u00e9 \ud83d\ude00\r\n\r\nNew here? - no"}"#;
        assert_eq!(changes(&long_field(json, "body").unwrap()), ["Update \"button\": go to App, x", "Café"]);
        assert_eq!(long_field(r#"{"body":null}"#, "body"), None);
        assert_eq!(long_field(r#"{"body":"cut of"#, "body"), None);
        let long = format!("- {}\n", "é".repeat(500)).repeat(20);
        assert!(changes(&long).len() == 6 && changes(&long)[0].chars().count() == 160);
    }

    #[test]
    fn looks_once_a_day() {
        let file = std::env::temp_dir().join(format!("aurora look {}.txt", std::process::id()));
        assert!(is_old(&file), "never looked");
        std::fs::write(&file, "").unwrap();
        assert!(!is_old(&file));
        let day_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(24 * 60 * 60 + 1);
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(day_ago).unwrap();
        assert!(is_old(&file));
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn sha256_is_right() {
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn the_old_app_stays_when_the_new_one_is_missing() {
        let folder = std::env::temp_dir().join(format!("aurora update {}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let app = folder.join("AuroraVision.exe");
        let new = folder.join("AuroraVision.new.exe");
        std::fs::write(&app, "1").unwrap();
        assert!(swap(&app, &new).is_err());
        assert_eq!(std::fs::read(&app).unwrap(), b"1");
        std::fs::write(&new, "2").unwrap();
        swap(&app, &new).unwrap();
        assert_eq!(std::fs::read(&app).unwrap(), b"2");
        assert_eq!(std::fs::read(folder.join("AuroraVision.old.exe")).unwrap(), b"1");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
