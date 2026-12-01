# MUSIC-13b / MUSIC-14a — official desktop client controls

The direct anonymous catalog witness returned HTTP 451. Do not retry through a
different network or copy a client OAuth identity. Windows GSMTC does not
expose likes, account playlists or recommendation actions. The official
desktop client has those controls; Windows UI Automation may expose their
semantic actions.

## Use on the owner's Windows 10/11 PC

Start the official desktop client, sign in there, and start music. From the
repository root, use Windows PowerShell 5.1:

```powershell
powershell.exe -NoProfile -STA -File .\modules\music\wasapi-lab\scripts\yandex-ui-controls.ps1
```

Select the exact desktop player PID. Open the player, collection, playlists,
or My Wave in the official client. Type `scan` or `scan TEXT` (the accessible
label may be Russian or English). The list shows visible enabled buttons,
menu items, tabs and other supported controls with semantic patterns and
current states. No account data, text input values, cookies or credentials
are read. No full tree is written to disk.

To explicitly enable actions, restart with `-EnableActions`:

```powershell
powershell.exe -NoProfile -STA -File .\modules\music\wasapi-lab\scripts\yandex-ui-controls.ps1 -EnableActions
```

A valid Yandex Authenticode signature and explicit consent are required.
Select a displayed control with `act NUMBER`; verify the intended track or
playlist in the real client, then type `RUN NUMBER`. Only one semantic
Invoke, Toggle, Select, Expand or Collapse is requested. Re-enumeration
requires the same PID/start time/HWND/path, RuntimeId, label, AutomationId,
role, pattern and state. No coordinate click, SendInput, automatic retry,
provider calls, or background monitoring. Open menus manually or with
explicit action and rescan; choose the specific playlist by its actual
accessible name. Verify the effect in the official player, especially
likes and playlist membership. To start My Wave, navigate to the official
screen, scan and choose its actual accessible start button.

The script is intentionally fail-closed on unsupported process names,
signatures, cross-process child controls, missing patterns, stale controls,
ambiguous identity, scan bounds, or unavailable UIA. UIA calls are synchronous
and may hang; terminate this separate diagnostic if necessary. The track may
change between a user's verification and action; this tool does not prove a
specific provider item ID. UIA acknowledgement does not prove a successful
account update. Do not use the action mode on an unverified window. Real
client pattern names and accessibility remain unverified; browser clients
are deliberately unsupported.

The existing required Windows music contract runs the script's offline
SelfTest for name/label/state and stale/ambiguous selection fences. That
is not a live UIA or account witness. The native Music window now includes an experimental collection/My Wave page.
It embeds the same fixed script and sends explicit scan/action requests to the
system Windows PowerShell, without copying scripts to disk or requiring another
installed EXE. The UI never waits for a provider call. One job-contained child
and bounded JSON response at a time; close cancels, 12-second child deadline,
no automatic mutation/retry, and no credentials. It accepts one verified signed
player window, lists unique visible action labels, and requires a separate
confirmation showing title, signer, label and current state. After invocation,
verify the real result in the official client. Opening the collection page and
a successful send acknowledgement each admit one read-only scan while that
page is active; a failed/uncertain action never schedules another action or
scan. The acknowledgement remains visible independently of refresh errors.
All/Likes/Playlists/My Wave are local label filters, not provider capabilities:
unclassified unique rows remain visible under All, and ambiguous rows remain
unavailable everywhere. Actual labels and state are displayed in readable
localized form; the exact original selection is revalidated by the same bridge.
Media playback/history retain their existing controller. The fixed offline request is exercised in the native
Windows contract. Real player availability and account actions remain untested.
No additional dependency or IPC version, no new installer component.

Sources:
- https://yandex.ru/support/music/ru/collection/likes-and-dislikes
- https://yandex.ru/support/music/ru/collection/playlists-and-uploading
- https://yandex.ru/support/music/ru/my-wave-and-recommendation
- https://learn.microsoft.com/en-us/dotnet/api/system.windows.automation.invokepattern
- https://learn.microsoft.com/en-us/dotnet/api/system.windows.automation.togglepattern
