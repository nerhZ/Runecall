//! Linux helper dependency detection and install-command generation for the UI.

/// Package managers supported by the installer and the dependency modal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageManager {
    Pacman,
    Apt,
    Dnf,
}

impl PackageManager {
    fn detect() -> Option<Self> {
        if super::command_exists("pacman") {
            Some(Self::Pacman)
        } else if super::command_exists("apt-get") {
            Some(Self::Apt)
        } else if super::command_exists("dnf") {
            Some(Self::Dnf)
        } else {
            None
        }
    }

    fn install_prefix(self) -> &'static str {
        match self {
            Self::Pacman => "sudo pacman -S --needed",
            Self::Apt => "sudo apt install",
            Self::Dnf => "sudo dnf install",
        }
    }
}

/// Session flavour used to choose between alternative helper tools.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionKind {
    WaylandHyprland,
    WaylandWlroots,
    WaylandOther,
    X11,
    Unknown,
}

fn current_session() -> SessionKind {
    if super::is_wayland() {
        if super::is_hyprland() {
            SessionKind::WaylandHyprland
        } else if super::is_sway() {
            SessionKind::WaylandWlroots
        } else {
            SessionKind::WaylandOther
        }
    } else if super::is_native_x11() {
        SessionKind::X11
    } else {
        SessionKind::Unknown
    }
}

fn packages_for_tool(tool: &str, manager: PackageManager) -> Vec<&'static str> {
    match tool {
        "tesseract" => match manager {
            PackageManager::Pacman => vec!["tesseract", "tesseract-data-eng"],
            PackageManager::Apt => vec!["tesseract-ocr", "tesseract-ocr-eng"],
            PackageManager::Dnf => vec!["tesseract", "tesseract-langpack-eng"],
        },
        "grim" => vec!["grim"],
        "slurp" => vec!["slurp"],
        "wl-copy" | "wl-paste" => vec!["wl-clipboard"],
        "xclip" => vec!["xclip"],
        "xsel" => vec!["xsel"],
        "maim" => vec!["maim"],
        "xcolor" => vec!["xcolor"],
        "grabc" => vec!["grabc"],
        "hyprpicker" => vec!["hyprpicker"],
        "wmctrl" => vec!["wmctrl"],
        "xdotool" => vec!["xdotool"],
        "wtype" => vec!["wtype"],
        "ydotool" => vec!["ydotool"],
        "pactl" => match manager {
            PackageManager::Pacman => vec!["libpulse"],
            PackageManager::Apt | PackageManager::Dnf => vec!["pulseaudio-utils"],
        },
        "wpctl" => vec!["wireplumber"],
        "playerctl" => vec!["playerctl"],
        "brightnessctl" => vec!["brightnessctl"],
        "ddcutil" => vec!["ddcutil"],
        "rsvg-convert" => match manager {
            PackageManager::Pacman => vec!["librsvg"],
            PackageManager::Apt => vec!["librsvg2-bin"],
            PackageManager::Dnf => vec!["librsvg2-tools"],
        },
        "magick" => match manager {
            PackageManager::Pacman | PackageManager::Apt => vec!["imagemagick"],
            PackageManager::Dnf => vec!["ImageMagick"],
        },
        "gio" | "gsettings" => match manager {
            PackageManager::Pacman => vec!["glib2"],
            PackageManager::Apt => vec!["libglib2.0-bin"],
            PackageManager::Dnf => vec!["glib2"],
        },
        "curl" => vec!["curl"],
        "secret-tool" => match manager {
            PackageManager::Pacman => vec!["libsecret"],
            PackageManager::Apt => vec!["libsecret-tools"],
            PackageManager::Dnf => vec!["libsecret"],
        },
        "systemd-inhibit" | "loginctl" => vec!["systemd"],
        "resolvectl" => vec!["systemd-resolved"],
        "pkexec" => match manager {
            PackageManager::Pacman => vec!["polkit"],
            PackageManager::Apt => vec!["pkexec"],
            PackageManager::Dnf => vec!["polkit"],
        },
        _ => Vec::new(),
    }
}

/// Build a deduplicated install command for `tools` using `manager`.
pub fn install_command_for(manager: PackageManager, tools: &[&str]) -> Option<String> {
    let mut packages: Vec<&'static str> = Vec::new();
    for tool in tools {
        for package in packages_for_tool(tool, manager) {
            if !packages.contains(&package) {
                packages.push(package);
            }
        }
    }
    if packages.is_empty() {
        return None;
    }
    Some(format!(
        "{} {}",
        manager.install_prefix(),
        packages.join(" ")
    ))
}

/// Build an install command for `tools` using the package manager on this machine.
pub fn install_command(tools: &[&str]) -> Option<String> {
    let manager = PackageManager::detect()?;
    install_command_for(manager, tools)
}

fn clipboard_tools(session: SessionKind) -> Vec<&'static str> {
    match session {
        SessionKind::WaylandHyprland | SessionKind::WaylandWlroots | SessionKind::WaylandOther => {
            vec!["wl-copy"]
        }
        SessionKind::X11 => vec!["xclip"],
        SessionKind::Unknown => vec!["wl-copy", "xclip"],
    }
}

fn audio_tools(session: SessionKind) -> Vec<&'static str> {
    match session {
        SessionKind::WaylandHyprland | SessionKind::WaylandWlroots | SessionKind::WaylandOther => {
            vec!["wpctl"]
        }
        SessionKind::X11 => vec!["pactl"],
        SessionKind::Unknown => vec!["pactl", "wpctl"],
    }
}

/// Map a Linux missing-helper error message to the tools it asks the user to install.
pub fn tools_for_error(message: &str) -> Vec<&'static str> {
    error_tools_for_session(message, current_session())
}

/// Pure error-message classifier used by [`tools_for_error`] and unit tests.
pub fn error_tools_for_session(message: &str, session: SessionKind) -> Vec<&'static str> {
    if message.contains("No clipboard tool found")
        || message.contains("requires wl-clipboard or xclip")
    {
        return clipboard_tools(session);
    }
    if message.contains("Colour picker requires") {
        return match session {
            SessionKind::WaylandHyprland => vec!["hyprpicker", "grim", "slurp"],
            SessionKind::WaylandWlroots => vec!["grim", "slurp"],
            SessionKind::WaylandOther => Vec::new(),
            SessionKind::X11 => vec!["xcolor", "grabc"],
            SessionKind::Unknown => vec!["grim", "slurp"],
        };
    }
    if message.contains("requires `pactl` or `wpctl`")
        || message.contains("requires `wpctl` or `pactl`")
    {
        return audio_tools(session);
    }
    if message.contains("playerctl is not installed") {
        return vec!["playerctl"];
    }
    if message.contains("Brightness control requires a backlight device") {
        return vec!["brightnessctl", "ddcutil"];
    }
    if message.contains("Keep Awake requires `systemd-inhibit`") {
        return vec!["systemd-inhibit"];
    }
    if message.contains("Toggling colour scheme requires `gsettings`") {
        return vec!["gsettings"];
    }
    if message.contains("Flushing DNS cache requires `resolvectl`") {
        return vec!["resolvectl"];
    }
    if message.contains("Elevated launch requires `pkexec`") {
        return vec!["pkexec"];
    }
    if message.contains("Text from Screen on Wayland requires `grim` and `slurp`") {
        return match session {
            SessionKind::WaylandHyprland | SessionKind::WaylandWlroots => vec!["grim", "slurp"],
            _ => Vec::new(),
        };
    }
    if message.contains("Text from Screen on X11 requires `maim`") {
        return vec!["maim"];
    }
    if message.contains("Text from Screen requires `grim` + `slurp`") {
        return match session {
            SessionKind::WaylandHyprland | SessionKind::WaylandWlroots => vec!["grim", "slurp"],
            SessionKind::WaylandOther => Vec::new(),
            SessionKind::X11 => vec!["maim"],
            SessionKind::Unknown => vec!["grim", "slurp", "maim"],
        };
    }
    if message.contains("Text recognition requires") && message.contains("`tesseract`") {
        return vec!["tesseract"];
    }
    if message.contains("No screen locker found") {
        return vec!["loginctl"];
    }
    if message.contains("SVG icon rasterisation requires") {
        return vec!["rsvg-convert", "magick"];
    }
    Vec::new()
}

/// Missing helpers required before Text from Screen can capture and recognise text.
pub fn missing_screen_ocr_tools() -> Vec<&'static str> {
    let mut missing = Vec::new();
    if super::is_wayland() {
        if super::is_hyprland() || super::is_sway() {
            for tool in ["grim", "slurp"] {
                if !super::command_exists(tool) {
                    missing.push(tool);
                }
            }
        }
        // Other Wayland desktops (GNOME/KDE) capture through the XDG Desktop Portal.
    } else if super::is_native_x11() {
        if !super::command_exists("maim") {
            missing.push("maim");
        }
    } else {
        return Vec::new();
    }
    if !super::command_exists("tesseract") {
        missing.push("tesseract");
    }
    missing
}

/// Missing helpers required before the colour picker can sample the screen.
pub fn missing_color_picker_tools() -> Vec<&'static str> {
    if super::is_wayland() {
        if !(super::is_hyprland() || super::is_sway()) {
            // GNOME/KDE Wayland uses the XDG Desktop Portal colour picker.
            return Vec::new();
        }
        let has_hyprpicker = super::is_hyprland() && super::command_exists("hyprpicker");
        let has_grim = super::command_exists("grim");
        let has_slurp = super::command_exists("slurp");
        if has_hyprpicker || (has_grim && has_slurp) {
            return Vec::new();
        }
        let mut missing = Vec::new();
        if super::is_hyprland() && !has_hyprpicker {
            missing.push("hyprpicker");
        }
        if !has_grim {
            missing.push("grim");
        }
        if !has_slurp {
            missing.push("slurp");
        }
        missing
    } else if super::is_native_x11() {
        if !super::command_exists("xcolor") && !super::command_exists("grabc") {
            vec!["xcolor", "grabc"]
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_distro_specific_install_commands_and_dedupes() {
        let tools = ["grim", "slurp", "tesseract"];
        assert_eq!(
            install_command_for(PackageManager::Pacman, &tools).as_deref(),
            Some("sudo pacman -S --needed grim slurp tesseract tesseract-data-eng")
        );
        assert_eq!(
            install_command_for(PackageManager::Apt, &tools).as_deref(),
            Some("sudo apt install grim slurp tesseract-ocr tesseract-ocr-eng")
        );
        assert_eq!(
            install_command_for(PackageManager::Dnf, &tools).as_deref(),
            Some("sudo dnf install grim slurp tesseract tesseract-langpack-eng")
        );
        assert_eq!(
            install_command_for(PackageManager::Apt, &["wl-copy", "wl-paste"]).as_deref(),
            Some("sudo apt install wl-clipboard")
        );
    }

    #[test]
    fn unknown_tools_have_no_install_command() {
        assert_eq!(
            install_command_for(PackageManager::Pacman, &["unknown"]),
            None
        );
        assert_eq!(install_command_for(PackageManager::Apt, &[]), None);
    }

    #[test]
    fn maps_extra_helpers_to_distro_packages() {
        assert_eq!(
            install_command_for(PackageManager::Pacman, &["gsettings", "pkexec"]).as_deref(),
            Some("sudo pacman -S --needed glib2 polkit")
        );
        assert_eq!(
            install_command_for(PackageManager::Apt, &["gsettings", "pkexec"]).as_deref(),
            Some("sudo apt install libglib2.0-bin pkexec")
        );
        assert_eq!(
            install_command_for(PackageManager::Dnf, &["gsettings", "pkexec"]).as_deref(),
            Some("sudo dnf install glib2 polkit")
        );
        assert_eq!(
            install_command_for(PackageManager::Apt, &["resolvectl"]).as_deref(),
            Some("sudo apt install systemd-resolved")
        );
    }

    #[test]
    fn classifies_missing_helper_errors_for_the_current_session() {
        let clipboard = "No clipboard tool found (install wl-clipboard or xclip)";
        assert_eq!(
            error_tools_for_session(clipboard, SessionKind::WaylandOther),
            vec!["wl-copy"]
        );
        assert_eq!(
            error_tools_for_session(clipboard, SessionKind::X11),
            vec!["xclip"]
        );
        assert_eq!(
            error_tools_for_session(clipboard, SessionKind::Unknown),
            vec!["wl-copy", "xclip"]
        );

        let audio = "Setting volume requires `wpctl` or `pactl`";
        assert_eq!(
            error_tools_for_session(audio, SessionKind::WaylandOther),
            vec!["wpctl"]
        );
        assert_eq!(
            error_tools_for_session(audio, SessionKind::X11),
            vec!["pactl"]
        );

        assert_eq!(
            error_tools_for_session("playerctl is not installed", SessionKind::X11),
            vec!["playerctl"]
        );
        assert_eq!(
            error_tools_for_session(
                "Text recognition requires `tesseract` with English language data (Arch: `tesseract` + `tesseract-data-eng`; Debian/Ubuntu: `tesseract-ocr` + `tesseract-ocr-eng`; Fedora: `tesseract` + `tesseract-langpack-eng`)",
                SessionKind::X11,
            ),
            vec!["tesseract"]
        );
        assert_eq!(
            error_tools_for_session(
                "Text from Screen on Wayland requires `grim` and `slurp` (missing: `grim`). Text recognition also requires `tesseract`",
                SessionKind::WaylandWlroots,
            ),
            vec!["grim", "slurp"]
        );
        assert_eq!(
            error_tools_for_session(
                "Text from Screen on Wayland requires `grim` and `slurp` (missing: `grim`). Text recognition also requires `tesseract`",
                SessionKind::WaylandOther,
            ),
            Vec::<&str>::new()
        );
        assert_eq!(
            error_tools_for_session(
                "Text from Screen on Wayland requires `grim` and `slurp` on Hyprland/Sway. Text recognition also requires `tesseract`",
                SessionKind::WaylandHyprland,
            ),
            vec!["grim", "slurp"]
        );
        assert_eq!(
            error_tools_for_session(
                "Text from Screen on Wayland requires `grim` and `slurp` on Hyprland/Sway. Text recognition also requires `tesseract`",
                SessionKind::WaylandOther,
            ),
            Vec::<&str>::new()
        );
        assert_eq!(
            error_tools_for_session(
                "Colour picker requires `hyprpicker`, `grim` + `slurp` (Hyprland/Sway), or `xcolor`/`grabc` (X11)",
                SessionKind::WaylandHyprland,
            ),
            vec!["hyprpicker", "grim", "slurp"]
        );
        assert_eq!(
            error_tools_for_session(
                "Colour picker requires `hyprpicker`, `grim` + `slurp` (Hyprland/Sway), or `xcolor`/`grabc` (X11)",
                SessionKind::WaylandOther,
            ),
            Vec::<&str>::new()
        );
        for session in [
            SessionKind::WaylandHyprland,
            SessionKind::WaylandWlroots,
            SessionKind::WaylandOther,
        ] {
            assert_eq!(
                error_tools_for_session(
                    "Colour picker portal failed: The name org.freedesktop.portal.Desktop was not provided",
                    session,
                ),
                Vec::<&str>::new()
            );
            assert_eq!(
                error_tools_for_session(
                    "Text from Screen portal capture failed: Timed out waiting for the desktop portal",
                    session,
                ),
                Vec::<&str>::new()
            );
        }
        assert_eq!(
            error_tools_for_session("Media command failed: no players", SessionKind::X11),
            Vec::<&str>::new()
        );
    }
}
