//! Thin HTTP GET helper powered by Windows `curl.exe` or Linux `curl` (zero extra crates).

#[cfg(windows)]
pub fn get_text(url: &str) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let curl = crate::platform::windows::shell::system_binary(r"System32\curl.exe");
    let output = Command::new(curl)
        .args([
            "--silent",
            "--show-error",
            "--location",
            "--max-time",
            "5",
            "--fail",
            "--header",
            "User-Agent: Runecall/0.2 (Windows command overlay)",
            url,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|err| format!("curl failed: {err}"))?;
    if !output.status.success() {
        return Err(format!("Request failed ({})", output.status));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(not(windows))]
pub fn get_text(url: &str) -> Result<String, String> {
    use std::process::{Command, Stdio};

    let output = Command::new("curl")
        .args([
            "--silent",
            "--show-error",
            "--location",
            "--max-time",
            "5",
            "--fail",
            "--header",
            "User-Agent: Runecall/0.6 (Linux command overlay)",
            url,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| format!("curl failed: {err}"))?;
    if !output.status.success() {
        return Err(format!("Request failed ({})", output.status));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
