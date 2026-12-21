# Builds the exe that goes into a GitHub release.
# Rust records source file paths in the program; without the remapping below it would contain this PC's user folder.
$ErrorActionPreference = 'Stop'
# Flags are separated by U+001F so that folders with spaces in their names survive.
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~" + [char]0x1f + "--remap-path-prefix=$PSScriptRoot=."
cargo build --release --manifest-path "$PSScriptRoot\Cargo.toml"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$exe = "$PSScriptRoot\target\release\ZoneSnap.exe"
$text = [System.Text.Encoding]::GetEncoding(28591).GetString([System.IO.File]::ReadAllBytes($exe))
if ($text.Contains($env:USERNAME)) { Write-Error "The exe still contains the user name."; exit 1 }
Write-Output $exe
