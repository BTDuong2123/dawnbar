# Builds dist\Dawnbar-Setup.exe: one file that installs Dawnbar on any 64-bit Windows 10 (2004 or later) or Windows 11.
#
# Expects the portable tools in -Tools: rustup\, cargo\ (Rust, x86_64-pc-windows-gnullvm) and mingw\ (llvm-mingw).
# -BuildProfile fast builds quicker, for trying things out.
param(
    [string]$Tools = (Join-Path $env:USERPROFILE 'smooth-build'),
    [ValidateSet('release', 'fast')][string]$BuildProfile = 'release',
    [int]$Jobs = 3
)
$ErrorActionPreference = 'Stop'
foreach ($f in 'cargo\bin\cargo.exe', 'mingw\bin\clang.exe') {
    if (-not (Test-Path (Join-Path $Tools $f))) { throw "Not found: $(Join-Path $Tools $f)" }
}
$env:RUSTUP_HOME = Join-Path $Tools 'rustup'
$env:CARGO_HOME = Join-Path $Tools 'cargo'
$env:CARGO_TARGET_DIR = Join-Path $Tools 'target'
$env:PATH = "$(Join-Path $Tools 'cargo\bin');$(Join-Path $Tools 'mingw\bin');$env:PATH"
# The C runtime goes into the program, so that nothing has to be installed beside it.
# The folders of this PC, and with them the name of the user, stay out of the program. The separator allows for spaces.
$env:CARGO_ENCODED_RUSTFLAGS = @(
    '-Ctarget-feature=+crt-static'
    "--remap-path-prefix=$Tools=tools"
    "--remap-path-prefix=$PSScriptRoot=dawnbar"
) -join [char]0x1f

Push-Location $PSScriptRoot
try {
    # Cargo reports its progress on stderr, which must not count as a failure.
    $ErrorActionPreference = 'Continue'
    cargo build --profile $BuildProfile --locked -p smooth-shell -j $Jobs
    if ($LASTEXITCODE -ne 0) { throw "cargo ended with $LASTEXITCODE" }
    $ErrorActionPreference = 'Stop'
    $dist = Join-Path $PSScriptRoot 'dist'
    New-Item -ItemType Directory -Force $dist | Out-Null
    $out = Join-Path $dist 'Dawnbar-Setup.exe'
    Copy-Item (Join-Path $env:CARGO_TARGET_DIR "$BuildProfile\dawnbar.exe") $out -Force
    $sum = (Get-FileHash $out -Algorithm SHA256).Hash.ToLower()
    [IO.File]::WriteAllText((Join-Path $dist 'SHA256SUMS.txt'), "$sum *Dawnbar-Setup.exe`n")
    '{0}  {1:N2} MB  sha256 {2}' -f $out, ((Get-Item $out).Length / 1MB), $sum
} finally {
    Pop-Location
}
