# MUSIC-13b/14a: opt-in control of the official desktop player's accessible UI.
# Windows PowerShell 5.1, separate interactive process. No network/API/login,
# screen-coordinate clicks, global hotkeys, background monitoring, or retries.
[CmdletBinding()]
param(
    [int]$WindowProcessId = 0,
    [switch]$EnableActions,
    [switch]$SelfTest,
    [string]$BridgeJson = ''
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function Test-PlayerName([string]$Name) {
    return $Name -match '^(YandexMusic|Yandex Music|yandex-music)$'
}

function Test-Label([string]$Text) {
    if ([string]::IsNullOrWhiteSpace($Text) -or $Text.Length -gt 240) { return $false }
    foreach ($ch in $Text.ToCharArray()) {
        $n = [int]$ch
        if ([char]::IsControl($ch) -or ($n -ge 0x202a -and $n -le 0x202e) -or
            ($n -ge 0x2066 -and $n -le 0x2069)) { return $false }
    }
    return $true
}

function Same-Control($A, $B) {
    return $A.Runtime -ceq $B.Runtime -and $A.Name -ceq $B.Name -and
        $A.AutomationId -ceq $B.AutomationId -and $A.Role -ceq $B.Role -and
        $A.Pattern -ceq $B.Pattern -and $A.State -ceq $B.State
}

function Find-Exact($Rows, $Expected) {
    $matches = @($Rows | Where-Object { Same-Control $_ $Expected })
    if ($matches.Count -ne 1) { throw 'Control changed, disappeared, or is ambiguous; scan again.' }
    return $matches[0]
}

if ($SelfTest) {
    if ($WindowProcessId -ne 0 -or $EnableActions -or $BridgeJson) { throw 'SelfTest cannot control a player' }
    if (!(Test-PlayerName 'YandexMusic') -or (Test-PlayerName 'YandexMusicFake') -or
        (Test-PlayerName 'chrome')) { throw 'Process name contract' }
    if (!(Test-Label 'Like track') -or (Test-Label '') -or (Test-Label ('x' * 241)) -or
        (Test-Label ([string][char]0x202e))) { throw 'Label contract' }
    $a = [pscustomobject]@{ Runtime='42,1'; Name='Like'; AutomationId='like'; Role='Button'; Pattern='Toggle'; State='Off' }
    $b = [pscustomobject]@{ Runtime='42,1'; Name='Like'; AutomationId='like'; Role='Button'; Pattern='Toggle'; State='On' }
    if ((Find-Exact @($a) $a).Runtime -ne '42,1' -or (Same-Control $a $b)) { throw 'State fence' }
    foreach ($rows in @(@{ Items=@($b) }, @{ Items=@($a,$a) }, @{ Items=@() })) {
        $refused = $false
        try { $null = Find-Exact $rows.Items $a } catch { $refused = $true }
        if (!$refused) { throw 'Stale or ambiguous control accepted' }
    }
    Write-Output 'AKULA_YANDEX_UI_CONTRACT_PASS'
    return
}

if ($PSVersionTable.PSEdition -ne 'Desktop' -or
    [System.Threading.Thread]::CurrentThread.GetApartmentState() -ne [System.Threading.ApartmentState]::STA) {
    throw 'Use Windows PowerShell 5.1 with -STA'
}
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes -ErrorAction Stop

function Read-Window([int]$Id) {
    $p = Get-Process -Id $Id -ErrorAction Stop
    if ($p.HasExited -or !(Test-PlayerName $p.ProcessName) -or
        $p.MainWindowHandle -eq [IntPtr]::Zero -or !$p.Path) { throw 'No supported desktop player window' }
    return [pscustomobject]@{
        Id=$p.Id; Hwnd=$p.MainWindowHandle; Start=$p.StartTime.ToUniversalTime().Ticks
        Path=$p.Path; Title=$p.MainWindowTitle
    }
}

function Assert-Window($Expected) {
    $live = Read-Window $Expected.Id
    if ($live.Hwnd -ne $Expected.Hwnd -or $live.Start -ne $Expected.Start -or
        $live.Path -cne $Expected.Path -or ($BridgeJson -and $live.Title -cne $Expected.Title)) { throw 'Selected player window changed; restart this tool' }
    $root = [System.Windows.Automation.AutomationElement]::FromHandle($Expected.Hwnd)
    if ($null -eq $root -or $root.Current.ProcessId -ne $Expected.Id -or $root.Current.IsOffscreen) {
        throw 'Selected window has no visible matching automation root'
    }
    return $root
}

function Read-Control($Element, $Window, $Bounds) {
    $c = $Element.Current
    $role = $c.ControlType.ProgrammaticName
    if ($c.ProcessId -ne $Window.Id -or !$c.IsEnabled -or $c.IsOffscreen -or
        !(Test-Label $c.Name) -or $role -notin @('ControlType.Button','ControlType.CheckBox',
            'ControlType.RadioButton','ControlType.MenuItem','ControlType.TabItem',
            'ControlType.Hyperlink','ControlType.ListItem')) { return }
    $r = $c.BoundingRectangle
    if ($r.IsEmpty -or $r.Width -le 0 -or $r.Height -le 0 -or
        $r.Right -le $Bounds.Left -or $r.Left -ge $Bounds.Right -or
        $r.Bottom -le $Bounds.Top -or $r.Top -ge $Bounds.Bottom) { return }
    $runtime = @($Element.GetRuntimeId())
    if (!$runtime.Count -or $runtime.Count -gt 64 -or $c.AutomationId.Length -gt 240) { return }
    $p = $null
    $kind = ''; $state = ''
    if ($Element.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern,[ref]$p)) {
        $kind = 'Toggle'; $state = $p.Current.ToggleState.ToString()
        if ($state -eq 'Indeterminate') { return }
    } elseif ($Element.TryGetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern,[ref]$p)) {
        $kind = 'ExpandCollapse'; $state = $p.Current.ExpandCollapseState.ToString()
        if ($state -notin @('Collapsed','Expanded')) { return }
    } elseif ($Element.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern,[ref]$p)) {
        $kind = 'Select'; $state = [string]$p.Current.IsSelected
        if ($p.Current.IsSelected) { return }
    } elseif ($Element.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern,[ref]$p)) {
        $kind = 'Invoke'
    } else { return }
    return [pscustomobject]@{
        Runtime=($runtime -join ','); Name=$c.Name; AutomationId=$c.AutomationId
        Role=$role; Pattern=$kind; State=$state; Element=$Element
    }
}

function Scan-Window($Window) {
    $root = Assert-Window $Window
    $bounds = $root.Current.BoundingRectangle
    if ($bounds.IsEmpty -or $bounds.Width -le 0 -or $bounds.Height -le 0) { throw 'Empty window bounds' }
    $walker = [System.Windows.Automation.TreeWalker]::ControlViewWalker
    $queue = New-Object 'System.Collections.Generic.Queue[object]'
    $queue.Enqueue([pscustomobject]@{ Element=$root; Depth=0 })
    $visited = 0
    while ($queue.Count -gt 0) {
        $node = $queue.Dequeue()
        $visited++
        if ($visited -gt 2500 -or $node.Depth -gt 32) { throw 'Scan limit exceeded; open a smaller view' }
        if ($node.Depth -gt 0) { Read-Control $node.Element $Window $bounds }
        $child = $walker.GetFirstChild($node.Element)
        while ($null -ne $child) {
            if ($visited + $queue.Count -ge 2500) { throw 'Scan limit exceeded; open a smaller view' }
            $queue.Enqueue([pscustomobject]@{ Element=$child; Depth=($node.Depth+1) })
            $child = $walker.GetNextSibling($child)
        }
    }
}

function Invoke-Selected($Window, $Expected) {
    $fresh = @(Scan-Window $Window)
    $row = Find-Exact $fresh $Expected
    $root = Assert-Window $Window
    $again = Read-Control $row.Element $Window $root.Current.BoundingRectangle
    if ($null -eq $again -or !(Same-Control $again $Expected)) { throw 'Control changed before action' }
    $e = $again.Element
    # Invoke exactly once. Failure does NOT imply no side effect; never retry.
    switch ($again.Pattern) {
        'Toggle' {
            $p = $e.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern)
            if ($p.Current.ToggleState.ToString() -cne $again.State) { throw 'Toggle state changed' }
            $p.Toggle()
        }
        'ExpandCollapse' {
            $p = $e.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern)
            if ($p.Current.ExpandCollapseState.ToString() -cne $again.State) { throw 'Menu state changed' }
            if ($again.State -eq 'Collapsed') { $p.Expand() } else { $p.Collapse() }
        }
        'Select' {
            $p = $e.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern)
            if ($p.Current.IsSelected) { throw 'Selection state changed' }
            $p.Select()
        }
        'Invoke' {
            $e.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
        }
        default { throw 'Unsupported control pattern' }
    }
    if (!$BridgeJson) { Write-Host 'One UIA action sent. Verify the effect in the actual player; no success assumed.' }
}

# Fixed JSON bridge for the native page. No stdout except one bounded JSON reply.
function Get-VerifiedSigner($Window) {
    $signature = Get-AuthenticodeSignature -LiteralPath $Window.Path
    if ($signature.Status -ne 'Valid' -or $null -eq $signature.SignerCertificate -or
        $signature.SignerCertificate.Subject -notmatch '(?i)(^|[ ,="])yandex([ ,="]|$)') { return }
    $subject = [string]$signature.SignerCertificate.Subject
    if (Test-Label $subject) { return $subject }
}
function Send-BridgeReply($Reply) {
    [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
    [Console]::Out.WriteLine(($Reply | ConvertTo-Json -Depth 7 -Compress))
}
if ($BridgeJson) {
    try {
        $request = ConvertFrom-Json -InputObject $BridgeJson
        if ($request.kind -eq 'probe') { Send-BridgeReply @{kind='sent'}; return }
        if ($request.kind -eq 'scan') {
            $windows = @(Get-Process | Where-Object {
                (Test-PlayerName $_.ProcessName) -and $_.MainWindowHandle -ne [IntPtr]::Zero
            })
            if ($windows.Count -ne 1) { Send-BridgeReply @{kind='error';code='window'}; return }
            $window = Read-Window $windows[0].Id
            $signer = Get-VerifiedSigner $window
            if (!$signer) { Send-BridgeReply @{kind='error';code='signature'}; return }
            if (!(Test-Label $window.Title) -or $window.Path.Length -gt 2048) {
                Send-BridgeReply @{kind='error';code='window'}; return
            }
            $rows = @(Scan-Window $window)
            if ($rows.Count -gt 200) { Send-BridgeReply @{kind='error';code='too_many'}; return }
            $controls = @($rows | Select-Object Runtime,Name,AutomationId,Role,Pattern,State)
            $identity = @{ Id=$window.Id; Hwnd=$window.Hwnd.ToInt64().ToString();
                Start=$window.Start.ToString(); Path=$window.Path; Title=$window.Title; Signer=$signer }
            Send-BridgeReply @{kind='scan';window=$identity;controls=$controls}
        } elseif ($request.kind -eq 'act') {
            $expected = $request.window
            $window = Read-Window ([int]$expected.Id)
            if ($window.Hwnd.ToInt64().ToString() -cne $expected.Hwnd -or
                $window.Start.ToString() -cne $expected.Start -or $window.Path -cne $expected.Path -or
                $window.Title -cne $expected.Title) { Send-BridgeReply @{kind='error';code='stale'}; return }
            $signer = Get-VerifiedSigner $window
            if (!$signer -or $signer -cne $expected.Signer) { Send-BridgeReply @{kind='error';code='signature'}; return }
            Invoke-Selected $window $request.control
            Send-BridgeReply @{kind='sent'}
        } else { Send-BridgeReply @{kind='error';code='protocol'} }
    } catch {
        # The provider action may have taken effect before an exception.
        # Never retry and never leak a path, account name or exception message.
        Send-BridgeReply @{kind='error';code='failed'}
    }
    return
}

if ($WindowProcessId -eq 0) {
    $windows = @(Get-Process | Where-Object {
        (Test-PlayerName $_.ProcessName) -and $_.MainWindowHandle -ne [IntPtr]::Zero
    })
    if (!$windows.Count) { throw 'Start the official Yandex Music desktop app first' }
    $windows | Select-Object Id,ProcessName,MainWindowTitle | Format-Table -AutoSize | Out-Host
    $WindowProcessId = 0
    if (![int]::TryParse((Read-Host 'Choose player PID'),[ref]$WindowProcessId) -or
        $WindowProcessId -notin @($windows.Id)) { throw 'Invalid window selection' }
}
$window = Read-Window $WindowProcessId
Write-Host ('Selected PID {0}: {1}' -f $window.Id,$window.Title)
Write-Host $window.Path
if ($EnableActions) {
    $signature = Get-AuthenticodeSignature -LiteralPath $window.Path
    if ($signature.Status -ne 'Valid' -or $null -eq $signature.SignerCertificate -or
        $signature.SignerCertificate.Subject -notmatch '(?i)yandex') {
        throw 'Cannot verify a Yandex-signed executable. Inspect mode is still available.'
    }
    if ((Read-Host 'Verify this is your official player. Type ENABLE') -cne 'ENABLE') { return }
}
Write-Host 'Open the relevant player, collection, playlist, or My Wave screen.'
Write-Host 'Commands: scan | scan TEXT | act NUMBER | quit. Scan is read-only.'
$shown = @()
while ($true) {
    $command = Read-Host 'music-uia'
    if ($command -eq 'quit') { break }
    try {
        if ($command -match '^scan(?: (.*))?$') {
            $filter = if ($Matches.ContainsKey(1)) { [string]$Matches[1] } else { '' }
            $shown = @()
            $rows = @(Scan-Window $window)
            $shown = @($rows | Where-Object {
                !$filter -or $_.Name.IndexOf($filter,[StringComparison]::OrdinalIgnoreCase) -ge 0
            })
            if ($shown.Count -gt 200) { $shown = @(); throw 'Too many controls; use scan TEXT to narrow the view' }
            for ($n=0; $n -lt $shown.Count; $n++) {
                $c = $shown[$n]
                Write-Host ('{0}: {1} [{2} {3}]' -f ($n+1),$c.Name,$c.Pattern,$c.State)
            }
            if (!$shown.Count) { Write-Host 'No matching visible actionable controls' }
        } elseif ($command -match '^act ([0-9]{1,3})$') {
            if (!$EnableActions) { throw 'Inspect mode cannot perform actions; restart with -EnableActions' }
            $n = [int]$Matches[1]
            if ($n -lt 1 -or $n -gt $shown.Count) { throw 'Scan and select a displayed number' }
            $expected = $shown[$n-1]
            $shown = @()
            Write-Host ('Selected: {0} [{1} {2}]' -f $expected.Name,$expected.Pattern,$expected.State)
            Write-Host 'Check the current track or playlist in the official window. This may change your account.'
            if ((Read-Host "Type RUN $n to perform this one action") -ceq "RUN $n") {
                Invoke-Selected $window $expected
            }
        } else { Write-Host 'Use scan, scan TEXT, act NUMBER, or quit' }
    } catch {
        $shown = @()
        Write-Warning $_.Exception.Message
        Write-Host 'No automatic retry. Scan again after verifying the player.'
    }
}
