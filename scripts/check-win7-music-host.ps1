# Non-release lab only. The existing two-image signed publisher remains untouched.
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows' -or
    $env:GITHUB_EVENT_NAME -notin @('pull_request','workflow_dispatch')) { throw 'Win7 music host lab requires hosted non-release Windows' }
$root = $env:GITHUB_WORKSPACE
if ((Get-Location).Path -ne $root) { throw 'Run the Win7 music lab from its checked-out root' }
$out = Join-Path $root 'win7-full-results/music-host'
New-Item -ItemType Directory -Force -Path $out | Out-Null
python .github/scripts/akula-win7-music-boundary.test.py
if ($LASTEXITCODE -ne 0) { throw 'Music PE boundary fixtures failed' }
& (Join-Path $PSScriptRoot 'prepare-windows-music-beta.ps1')
$helper = Join-Path $root '.artifacts/cargo-native/release/akula-music.exe'
$helperHash = (Get-FileHash -LiteralPath $helper -Algorithm SHA256).Hash.ToLowerInvariant()
if ($helperHash -cne $env:AKULA_MUSIC_HELPER_SHA256 -or
    (Get-Item -LiteralPath $helper).Length -ne [long]$env:AKULA_MUSIC_HELPER_BYTES) { throw 'Host binding differs from staged helper' }
# The non-release lab pins its installed compiler. Existing signed-stage
# callers without this explicit selection retain their previous nightly.
$toolchain = 'nightly'
if ($env:AKULA_WIN7_TOOLCHAIN) { $toolchain = $env:AKULA_WIN7_TOOLCHAIN }
if ($toolchain -notmatch '^nightly(?:-\d{4}-\d{2}-\d{2})?$') { throw 'Invalid Win7 toolchain selection' }
$target = 'x86_64-win7-windows-msvc'
$features = 'installed,s3-pair-beta,music-control-preview'
$env:RUSTFLAGS = '--cfg windows_slim_errors -C target-feature=+crt-static'
$env:CARGO_INCREMENTAL = '0'
$env:CARGO_TARGET_DIR = Join-Path $root '.artifacts/cargo-native'
$graph = & cargo "+$toolchain" tree --locked --manifest-path aquilum-app/Cargo.toml -p aquilum-native --target $target --features $features --edges normal --prefix none
if ($LASTEXITCODE -ne 0 -or $graph -match '^akula-music-wasapi-lab ') { throw 'Legacy host graph is not WASAPI-free' }
$graph | Set-Content -LiteralPath (Join-Path $out 'host-normal-graph.txt')
& cargo "+$toolchain" build --manifest-path aquilum-app/Cargo.toml --release --locked -p aquilum-native --features $features --target $target -Z build-std=std,panic_abort *> (Join-Path $out 'build.log')
$code = $LASTEXITCODE
Get-Content -LiteralPath (Join-Path $out 'build.log') -Tail 35 | Write-Host
if ($code -ne 0) { throw "Win7 music-enabled host build failed: $code" }
$hostImage = Join-Path $env:CARGO_TARGET_DIR "$target/release/aquilum-native.exe"
$vswhere = Join-Path ([Environment]::GetEnvironmentVariable('ProgramFiles(x86)')) 'Microsoft Visual Studio/Installer/vswhere.exe'
$vsroot = (& $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath | Select-Object -First 1)
if (!$vsroot) { throw 'MSVC tools missing' }
$toolsets = @(Get-ChildItem (Join-Path $vsroot 'VC/Tools/MSVC') -Directory | Sort-Object Name -Descending)
if ($toolsets.Count -eq 0) { throw 'MSVC toolset missing' }
$dumpbin = Join-Path $toolsets[0].FullName 'bin/Hostx64/x64/dumpbin.exe'
foreach ($entry in @(@{name='host'; image=$hostImage},@{name='helper'; image=$helper})) {
    $dir = Join-Path $out $entry.name
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    $imports = Join-Path $dir 'imports.txt'
    & $dumpbin /imports $entry.image | Set-Content -LiteralPath $imports -Encoding utf8
    if ($LASTEXITCODE -ne 0) { throw 'Music boundary dumpbin failed' }
    $sha = (Get-FileHash -LiteralPath $entry.image -Algorithm SHA256).Hash
    $size = (Get-Item -LiteralPath $entry.image).Length
    python .github/scripts/akula-win7-dumpbin-audit.py --dumpbin $imports --out $dir --sha256 $sha --bytes $size
    if ($LASTEXITCODE -ne 0) { throw 'Music boundary import parser failed' }
}
python .github/scripts/akula-win7-music-boundary.py --host $hostImage --helper $helper --host-audit (Join-Path $out 'host/full-audit.json') --helper-audit (Join-Path $out 'helper/full-audit.json') --out (Join-Path $out 'boundary.json')
if ($LASTEXITCODE -ne 0) { throw 'Music PE boundary refused the exact images' }
Write-Host 'AKULA_WIN7_MUSIC_BUILD_AUDIT_PASS no_release=1 win7_runtime_tested=0'
