# Builds the bardeck.exe that is given to others: without the folders of this computer, and with them the name of its user,
# which Rust otherwise writes into the program. The result is target\dist\release\bardeck.exe.
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
# The last one that fits counts.
# crt-static: the Visual C++ runtime goes into the program, because a fresh Windows does not have VCRUNTIME140.dll.
$env:CARGO_ENCODED_RUSTFLAGS = ("-Ctarget-feature=+crt-static", "--remap-path-prefix=$env:USERPROFILE=home", "--remap-path-prefix=$cargo=cargo", "--remap-path-prefix=$root=bardeck") -join [char]0x1f
Push-Location $root
try { cargo build --release --locked -p bardeck-shell --target-dir target\dist } finally { Pop-Location }
if ($LASTEXITCODE) { exit $LASTEXITCODE }
$exe = Join-Path $root 'target\dist\release\bardeck.exe'
$text = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($exe))
if ($text -match ('(?i)[\\/]' + [regex]::Escape((Split-Path $env:USERPROFILE -Leaf)) + '[\\/]')) { throw "$exe still names a folder of this computer" }
# To tell later whether a copy is still this file.
$hash = (Get-FileHash -Algorithm SHA256 $exe).Hash.ToLower()
[IO.File]::WriteAllText("$exe.sha256", "$hash  bardeck.exe`n")
$exe
