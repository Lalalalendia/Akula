# Unsigned development artifact with the modern installed feature set; not an installer.
$ErrorActionPreference = 'Stop'
if (-not $env:RUNNER_TEMP -or $env:PR_HEAD -notmatch '^[0-9a-f]{40}$') { throw 'Missing CI provenance' }
$repo = Resolve-Path (Join-Path $PSScriptRoot '../../../..')
Push-Location $repo
try {
    $source = (git rev-parse HEAD).Trim()
    if ($LASTEXITCODE -ne 0 -or $source -notmatch '^[0-9a-f]{40}$') { throw 'Missing source SHA' }
    $target = Join-Path $env:RUNNER_TEMP 'akula-music-ui-build'
    $out = Join-Path $env:RUNNER_TEMP 'akula-native-music-preview'
    if (Test-Path $out) { throw 'Unexpected pre-existing artifact directory' }
    $log = Join-Path $env:RUNNER_TEMP 'akula-music-ui-tests.log'
    cargo test --locked --manifest-path aquilum-app/Cargo.toml -p aquilum-native --target x86_64-pc-windows-msvc --target-dir $target --features installed,music-control-preview app::music::tests:: -- --nocapture 2>&1 | Tee-Object -FilePath $log
    if ($LASTEXITCODE -ne 0) { throw "Preview tests failed: $LASTEXITCODE" }
    if ((Get-Content -Raw $log) -notmatch 'test result: ok\. 38 passed; 0 failed;') { throw 'Expected thirty-eight native preview tests' }
    cargo build --locked --manifest-path aquilum-app/Cargo.toml -p aquilum-native --target x86_64-pc-windows-msvc --target-dir $target --features installed,music-control-preview
    if ($LASTEXITCODE -ne 0) { throw "Preview build failed: $LASTEXITCODE" }
    $exe = Join-Path $target 'x86_64-pc-windows-msvc/debug/aquilum-native.exe'
    if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw 'Preview EXE missing' }
    $bytes = [IO.File]::ReadAllBytes($exe)
    if ($bytes.Length -lt 256 -or $bytes[0] -ne 0x4d -or $bytes[1] -ne 0x5a) { throw 'Not an MZ executable' }
    $pe = [BitConverter]::ToInt32($bytes, 0x3c)
    if ($pe -lt 64 -or $pe -gt ($bytes.Length - 26) -or [BitConverter]::ToUInt32($bytes,$pe) -ne 0x4550 -or [BitConverter]::ToUInt16($bytes,$pe+4) -ne 0x8664 -or [BitConverter]::ToUInt16($bytes,$pe+24) -ne 0x20b) { throw 'Expected x64 PE32+' }
    New-Item -ItemType Directory -Path $out | Out-Null
    Copy-Item -LiteralPath $exe -Destination (Join-Path $out 'aquilum-native.exe')
    Copy-Item -LiteralPath 'modules/music/wasapi-lab/NATIVE-PREVIEW.md' -Destination (Join-Path $out 'README.md')
    $hash = (Get-FileHash -LiteralPath (Join-Path $out 'aquilum-native.exe') -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  aquilum-native.exe" | Set-Content -Encoding ascii (Join-Path $out 'SHA256SUMS.txt')
    @("source_commit=$source","pr_head=$env:PR_HEAD","target=x86_64-pc-windows-msvc","feature=installed,music-control-preview","installed_feature=true","installed=false","profile=dev_debug0","preview_tests=38_passed","live_yandex=not_tested","sha256=$hash") | Set-Content -Encoding ascii (Join-Path $out 'BUILD.txt')
    Write-Host "AKULA_MUSIC_NATIVE_PREVIEW_PASS source=$source sha256=$hash bytes=$($bytes.Length)"
} finally {
    Pop-Location
}
