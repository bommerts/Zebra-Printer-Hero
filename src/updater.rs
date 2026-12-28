use std::env;
use std::fs;
use std::path::{Path, PathBuf};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/bommerts/Zebra-Printer-Hero/releases/latest";
const MAX_INSTALLER_BYTES: usize = 64 * 1024 * 1024; // 64 MB safety cap

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub asset_name: String,
    pub download_url: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SemVer {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

pub fn parse_semver(raw: &str) -> Option<SemVer> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    Some(SemVer {
        major,
        minor,
        patch,
    })
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (parse_semver(current), parse_semver(candidate)) {
        (Some(cur), Some(cand)) => cand > cur,
        _ => false,
    }
}

/// Checks GitHub Releases for a newer version matching the current OS installer.
pub fn check_for_update() -> Result<Option<ReleaseInfo>, String> {
    let body_bytes = http_get_bytes(LATEST_RELEASE_API, 512 * 1024)?;
    let json = String::from_utf8(body_bytes)
        .map_err(|_| "GitHub release response was not valid UTF-8".to_string())?;
    let is_windows = cfg!(windows);
    let Some(rel) = parse_latest_release_json(&json, is_windows) else {
        return Ok(None);
    };
    if is_newer_version(CURRENT_VERSION, &rel.version) {
        Ok(Some(rel))
    } else {
        Ok(None)
    }
}

/// Downloads the installer into a cleaned temp directory (no unbounded temp buildup).
pub fn download_installer(info: &ReleaseInfo) -> Result<PathBuf, String> {
    let dir = env::temp_dir().join("ZebraPrinterHeroUpdate");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create update folder: {e}"))?;

    let safe_name: String = info
        .asset_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect();
    if safe_name.is_empty() {
        return Err("Invalid update filename".to_string());
    }
    let dest = dir.join(safe_name);
    let bytes = http_get_bytes(&info.download_url, MAX_INSTALLER_BYTES)?;
    validate_installer_bytes(&bytes)?;
    fs::write(&dest, &bytes).map_err(|e| format!("Could not save update installer: {e}"))?;
    Ok(dest)
}

fn validate_installer_bytes(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 4096 {
        return Err("Downloaded update file is unexpectedly small.".to_string());
    }
    #[cfg(windows)]
    if !bytes.starts_with(b"MZ") {
        return Err("Downloaded update is not a valid Windows executable.".to_string());
    }
    #[cfg(target_os = "linux")]
    if !bytes.starts_with(b"!<arch>\n") {
        return Err("Downloaded update is not a valid Debian package.".to_string());
    }
    Ok(())
}

/// Launches the silent installer and instructs it to wait for this process and relaunch.
#[cfg(windows)]
pub fn launch_silent_installer_and_relaunch(installer_path: &Path) -> Result<(), String> {
    use std::mem;
    use std::ptr;
    use crate::win32::*;

    let pid = unsafe { GetCurrentProcessId() };
    let cmd_str = format!(
        "\"{}\" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS /WAITPID={} /RELAUNCH=1",
        installer_path.display(),
        pid
    );
    let mut cmd_wide = to_wide(&cmd_str);
    let mut si: STARTUPINFOW = unsafe { mem::zeroed() };
    si.cb = mem::size_of::<STARTUPINFOW>() as DWORD;
    let mut pi: PROCESS_INFORMATION = unsafe { mem::zeroed() };

    let ok = unsafe {
        CreateProcessW(
            ptr::null(),
            cmd_wide.as_mut_ptr(),
            ptr::null_mut(),
            ptr::null_mut(),
            0,
            0,
            ptr::null_mut(),
            ptr::null(),
            &si,
            &mut pi,
        )
    };
    if ok == 0 {
        let err = unsafe { GetLastError() };
        return Err(format!("Could not start installer (Win32 error {err})"));
    }
    unsafe {
        if !pi.hThread.is_null() {
            CloseHandle(pi.hThread);
        }
        if !pi.hProcess.is_null() {
            CloseHandle(pi.hProcess);
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn launch_silent_installer_and_relaunch(installer_path: &Path) -> Result<(), String> {
    use std::process::Command;

    let path_str = installer_path
        .to_str()
        .ok_or_else(|| "Invalid installer path".to_string())?;
    let status = Command::new("pkexec")
        .args([
            "sh",
            "-c",
            "apt-get install -y \"$1\" && rm -f \"$1\"",
            "_",
            path_str,
        ])
        .status()
        .map_err(|e| format!("Could not launch package installer (pkexec): {e}"))?;
    if !status.success() {
        return Err("Package installation was cancelled or failed.".to_string());
    }
    let _ = Command::new("/usr/bin/zebra-printer-hero").spawn();
    Ok(())
}

/// Minimal zero-dependency parser for GitHub `/releases/latest` JSON.
pub fn parse_latest_release_json(json: &str, for_windows: bool) -> Option<ReleaseInfo> {
    if extract_json_bool(json, "draft") == Some(true)
        || extract_json_bool(json, "prerelease") == Some(true)
    {
        return None;
    }
    let tag = extract_json_string(json, "tag_name")?;
    let version = tag.trim().trim_start_matches(['v', 'V']).to_string();
    parse_semver(&version)?;

    let wanted_suffix = if for_windows {
        "-win-x64-Setup.exe"
    } else {
        "_amd64.deb"
    };

    // Scan all browser_download_url entries inside assets
    for url in extract_all_json_strings(json, "browser_download_url") {
        if let Some(file_name) = url.rsplit('/').next() {
            if file_name.ends_with(wanted_suffix) {
                return Some(ReleaseInfo {
                    version,
                    asset_name: file_name.to_string(),
                    download_url: url,
                });
            }
        }
    }
    None
}

fn extract_json_bool(json: &str, key: &str) -> Option<bool> {
    let needle = format!("\"{key}\"");
    let idx = json.find(&needle)?;
    let rest = &json[idx + needle.len()..];
    let colon = rest.find(':')?;
    let val = rest[colon + 1..].trim_start();
    if val.starts_with("true") {
        Some(true)
    } else if val.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn extract_json_string(json: &str, key: &str) -> Option<String> {
    extract_all_json_strings(json, key).into_iter().next()
}

fn extract_all_json_strings(json: &str, key: &str) -> Vec<String> {
    let needle = format!("\"{key}\"");
    let mut results = Vec::new();
    let mut start = 0usize;
    while let Some(rel) = json[start..].find(&needle) {
        let pos = start + rel + needle.len();
        start = pos;
        let rest = &json[pos..];
        let trimmed = rest.trim_start();
        let Some(after_colon) = trimmed.strip_prefix(':') else {
            continue;
        };
        let after_ws = after_colon.trim_start();
        let Some(after_quote) = after_ws.strip_prefix('"') else {
            continue;
        };
        if let Some(parsed) = parse_json_string_body(after_quote) {
            results.push(parsed);
        }
    }
    results
}

fn parse_json_string_body(s: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    None
}

#[cfg(windows)]
fn http_get_bytes(url: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    use std::ffi::c_void;
    use std::mem;
    use std::ptr;
    use crate::win32::*;

    struct WinHttpGuard(HANDLE);
    impl Drop for WinHttpGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    let url_wide = to_wide(url);
    let mut host_buf = vec![0u16; 256];
    let mut path_buf = vec![0u16; 2048];
    let mut extra_buf = vec![0u16; 1024];
    let mut comps = URL_COMPONENTSW {
        dwStructSize: mem::size_of::<URL_COMPONENTSW>() as DWORD,
        lpszHostName: host_buf.as_mut_ptr(),
        dwHostNameLength: host_buf.len() as DWORD,
        lpszUrlPath: path_buf.as_mut_ptr(),
        dwUrlPathLength: path_buf.len() as DWORD,
        lpszExtraInfo: extra_buf.as_mut_ptr(),
        dwExtraInfoLength: extra_buf.len() as DWORD,
        ..Default::default()
    };

    if unsafe { WinHttpCrackUrl(url_wide.as_ptr(), 0, 0, &mut comps) } == 0 {
        return Err("Could not parse update URL".to_string());
    }

    let host = from_wide_slice(&host_buf[..comps.dwHostNameLength as usize]);
    let mut path = from_wide_slice(&path_buf[..comps.dwUrlPathLength as usize]);
    if comps.dwExtraInfoLength > 0 {
        path.push_str(&from_wide_slice(&extra_buf[..comps.dwExtraInfoLength as usize]));
    }
    if path.is_empty() {
        path.push('/');
    }
    let port = if comps.nPort == 0 {
        INTERNET_DEFAULT_HTTPS_PORT
    } else {
        comps.nPort
    };

    let agent = to_wide(&format!("ZebraPrinterHero/{CURRENT_VERSION}"));
    let session = unsafe {
        let mut h = WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            ptr::null(),
            ptr::null(),
            0,
        );
        if h.is_null() {
            h = WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                ptr::null(),
                ptr::null(),
                0,
            );
        }
        h
    };
    if session.is_null() {
        return Err("Could not initialize Windows HTTP client".to_string());
    }
    let _session = WinHttpGuard(session);

    unsafe {
        WinHttpSetTimeouts(session, 10_000, 10_000, 15_000, 30_000);
    }

    let host_w = to_wide(&host);
    let connect = unsafe { WinHttpConnect(session, host_w.as_ptr(), port, 0) };
    if connect.is_null() {
        return Err("Could not connect to GitHub".to_string());
    }
    let _connect = WinHttpGuard(connect);

    let verb_w = to_wide("GET");
    let path_w = to_wide(&path);
    let req = unsafe {
        WinHttpOpenRequest(
            connect,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            WINHTTP_FLAG_SECURE,
        )
    };
    if req.is_null() {
        return Err("Could not create HTTPS request".to_string());
    }
    let _req = WinHttpGuard(req);

    let policy = WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS;
    unsafe {
        WinHttpSetOption(
            req,
            WINHTTP_OPTION_REDIRECT_POLICY,
            &policy as *const DWORD as *const c_void,
            mem::size_of::<DWORD>() as DWORD,
        );
    }

    let headers = to_wide("Accept: application/vnd.github+json\r\n");
    unsafe {
        WinHttpAddRequestHeaders(req, headers.as_ptr(), u32::MAX, 0x2000_0000);
    }

    if unsafe { WinHttpSendRequest(req, ptr::null(), 0, ptr::null_mut(), 0, 0, 0) } == 0 {
        let err = unsafe { GetLastError() };
        return Err(format!("Update request failed (WinHTTP error {err})"));
    }
    if unsafe { WinHttpReceiveResponse(req, ptr::null_mut()) } == 0 {
        let err = unsafe { GetLastError() };
        return Err(format!("No response from GitHub (WinHTTP error {err})"));
    }

    let mut status_code: DWORD = 0;
    let mut status_len: DWORD = mem::size_of::<DWORD>() as DWORD;
    unsafe {
        WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            &mut status_code as *mut DWORD as *mut c_void,
            &mut status_len,
            ptr::null_mut(),
        );
    }
    if status_code != 200 {
        return Err(format!("GitHub returned HTTP {status_code}"));
    }

    let mut out = Vec::new();
    let mut buf = [0u8; 16384];
    loop {
        let mut avail: DWORD = 0;
        if unsafe { WinHttpQueryDataAvailable(req, &mut avail) } == 0 {
            return Err("Failed while reading update response".to_string());
        }
        if avail == 0 {
            break;
        }
        let to_read = (avail as usize).min(buf.len()) as DWORD;
        let mut read_n: DWORD = 0;
        if unsafe {
            WinHttpReadData(
                req,
                buf.as_mut_ptr() as *mut c_void,
                to_read,
                &mut read_n,
            )
        } == 0
        {
            return Err("Failed reading update data".to_string());
        }
        if read_n == 0 {
            break;
        }
        if out.len() + read_n as usize > max_bytes {
            return Err("Update file exceeded size safety limit".to_string());
        }
        out.extend_from_slice(&buf[..read_n as usize]);
    }

    Ok(out)
}

#[cfg(target_os = "linux")]
fn http_get_bytes(url: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    use std::process::Command;

    let output = Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            "30",
            "-H",
            &format!("User-Agent: ZebraPrinterHero/{CURRENT_VERSION}"),
            "-H",
            "Accept: application/vnd.github+json",
            url,
        ])
        .output()
        .map_err(|e| format!("Could not run curl to check updates: {e}"))?;
    if !output.status.success() {
        return Err("Could not reach GitHub releases.".to_string());
    }
    if output.stdout.len() > max_bytes {
        return Err("Update file exceeded size safety limit".to_string());
    }
    Ok(output.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_cleanly() {
        assert!(is_newer_version("0.1.0", "0.1.1"));
        assert!(is_newer_version("0.1.0", "v0.2.0"));
        assert!(is_newer_version("0.1.9", "0.1.10"));
        assert!(!is_newer_version("0.1.0", "0.1.0"));
        assert!(!is_newer_version("0.2.0", "0.1.9"));
    }

    #[test]
    fn parses_github_release_json_for_windows_and_linux() {
        let sample = r#"{
          "tag_name": "v0.2.0",
          "draft": false,
          "prerelease": false,
          "assets": [
            {
              "name": "zebra-printer-hero_0.2.0_amd64.deb",
              "browser_download_url": "https://github.com/bommerts/Zebra-Printer-Hero/releases/download/v0.2.0/zebra-printer-hero_0.2.0_amd64.deb"
            },
            {
              "name": "ZebraPrinterHero-0.2.0-win-x64-Setup.exe",
              "browser_download_url": "https://github.com/bommerts/Zebra-Printer-Hero/releases/download/v0.2.0/ZebraPrinterHero-0.2.0-win-x64-Setup.exe"
            }
          ]
        }"#;

        let win = parse_latest_release_json(sample, true).expect("windows release");
        assert_eq!(win.version, "0.2.0");
        assert_eq!(win.asset_name, "ZebraPrinterHero-0.2.0-win-x64-Setup.exe");
        assert!(win.download_url.ends_with("-win-x64-Setup.exe"));

        let deb = parse_latest_release_json(sample, false).expect("debian release");
        assert_eq!(deb.version, "0.2.0");
        assert_eq!(deb.asset_name, "zebra-printer-hero_0.2.0_amd64.deb");
    }

    #[test]
    fn skips_draft_and_prerelease() {
        let draft = r#"{"tag_name":"v0.9.0","draft":true,"prerelease":false,"assets":[{"browser_download_url":"https://x/ZebraPrinterHero-0.9.0-win-x64-Setup.exe"}]}"#;
        assert!(parse_latest_release_json(draft, true).is_none());
    }

    #[test]
    #[ignore]
    fn live_check_github_release() {
        // Fetches our real live v0.1.0 release from GitHub API via WinHTTP / curl
        let bytes = http_get_bytes(LATEST_RELEASE_API, 512 * 1024).expect("GitHub API fetch");
        let json = String::from_utf8(bytes).expect("utf8");
        let rel = parse_latest_release_json(&json, cfg!(windows)).expect("parsed latest release");
        assert!(parse_semver(&rel.version).is_some());
    }
}
