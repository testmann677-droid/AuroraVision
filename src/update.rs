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

fn sha256(data: &[u8]) -> [u8; 32] {
    let mut hash = [0; 32];
    let _ = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut hash) };
    hash
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Where the new version is kept until it takes the place of the old one.
fn downloaded() -> PathBuf {
    crate::data_folder().join("AuroraVision.new.exe")
}

fn old_of(app: &Path) -> PathBuf {
    let name = app.file_name().and_then(|n| n.to_str()).unwrap_or("AuroraVision.exe");
    app.with_file_name(format!("{name}.old"))
}

/// Downloads the new app into the data folder, and keeps it only if it is exactly the file on GitHub.
pub fn fetch(release: &Release) -> Result<(), String> {
    let data = download(&format!("{DOWNLOADS}/{}/{FILE}", release.tag))?;
    if hex(&sha256(&data)) != release.sha256 {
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
    let placed = std::fs::rename(app, &old)?;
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
        .map_or_else(|| "C:\\Windows".into(), PathBuf::from)
        .join("System32\\WindowsPowerShell\\v1.0\\powershell.exe");
    let status = Command::new(powershell)
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-Command"])
        .arg(script)
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        let _ = std::fs::rename(&old_of(app), app);
        Err("Windows did not allow the update. Get the new version from the GitHub page.".into())
    }
}

/// Puts the new version in place of this app. Asks for admin permission only when the folder needs it.
pub fn install() -> Result<(), String> {
    let app = crate::own_path().map_err(|e| e.to_string())?;
    let new = downloaded();
    if !new.exists() {
        return Err("The new version is not downloaded.".into());
    }
    if std::fs::rename(&app, old_of(&app)).is_ok() {
        let placed = std::fs::rename(&new, &app).or_else(|_| std::fs::copy(&new, &app).and_then(|_| std::fs::remove_file(&new)));
        if placed.is_ok() {
            return Ok(());
        }
        let _ = std::fs::rename(old_of(&app), &app);
    }
    install_elevated(&app)
}

/// Removes the old app and a download that never took its place.
pub fn clean_up() {
    let _ = std::fs::remove_file(downloaded());
    if let Ok(app) = crate::own_path() {
        let _ = std::fs::remove_file(old_of(&app));
    }
}

/// If an update broke something, put the old app back and remove the new one.
pub fn undo() {
    if let Ok(app) = crate::own_path() {
        let old = old_of(&app);
        if old.exists() {
            let _ = std::fs::remove_file(&app);
            let _ = std::fs::rename(&old, &app);
        }
    }
    let _ = std::fs::remove_file(downloaded());
}
