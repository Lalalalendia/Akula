# Refuse mixed or stale music bytes before creating the NSIS installer.
$ErrorActionPreference = 'Stop'
$root = $env:GITHUB_WORKSPACE
$trial = Join-Path $root 'win7-lab-output'
$staging = Join-Path $root '.artifacts/cargo-native/release'
$helper = Join-Path $trial 'akula-music.exe'
$hostImage = Join-Path $trial 'akula-app.exe'
$helperAudit = Join-Path $root 'win7-full-results/music-host/helper/full-audit.json'
if ($env:AKULA_MUSIC_HELPER_SHA256 -cnotmatch '^[a-f0-9]{64}$' -or $env:AKULA_MUSIC_HELPER_BYTES -cnotmatch '^[0-9]{1,9}$') { throw 'Missing build-time music identity' }
$proof = Join-Path $trial 'music-boundary.json'
# Recompute the exact evidence rather than trusting an adjacent digest.
python .github/scripts/akula-win7-music-boundary.py --host $hostImage --helper $helper --host-audit (Join-Path $trial 'pe-audit/full-audit.json') --helper-audit $helperAudit --out $proof
if ($LASTEXITCODE -ne 0) { throw 'Music boundary rejected staging input' }
$pair = Get-Content -LiteralPath $proof -Raw | ConvertFrom-Json
if ($pair.host_com_layout -cne 'already_ole32' -or $pair.helper_sha256 -cne $env:AKULA_MUSIC_HELPER_SHA256 -or
    $pair.helper_bytes -ne [long]$env:AKULA_MUSIC_HELPER_BYTES) { throw 'Music image differs from host build binding' }
$provenance = Get-Content -LiteralPath (Join-Path $trial 'PROVENANCE.txt') -Raw
foreach ($line in @("music_helper_sha256=$($pair.helper_sha256)", "music_helper_bytes=$($pair.helper_bytes)", "music_helper_scope=windows10_1809_plus", "patched_exe_sha256=$($pair.host_sha256)")) {
    if (@($provenance -split '\r?\n' | Where-Object { $_ -ceq $line }).Count -ne 1) { throw 'Music staging provenance mismatch' }
}
$staged = Join-Path $staging 'akula-music.exe'
Copy-Item -LiteralPath $helper -Destination $staged -Force
if ((Get-FileHash -LiteralPath $staged -Algorithm SHA256).Hash.ToLowerInvariant() -cne $pair.helper_sha256 -or
    (Get-Item -LiteralPath $staged).Length -ne $pair.helper_bytes) { throw 'Staged music helper changed' }
Write-Host 'AKULA_WIN7_MUSIC_PACKAGE_BINDING_PASS images=3'
