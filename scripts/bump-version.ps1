param(
    [Parameter(Mandatory = $true, Position = 0)]
    [string]$Version
)

$ErrorActionPreference = "Stop"
$normalized = $Version.Trim().TrimStart("v")
if ($normalized -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?$') {
    throw "Invalid version '$Version'. Expected a semantic version such as 0.5.0."
}

$root = Split-Path -Parent $PSScriptRoot
$cargoPath = Join-Path $root "Cargo.toml"
$changelogPath = Join-Path $root "CHANGELOG.md"

$utf8 = [System.Text.UTF8Encoding]::new($false)

$cargo = [System.IO.File]::ReadAllText($cargoPath)
$cargoVersion = [regex]::new('(?m)^version = "[^"]*"')
if (-not $cargoVersion.IsMatch($cargo)) {
    throw "Could not find the package version in $cargoPath"
}
$cargoUpdated = $cargoVersion.Replace($cargo, "version = `"$normalized`"", 1)

$changelog = [System.IO.File]::ReadAllText($changelogPath)
$unreleased = [regex]::new('(?m)^## Unreleased(?=\r?$)')
if (-not $unreleased.IsMatch($changelog)) {
    throw "Could not find a '## Unreleased' heading in $changelogPath"
}
$changelogUpdated = $unreleased.Replace($changelog, "## $normalized", 1)
[System.IO.File]::WriteAllText($cargoPath, $cargoUpdated, $utf8)
[System.IO.File]::WriteAllText($changelogPath, $changelogUpdated, $utf8)

Push-Location $root
try {
    & cargo check --quiet
    if ($LASTEXITCODE -ne 0) {
        throw "cargo check failed (exit $LASTEXITCODE); Cargo.lock may not be updated"
    }
} finally {
    Pop-Location
}

Write-Host "Version -> $normalized (Cargo.toml, Cargo.lock, CHANGELOG.md)"
