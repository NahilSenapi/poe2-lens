# ./release.ps1 staging     checks, builds, and puts the exe in staging/ for you to try
# ./release.ps1 production  copies the exe you tried from staging/ to production/, without rebuilding
param([Parameter(Mandatory)][ValidateSet('staging', 'production')][string]$Target)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location $PSScriptRoot

$version = (cargo metadata --no-deps --format-version 1 | ConvertFrom-Json).packages[0].version
$exe = "poe2-lens-$version.exe"

if ($Target -eq 'staging') {
    if (-not (Select-String -Path version.md -SimpleMatch "## $version" -Quiet)) {
        throw "version.md has no entry for $version"
    }
    cargo fmt --check
    cargo clippy --all-targets -- -D warnings
    cargo test
    cargo audit
    cargo build --release
    # Source paths in the exe would give away the Windows user name. Same length, so nothing moves.
    # Done on the finished file because the C library in it ignores Rust's own setting for this.
    $latin1 = [Text.Encoding]::Latin1
    $text = $latin1.GetString([IO.File]::ReadAllBytes("$PWD/target/release/poe2-lens.exe"))
    foreach ($gap in '', "`0") { # plain and wide text
        $name = [regex]::Escape($env:USERNAME.ToCharArray() -join $gap)
        $before = 'Users'.ToCharArray() -join $gap
        $text = $text -replace "(?<=$before$gap[\\/]$gap)$name", (@('x') * $env:USERNAME.Length -join $gap)
        # The public GitHub address may begin with the same name; anything else stops the release.
        if ($text -match "$name(?!Senapi/poe2-lens)") { throw 'The exe still holds the Windows user name' }
    }
    [IO.File]::WriteAllBytes("$PWD/staging/$exe", $latin1.GetBytes($text))
    ./licences.ps1 staging/licences.txt
} else {
    if (-not (Test-Path "staging/$exe")) { throw "staging/$exe is missing. Run ./release.ps1 staging first." }
    if (Test-Path "production/$exe") { throw "$version is already in production. Raise the version in Cargo.toml." }
    Copy-Item "staging/$exe", staging/licences.txt production/
}
Write-Output "$Target/$exe is ready"
