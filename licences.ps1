# Writes the licence texts of everything inside the exe to the given file. Run by release.ps1.
param([Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

$packages = @{}
foreach ($p in (cargo metadata --format-version 1 --locked | ConvertFrom-Json).packages) { $packages["$($p.name) v$($p.version)"] = $p }

# The same text is written once, with all libraries it belongs to.
$texts = [ordered]@{}
$users = @{}
function Add-Text($Text, $User) {
    $key = $Text -replace '\s+', ' '
    if (-not $texts.Contains($key)) { $texts[$key] = $Text.Trim(); $users[$key] = [Collections.Generic.SortedSet[string]]::new() }
    [void]$users[$key].Add($User)
}

foreach ($file in Get-ChildItem assets/*OFL.txt, assets/*LICENSE.txt) { Add-Text (Get-Content $file -Raw) "assets: $($file.BaseName)" }

$without = @()
$used = cargo tree --locked -e normal --target x86_64-pc-windows-msvc --prefix none -f '{p}' |
    ForEach-Object { ($_ -split ' ')[0..1] -join ' ' } | Where-Object { $_ -and $_ -notlike 'poe2-lens *' } | Sort-Object -Unique
foreach ($name in $used) {
    $package = $packages[$name]
    $files = Get-ChildItem (Split-Path $package.manifest_path) -Recurse -File |
        Where-Object Name -Match '^(licen[cs]e|copying|notice|copyright|unlicense|ofl|ufl)'
    if ($files) { foreach ($file in $files) { Add-Text (Get-Content $file -Raw) $name } } else { $without += $package }
}

# Some libraries name their licence but leave out the text. Another library's copy of the same standard text serves.
$standard = @{ 'Apache-2.0' = 'Apache License Version 2.0, January 2004*END OF TERMS AND CONDITIONS*'; 'BSL-1.0' = 'Boost Software License - Version 1.0*' }
foreach ($package in $without) {
    $id = $standard.Keys | Where-Object { $package.license -match [regex]::Escape($_) } | Select-Object -First 1
    $key = if ($id) { @($texts.Keys) | Where-Object { $_.Trim() -like $standard[$id] } | Select-Object -First 1 }
    if (-not $key) { throw "No licence text for $($package.name) ($($package.license))" }
    [void]$users[$key].Add("$($package.name) v$($package.version) (by $($package.authors -join ', '), $($package.repository))")
}

$html = Get-Content "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" -Raw
$rust = [Net.WebUtility]::HtmlDecode(($html -replace '(?s)<(style|script|head).*?</\1>' -replace '<[^>]+>')) -replace '(\r?\n\s*){3,}', "`n`n"
Add-Text $rust 'Rust standard library'

$line = '=' * 80
$(foreach ($key in $texts.Keys) { $line; $users[$key]; $line; ''; $texts[$key]; '' }) | Set-Content $Out
Write-Output "$Out covers $($used.Count) libraries with $($texts.Count) texts"
