param(
    [string]$Exe = "target\debug\runecall.exe",
    [string]$OutDir = "",
    [double]$Scale = 2,
    [switch]$Readme,
    [switch]$Build
)

$readmeScenes = @(
    "default",
    "search",
    "clipboard",
    "action-panel",
    "settings",
    "weather-view",
    "preview-window",
    "theme-paper",
    "theme-blush",
    "theme-aero",
    "theme-ocean",
    "theme-forest",
    "theme-rose",
    "theme-oled"
)

$sceneSizes = @{
    "settings" = "1120x740"
    "settings-applications" = "1120x740"
    "settings-files" = "1120x740"
    "settings-hotkeys" = "1120x740"
    "settings-guide" = "1120x740"
    "settings-appearance" = "1120x740"
    "settings-plugins" = "1120x740"
    "theme-paper-settings" = "1120x740"
    "preview-window" = "880x560"
}

$windowScenes = @{
    "preview-window" = "file-preview"
}

$allScenes = @(
    "default",
    "search",
    "calc",
    "almost-command",
    "convert-unit",
    "convert-color",
    "convert-timestamp",
    "convert-timezone",
    "windows",
    "windows-search",
    "clipboard",
    "clipboard-search",
    "clipboard-preview",
    "clipboard-code",
    "clipboard-color",
    "clipboard-image",
    "action-panel",
    "context-menu",
    "context-menu-paper",
    "plugin-context-menu",
    "settings",
    "settings-applications",
    "settings-files",
    "settings-hotkeys",
    "settings-guide",
    "settings-appearance",
    "settings-plugins",
    "theme-paper",
    "theme-blush",
    "theme-aero",
    "theme-ocean",
    "theme-violet",
    "theme-rose",
    "theme-forest",
    "theme-oled",
    "theme-paper-settings",
    "theme-paper-confirm",
    "onboarding",
    "onboarding-plugins",
    "onboarding-type",
    "onboarding-views",
    "onboarding-actions",
    "onboarding-emoji",
    "onboarding-settings",
    "emoji",
    "emoji-18",
    "emoticons",
    "emoticons-category-menu",
    "applications",
    "hidden-pinned",
    "files",
    "weather-card",
    "weather-view",
    "weather-pins",
    "weather-city-search",
    "preview-window",
    "paused",
    "empty",
    "calc-error",
    "issues",
    "confirm",
    "kill-confirm",
    "error-notice",
    "timers",
    "brightness",
    "brightness-unsupported",
    "audio-volume",
    "audio-devices",
    "media",
    "media-none",
    "screen-ocr",
    "screen-ocr-empty",
    "color-picker",
    "picked-color",
    "color-palette",
    "patch-notes",
    "dependencies",
    "gen",
    "commands",
    "update",
    "alias"
)

if ($Readme) {
    $scenes = $readmeScenes
    if (-not $OutDir) { $OutDir = "docs\images" }
} else {
    $scenes = $allScenes
    if (-not $OutDir) { $OutDir = "target\snapshots" }
}

# Rune writes its render summary to stderr. Windows PowerShell 5.1 turns native stderr into
# error records when $ErrorActionPreference is Stop, so keep it Continue and check exit codes
# plus the output file explicitly.
$previous = $ErrorActionPreference
$ErrorActionPreference = "Continue"
try {
    if ($Build) {
        $global:LASTEXITCODE = 0
        & cargo build
        $code = $LASTEXITCODE
        if ($code -ne 0) {
            throw "cargo build failed (exit $code)"
        }
    }

    if (-not (Test-Path $Exe)) {
        throw "Build first: cargo build (missing $Exe)"
    }
    New-Item -ItemType Directory -Force $OutDir | Out-Null

    foreach ($scene in $scenes) {
        $out = Join-Path $OutDir "$scene.png"
        Remove-Item $out -ErrorAction SilentlyContinue
        $global:LASTEXITCODE = 0
        $size = if ($sceneSizes.ContainsKey($scene)) { $sceneSizes[$scene] } else { "960x608" }
        $args = @("--scene", $scene, "--snap", $out, "--size", $size, "--scale", $Scale)
        if ($windowScenes.ContainsKey($scene)) {
            $args += @("--window", $windowScenes[$scene])
        }
        & $Exe @args 2>$null | Out-Null
        $code = $LASTEXITCODE
        if ($code -ne 0 -or -not (Test-Path $out)) {
            throw "Snapshot failed for scene '$scene' (exit $code)"
        }
        Write-Host "snapshot: $out"
    }
} finally {
    $ErrorActionPreference = $previous
}
