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
    # Build exactly the helper that the candidate host will pin; the environment
    # value is consumed by rustc option_env!, not read by the running application.
    $helperTarget = Join-Path $repo 'modules/music/wasapi-lab/target'
    cargo build --locked --target x86_64-pc-windows-msvc --target-dir $helperTarget --manifest-path modules/music/wasapi-lab/Cargo.toml --bin akula-music
    if ($LASTEXITCODE -ne 0) { throw 'Music helper build failed' }
    $helper = Join-Path $helperTarget 'x86_64-pc-windows-msvc/debug/akula-music.exe'
    $helperFile = Get-Item -LiteralPath $helper
    if ($helperFile.Length -lt 64 -or $helperFile.Length -gt 128MB) { throw 'Invalid helper image size' }
    $helperHash = (Get-FileHash -LiteralPath $helper -Algorithm SHA256).Hash.ToLowerInvariant()
    $previousIdentity = $env:AKULA_MUSIC_HELPER_BUILD_ID
    $env:AKULA_MUSIC_HELPER_BUILD_ID = "$($helperFile.Length):$helperHash"
    try {
        cargo build --locked --manifest-path aquilum-app/Cargo.toml -p aquilum-native --target x86_64-pc-windows-msvc --target-dir $target --features installed,music-control-preview
        if ($LASTEXITCODE -ne 0) { throw "Preview build failed: $LASTEXITCODE" }
    } finally { $env:AKULA_MUSIC_HELPER_BUILD_ID = $previousIdentity }
    $exe = Join-Path $target 'x86_64-pc-windows-msvc/debug/aquilum-native.exe'
    if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw 'Preview EXE missing' }
    $bytes = [IO.File]::ReadAllBytes($exe)
    if ($bytes.Length -lt 256 -or $bytes[0] -ne 0x4d -or $bytes[1] -ne 0x5a) { throw 'Not an MZ executable' }
    $pe = [BitConverter]::ToInt32($bytes, 0x3c)
    if ($pe -lt 64 -or $pe -gt ($bytes.Length - 26) -or [BitConverter]::ToUInt32($bytes,$pe) -ne 0x4550 -or [BitConverter]::ToUInt16($bytes,$pe+4) -ne 0x8664 -or [BitConverter]::ToUInt16($bytes,$pe+24) -ne 0x20b) { throw 'Expected x64 PE32+' }
    New-Item -ItemType Directory -Path $out | Out-Null
    $hostExe = Join-Path $out 'akula-app.exe'
    $childExe = Join-Path $out 'akula-music.exe'
    Copy-Item -LiteralPath $exe -Destination $hostExe
    Copy-Item -LiteralPath $helper -Destination $childExe
    if ((Get-FileHash -LiteralPath $childExe -Algorithm SHA256).Hash.ToLowerInvariant() -cne $helperHash) { throw 'Staged helper hash mismatch' }
    # Exercise the actual bound host, not a second synthetic test launcher.
    function Assert-HelperCheck([bool]$expected) {
        $process = Start-Process -FilePath $hostExe -ArgumentList '--music-helper-self-test' -PassThru
        try {
            if (-not $process.WaitForExit(30000)) { $process.Kill(); throw 'Bound helper host check timed out' }
            if (($process.ExitCode -eq 0) -ne $expected) { throw "Unexpected helper admission result: $($process.ExitCode)" }
        } finally { $process.Dispose() }
    }
    Assert-HelperCheck $true
    $held = Join-Path $out 'akula-music.saved'
    Move-Item -LiteralPath $childExe -Destination $held
    try {
        Assert-HelperCheck $false
        Copy-Item -LiteralPath $held -Destination $childExe
        $tampered = [IO.File]::Open($childExe,[IO.FileMode]::Open,[IO.FileAccess]::ReadWrite,[IO.FileShare]::None)
        try {
            $tampered.Position = $tampered.Length - 1
            $last = $tampered.ReadByte()
            $tampered.Position = $tampered.Length - 1
            $tampered.WriteByte([byte]($last -bxor 1))
        } finally { $tampered.Dispose() }
        Assert-HelperCheck $false
    } finally {
        if (Test-Path -LiteralPath $childExe) { Remove-Item -LiteralPath $childExe -Force }
        Move-Item -LiteralPath $held -Destination $childExe
    }
    # A second clean handshake proves restart after rejections; runtime
    # environment cannot replace the compile-time identity.
    $previousIdentity = $env:AKULA_MUSIC_HELPER_BUILD_ID
    $env:AKULA_MUSIC_HELPER_BUILD_ID = 'invalid-runtime-override'
    try { Assert-HelperCheck $true } finally { $env:AKULA_MUSIC_HELPER_BUILD_ID = $previousIdentity }
    Copy-Item -LiteralPath 'modules/music/wasapi-lab/NATIVE-PREVIEW.md' -Destination (Join-Path $out 'README.md')
    $hash = (Get-FileHash -LiteralPath $hostExe -Algorithm SHA256).Hash.ToLowerInvariant()
    @("$hash  akula-app.exe","$helperHash  akula-music.exe") | Set-Content -Encoding ascii (Join-Path $out 'SHA256SUMS.txt')
    @("source_commit=$source","pr_head=$env:PR_HEAD","target=x86_64-pc-windows-msvc","feature=installed,music-control-preview","installed_feature=true","installed=false","profile=dev_debug0","preview_tests=38_passed","live_yandex=not_tested","helper_bound=true","helper_handshake=passed","missing_helper=refused","tampered_helper=refused","runtime_override=ignored","sha256=$hash","helper_sha256=$helperHash") | Set-Content -Encoding ascii (Join-Path $out 'BUILD.txt')
    Write-Host "AKULA_MUSIC_NATIVE_PREVIEW_PASS source=$source sha256=$hash bytes=$($bytes.Length) helper_bound=true"
} finally {
    Pop-Location
}
