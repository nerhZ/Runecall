param(
    [string]$Exe = "target\debug\rune-command.exe",
    [string]$OutDir = "target\snapshots",
    [double]$Scale = 2
)

if (-not (Test-Path $Exe)) {
    throw "Build first: cargo build (missing $Exe)"
}
New-Item -ItemType Directory -Force $OutDir | Out-Null

$scenes = @(
    "default",
    "search",
    "calc",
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
    "settings",
    "hidden-pinned",
    "files",
    "paused",
    "empty",
    "calc-error",
    "issues",
    "confirm",
    "kill-confirm",
    "error-notice"
)

# Rune writes its render summary to stderr. Windows PowerShell 5.1 turns native stderr into
# error records when $ErrorActionPreference is Stop, so keep it Continue and check exit codes
# plus the output file explicitly.
$previous = $ErrorActionPreference
$ErrorActionPreference = "Continue"
try {
    foreach ($scene in $scenes) {
        $out = Join-Path $OutDir "$scene.png"
        Remove-Item $out -ErrorAction SilentlyContinue
        $global:LASTEXITCODE = 0
        & $Exe --scene $scene --snap $out --size 752x632 --scale $Scale 2>$null | Out-Null
        $code = $LASTEXITCODE
        if ($code -ne 0 -or -not (Test-Path $out)) {
            throw "Snapshot failed for scene '$scene' (exit $code)"
        }
        Write-Host "snapshot: $out"
    }
} finally {
    $ErrorActionPreference = $previous
}
