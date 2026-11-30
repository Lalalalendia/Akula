# Shared exact three-image staging. No signing or publication.
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows') {
    throw 'Win7 music staging requires a hosted Windows runner'
}
$root = $env:GITHUB_WORKSPACE
$checkout = (git rev-parse HEAD).Trim().ToLowerInvariant()
if ($LASTEXITCODE -ne 0 -or $checkout -notmatch '^[a-f0-9]{40}$') { throw 'Cannot determine source revision' }
& (Join-Path $PSScriptRoot 'check-win7-music-host.ps1')
$out = Join-Path $root 'win7-full-results/music-host'
$trial = Join-Path $root 'win7-lab-output'
$hostImage = Join-Path $root '.artifacts/cargo-native/x86_64-win7-windows-msvc/release/aquilum-native.exe'
$pdf = Join-Path $root '.artifacts/shiva-win7/x86_64-win7-windows-msvc/release/shiva.exe'
$helper = Join-Path $root '.artifacts/cargo-native/release/akula-music.exe'
$helperAudit = Join-Path $out 'helper/full-audit.json'
$pdfAudit = Join-Path $root 'win7-full-results/shiva-audit/full-audit.json'
python .github/scripts/akula-win7-portable-package.py --exe $hostImage --audit (Join-Path $out 'host/full-audit.json') --sidecar $pdf --sidecar-audit $pdfAudit --music $helper --music-audit $helperAudit --out $trial --revision $checkout
if ($LASTEXITCODE -ne 0) { throw 'Music-enabled three-image staging failed' }
$vswhere = Join-Path ([Environment]::GetEnvironmentVariable('ProgramFiles(x86)')) 'Microsoft Visual Studio/Installer/vswhere.exe'
$vsroot = (& $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath | Select-Object -First 1)
if (!$vsroot) { throw 'MSVC tools missing' }
$toolsets = @(Get-ChildItem (Join-Path $vsroot 'VC/Tools/MSVC') -Directory | Sort-Object Name -Descending)
if ($toolsets.Count -eq 0) { throw 'MSVC toolset missing' }
$dumpbin = Join-Path $toolsets[0].FullName 'bin/Hostx64/x64/dumpbin.exe'
$patched = Join-Path $trial 'akula-app.exe'
$dir = Join-Path $trial 'pe-audit'
New-Item -ItemType Directory -Force -Path $dir | Out-Null
$imports = Join-Path $dir 'imports.txt'
& $dumpbin /imports $patched | Set-Content -LiteralPath $imports -Encoding utf8
if ($LASTEXITCODE -ne 0) { throw 'Post-stage host import scan failed' }
$sha = (Get-FileHash -LiteralPath $patched -Algorithm SHA256).Hash
$bytes = (Get-Item -LiteralPath $patched).Length
python .github/scripts/akula-win7-dumpbin-audit.py --dumpbin $imports --out $dir --sha256 $sha --bytes $bytes
if ($LASTEXITCODE -ne 0) { throw 'Post-stage host audit failed' }
$bound = Join-Path $trial 'music-boundary.json'
python .github/scripts/akula-win7-music-boundary.py --host $patched --helper (Join-Path $trial 'akula-music.exe') --host-audit (Join-Path $dir 'full-audit.json') --helper-audit $helperAudit --out $bound
if ($LASTEXITCODE -ne 0) { throw 'Post-stage music boundary audit failed' }
$proof = Get-Content -LiteralPath $bound -Raw | ConvertFrom-Json
if ($proof.host_com_layout -cne 'already_ole32' -or $proof.helper_sha256 -cne $env:AKULA_MUSIC_HELPER_SHA256 -or $proof.helper_bytes -ne [long]$env:AKULA_MUSIC_HELPER_BYTES) {
    throw 'Post-stage host or helper failed exact binding requirements'
}
Write-Host 'AKULA_WIN7_MUSIC_THREE_IMAGE_STAGE_PASS post_remap_audit=1 no_release=1'
