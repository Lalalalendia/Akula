# Only the disposable hosted Windows debug artifact is modified; never an installed copy.
param(
    [Parameter(Mandatory = $true)][string]$ArtifactDir,
    [Parameter(Mandatory = $true)][string]$ExpectedSha256
)
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows' -or !$env:RUNNER_TEMP) {
    throw 'Bound helper fixture is restricted to hosted Windows'
}
$expectedDir = [IO.Path]::GetFullPath((Join-Path $env:RUNNER_TEMP 'akula-native-music-preview'))
if ([IO.Path]::GetFullPath($ArtifactDir) -cne $expectedDir) { throw 'Unexpected fixture directory' }
$hostExe = Join-Path $expectedDir 'akula-app.exe'
$childExe = Join-Path $expectedDir 'akula-music.exe'
$held = Join-Path $expectedDir 'akula-music.saved'
if (Test-Path -LiteralPath $held) { throw 'Unexpected existing fixture backup' }
function Assert-OriginalHelper {
    if ((Get-FileHash -LiteralPath $childExe -Algorithm SHA256).Hash.ToLowerInvariant() -cne $ExpectedSha256) {
        throw 'Fixture helper hash differs from original'
    }
}
function Assert-HelperCheck([int]$expectedExit) {
    $proc = Start-Process -FilePath $hostExe -ArgumentList '--music-helper-self-test' -PassThru
    try {
        if (!$proc.WaitForExit(30000)) {
            $proc.Kill()
            $proc.WaitForExit(5000) | Out-Null
            throw 'Bound helper host check timed out'
        }
        if ($proc.ExitCode -ne $expectedExit) {
            throw "Unexpected helper admission result: expected $expectedExit got $($proc.ExitCode)"
        }
    } finally { $proc.Dispose() }
}
Assert-OriginalHelper
Assert-HelperCheck 0
Move-Item -LiteralPath $childExe -Destination $held
try {
    Assert-HelperCheck 1
    Copy-Item -LiteralPath $held -Destination $childExe
    $tampered = [IO.File]::Open($childExe,[IO.FileMode]::Open,[IO.FileAccess]::ReadWrite,[IO.FileShare]::None)
    try {
        $tampered.Position = $tampered.Length - 1
        $last = $tampered.ReadByte()
        $tampered.Position = $tampered.Length - 1
        $tampered.WriteByte([byte]($last -bxor 1))
    } finally { $tampered.Dispose() }
    Assert-HelperCheck 1
} finally {
    if (Test-Path -LiteralPath $childExe) { Remove-Item -LiteralPath $childExe -Force }
    Move-Item -LiteralPath $held -Destination $childExe
}
Assert-OriginalHelper
$oldBytes = $env:AKULA_MUSIC_HELPER_BYTES
$oldHash = $env:AKULA_MUSIC_HELPER_SHA256
try {
    $env:AKULA_MUSIC_HELPER_BYTES = 'invalid-runtime-size'
    $env:AKULA_MUSIC_HELPER_SHA256 = 'invalid-runtime-digest'
    Assert-HelperCheck 0
} finally {
    $env:AKULA_MUSIC_HELPER_BYTES = $oldBytes
    $env:AKULA_MUSIC_HELPER_SHA256 = $oldHash
}
Write-Host 'AKULA_MUSIC_BOUND_HOST_PASS handshake=1 reaped=1 missing_refused=1 tamper_refused=1 restart=1 runtime_override_ignored=1'
