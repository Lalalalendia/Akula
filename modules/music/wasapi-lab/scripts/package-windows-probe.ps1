# Non-shipping artifact. No credentials, account access, releases or signing.
$ErrorActionPreference = 'Stop'
if (-not $env:RUNNER_TEMP) { throw 'RUNNER_TEMP is required' }
if (-not $env:PR_HEAD -or $env:PR_HEAD -notmatch '^[0-9a-f]{40}$') { throw 'Missing PR head identity' }
$root = Resolve-Path (Join-Path $PSScriptRoot '../../..')
# PSScriptRoot is modules/music/wasapi-lab/scripts; resolve repository explicitly.
$repo = Resolve-Path (Join-Path $root '..')
Push-Location $repo
try {
    $source = (git rev-parse HEAD).Trim()
    if ($LASTEXITCODE -ne 0 -or $source -notmatch '^[0-9a-f]{40}$') { throw 'Missing checked-out source SHA' }
    $target = Join-Path $env:RUNNER_TEMP 'akula-music-witness-build'
    $out = Join-Path $env:RUNNER_TEMP 'akula-music-witness'
    if (Test-Path $out) { throw 'Unexpected pre-existing artifact directory' }
    cargo build --locked --release --target x86_64-pc-windows-msvc --target-dir $target --manifest-path modules/music/wasapi-lab/Cargo.toml --example yandex_client_probe
    if ($LASTEXITCODE -ne 0) { throw "Cargo build failed: $LASTEXITCODE" }
    $exe = Join-Path $target 'x86_64-pc-windows-msvc/release/examples/yandex_client_probe.exe'
    if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw 'Windows probe executable missing' }
    $bytes = [IO.File]::ReadAllBytes($exe)
    if ($bytes.Length -lt 256 -or $bytes[0] -ne 0x4d -or $bytes[1] -ne 0x5a) { throw 'Not an MZ executable' }
    $pe = [BitConverter]::ToInt32($bytes, 0x3c)
    if ($pe -lt 64 -or $pe -gt ($bytes.Length - 26)) { throw 'Invalid PE offset' }
    if ([BitConverter]::ToUInt32($bytes, $pe) -ne 0x4550 -or [BitConverter]::ToUInt16($bytes, $pe+4) -ne 0x8664 -or [BitConverter]::ToUInt16($bytes, $pe+24) -ne 0x20b) { throw 'Expected x64 PE32+ executable' }
    $help = & $exe --help | Out-String
    if ($LASTEXITCODE -ne 0 -or $help -notmatch 'Akula music compatibility witness') { throw 'Executable startup witness failed' }
    New-Item -ItemType Directory -Path $out | Out-Null
    Copy-Item -LiteralPath $exe -Destination (Join-Path $out 'yandex_client_probe.exe')
    Copy-Item -LiteralPath 'modules/music/wasapi-lab/WINDOWS-WITNESS.md' -Destination (Join-Path $out 'README.md')
    $hash = (Get-FileHash -LiteralPath (Join-Path $out 'yandex_client_probe.exe') -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  yandex_client_probe.exe" | Set-Content -Encoding ascii (Join-Path $out 'SHA256SUMS.txt')
    @("source_commit=$source", "pr_head=$env:PR_HEAD", "target=x86_64-pc-windows-msvc", "crt=static", "startup_help=passed", "live_yandex=not_tested", "sha256=$hash") | Set-Content -Encoding ascii (Join-Path $out 'BUILD.txt')
    Write-Host "AKULA_MUSIC_WINDOWS_PROBE_PASS source=$source sha256=$hash bytes=$($bytes.Length)"
} finally {
    Pop-Location
}
