# MUSIC-08e2a — installed helper image admission (read-only)

The stock NSIS installs to the user's LocalAppData, not the protected Video Tools Program Files directory. Do not copy its privileged ACL/4–6-file contract or trust a writable sibling hash manifest. The future signed build must produce the modern helper first, pin its exact size and SHA-256 inside the host, then verify the exact installer-installed three binaries and upgrade path. A modified host or administrator/same-user process able to replace that host is outside this integrity boundary.

New native-only admission code queries actual Windows build with RtlGetVersion (Win7-era ntdll; no WinRT), rejects pre-1809, accepts only the fixed local-drive sibling akula-music.exe of installed akula-app.exe, checks directory/file types and reparse points, holds root and verified file with deny-write/delete sharing, and streams a bounded size/SHA-256 check using existing sha2. It returns no executable path or launch permission and is currently compiled only by the Windows integration test. The expected identity is synthetic in these tests; the signed release binding does not exist yet. Ancestor checks are not a complete race proof, so final custody through exact CreateProcessW, file/path identity revalidation, private pipe inheritance, supervisor, real PE import audit and installed end-to-end witness remain mandatory before activation. No user-data path, environment override, PATH, shell or network is consulted by admission.

Five Windows tests check actual OS query and build boundary, exact installed sibling/local-drive path and size bounds, verified file write/rename exclusion, wrong/missing/different-size or same-size tampered bytes, and already-open writer rejection. Existing Application Windows music lane executes the native integration test with installed only (not the WinRT music feature). No new packages, workflows, runtime module linkage, installer changes or release. The other active client PR #1204 and statistics PR #1203 are independent; only the existing workflow is edited at non-overlapping lines.

## MUSIC-08e2b — exact suspended image handoff witness

Refactor existing path checks into a narrow module without changing admission behavior. The held root/file now retain their private sibling path. Before CreateProcessW and before resuming the primary thread, compare actual held Windows volume/file IDs with current path objects; check the suspended process image using QueryFullProcessImageNameW, canonical pathname and the same held root/file identities. A fixed invalid argv is supplied to the actual source-built helper, with absolute application name, no shell, no inherited handles, CREATE_SUSPENDED and CREATE_NO_WINDOW. The witness verifies image before resume, holds the original locks across startup and exit, and expects the helper's intentional rejected-argv exit 1 before any media session. Error unwinding terminates an uncompleted child and waits up to two seconds; normal exit has a ten-second wait limit. No process handle leaves the witness. This is NOT a production launch API or a private IPC connection. Ancestor/drive namespace races, writable per-user host threat boundary, Job Object hard-kill cleanup, restricted pipe inheritance and signed digest binding remain explicit release gates. Three new tests: same-byte different file identity rejected; invalid PE cannot create a child and releases pins; actual source-built helper startup/lock witness (required hosted Windows CI, ignored in normal local test runs). Existing five admission tests retained, existing workflow reused. No new dependencies, runtime linkage or package changes.

## MUSIC-08f3b2a — ancestor directory custody

In the existing installed-only launch witness, hold ordinary ancestor directory
handles from the drive root to the parent of the install root before admitting
the fixed helper. Deny delete sharing while allowing unrelated read/write access;
retain these handles alongside the existing install-root and verified EXE pins.
Reopen and compare stable file identities before process creation and before
resuming the verified image, with the existing reparse/type checks. Bound the
ancestor chain to 128 handles. Two Windows tests cover ancestor rename exclusion,
unrelated sibling writes and lock release, and refusal when DELETE access is
already held. Existing real helper lifecycle tests use the same path guard.
This does not prove custody against DOS-device/volume remapping, in-place
reparse mutation under another access path, or a malicious process already
controlling the host. Still test-only: release digest binding, process-wide
inheritance coordination, production launch and installer integration remain.
