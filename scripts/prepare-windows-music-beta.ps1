# Hosted modern Windows candidate only; the shared two-EXE signed config is untouched.
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows') {
  throw 'Music beta staging is restricted to hosted Windows'
}
$root = $env:GITHUB_WORKSPACE
$target = Join-Path $env:RUNNER_TEMP 'akula-music-beta-build'
$release = Join-Path $root '.artifacts/cargo-native/release'
$flags = $env:RUSTFLAGS
try {
  $env:RUSTFLAGS = '-C target-feature=+crt-static'
  cargo build --release --locked --target x86_64-pc-windows-msvc --target-dir $target --manifest-path (Join-Path $root 'modules/music/wasapi-lab/Cargo.toml') --bin akula-music
  if ($LASTEXITCODE -ne 0) { throw 'Music helper build failed' }
} finally {
  $env:RUSTFLAGS = $flags
}
$built = Join-Path $target 'x86_64-pc-windows-msvc/release/akula-music.exe'
$size = (Get-Item -LiteralPath $built -ErrorAction Stop).Length
if ($size -lt 256 -or $size -gt 134217728) { throw 'Music helper PE size out of bounds' }
$pe = [IO.File]::ReadAllBytes($built)
$offset = [BitConverter]::ToInt32($pe, 0x3c)
if ($pe[0] -ne 0x4d -or $pe[1] -ne 0x5a -or $offset -lt 64 -or $offset -gt ($pe.Length - 26) -or
    [BitConverter]::ToUInt32($pe, $offset) -ne 0x4550 -or [BitConverter]::ToUInt16($pe, $offset+4) -ne 0x8664 -or
    [BitConverter]::ToUInt16($pe, $offset+24) -ne 0x20b) { throw 'Expected x64 PE32+ music helper' }
New-Item -ItemType Directory -Force -Path $release | Out-Null
$helper = Join-Path $release 'akula-music.exe'
Copy-Item -LiteralPath $built -Destination $helper -Force
$env:AKULA_MUSIC_HELPER_BYTES = [string]$size
$env:AKULA_MUSIC_HELPER_SHA256 = (Get-FileHash -LiteralPath $helper -Algorithm SHA256).Hash.ToLowerInvariant()
# The same process builds the host; persist the identity for later tests/provenance.
@("AKULA_MUSIC_HELPER_BYTES=$env:AKULA_MUSIC_HELPER_BYTES", "AKULA_MUSIC_HELPER_SHA256=$env:AKULA_MUSIC_HELPER_SHA256") |
  Out-File -LiteralPath $env:GITHUB_ENV -Encoding utf8 -Append
$configDir = Join-Path $root 'aquilum-app/native/packaging'
$config = Get-Content -LiteralPath (Join-Path $configDir 'akula-windows.json') -Raw | ConvertFrom-Json
if ($config.binaries.Count -ne 2 -or $config.binaries[0].path -cne 'akula-app' -or $config.binaries[1].path -cne 'shiva-pdf-preview') {
  throw 'Unexpected shared packaging binary layout'
}
$config.binaries += [pscustomobject]@{ path = 'akula-music'; main = $false }
$config | ConvertTo-Json -Depth 10 | Set-Content -LiteralPath (Join-Path $configDir 'akula-windows-music-beta.json') -Encoding utf8NoBOM
Write-Host "AKULA_MUSIC_BETA_BOUND bytes=$size sha256=$env:AKULA_MUSIC_HELPER_SHA256"
