//! RELEASE-SIGNED-ADMISSION-01: typed Akula candidate admission.
//!
//! A *signed manifest* must bind version, source, cargo lock, platform,
//! expected filename, SHA-256 and size of the exact candidate bytes.
//! This module cannot publish anything while the Akula publisher trust root
//! is unset and the release channel remains disabled.
//!
//! It is deliberately not yet connected to apply(): future work must also
//! couple the verified candidate to the OS transaction and a startup ACK.

use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::{PUBLIC_KEY, channel_ready, verify};

const MAX_MANIFEST_BYTES: usize = 64 * 1024;
const MAX_LINUX_IMAGE_BYTES: usize = 512 * 1024 * 1024;
const TARGET_LINUX_APPIMAGE: &str = "linux-x86_64-appimage";
const TARGET_WINDOWS_NSIS: &str = "windows-x86_64";
const MAX_WINDOWS_INSTALLER_BYTES: u64 = 512 * 1024 * 1024;

fn hold(why: &str) -> String {
    format!("AKULA_SIGNED_CANDIDATE_HOLD: {why}")
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SignedManifest {
    schema: u8,
    product: String,
    version: String,
    source_commit: String,
    cargo_lock_sha256: String,
    artifacts: PlatformArtifacts,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PlatformArtifacts {
    // A protected single-OS publisher run may sign only artifacts it built.
    // Never require synthetic digests for another OS. The selected platform
    // is mandatory below; every present entry remains strictly validated.
    #[serde(rename = "windows-x86_64", default)]
    windows: Option<Artifact>,
    #[serde(rename = "linux-x86_64-appimage", default)]
    appimage: Option<Artifact>,
    #[serde(rename = "linux-x86_64-deb", default)]
    deb: Option<Artifact>,
    #[serde(rename = "linux-x86_64-rpm", default)]
    rpm: Option<Artifact>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Artifact {
    filename: String,
    sha256: String,
    size: u64,
}

/// This type has private fields and no public unchecked constructor.
/// Do not replace it with Vec<u8> at the filesystem transaction boundary.
#[derive(Debug)]
pub(crate) struct SignedCandidate {
    bytes: Vec<u8>,
    version: String,
    source_commit: String,
    sha256: String,
}

impl SignedCandidate {
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Bytes leave the sealed candidate only for the legacy UI handoff,
    /// whose Windows apply entrypoint still refuses installation. The final
    /// transaction boundary must receive SignedCandidate, never this Vec.
    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    pub(crate) fn version(&self) -> &str {
        &self.version
    }

    pub(crate) fn source_commit(&self) -> &str {
        &self.source_commit
    }

    pub(crate) fn sha256(&self) -> &str {
        &self.sha256
    }

    /// Rehash the exact staged Linux inode under the updater's OS lock.
    /// Checking a previously downloaded Vec is not enough: the on-disk copy
    /// itself must match the signed byte digest before any rename.
    #[cfg(target_os = "linux")]
    pub(crate) fn verify_staged_file(&self, path: &std::path::Path) -> Result<(), String> {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        // Linux O_NOFOLLOW; refuse the final path being replaced with a link.
        const LINUX_O_NOFOLLOW: i32 = 0o400000;
        let mut handle = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(LINUX_O_NOFOLLOW)
            .open(path)
            .map_err(|e| format!("{}: {e}", hold("cannot open nonlinked staged image")))?;
        let before = handle.metadata().map_err(|e| e.to_string())?;
        let entry = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
        self.verify_staged_authority(&before, &entry)?;
        let (total, digest) = self.hash_staged_file(&mut handle)?;
        let after = handle.metadata().map_err(|e| e.to_string())?;
        let still_named = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
        if total != self.bytes.len() as u64
            || after.len() != total
            || after.ino() != before.ino()
            || after.dev() != before.dev()
            || still_named.ino() != before.ino()
            || still_named.dev() != before.dev()
            || !still_named.file_type().is_file()
        {
            return Err(hold("staged inode changed or was replaced during hashing"));
        }
        let actual: String = digest.finalize().iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if actual != self.sha256 {
            return Err(hold("staged disk bytes differ from signed publisher hash"));
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn verify_staged_authority(&self, before: &std::fs::Metadata, entry: &std::fs::Metadata) -> Result<(), String> {
        use std::os::unix::fs::MetadataExt;
        if !before.is_file()
            || !entry.file_type().is_file()
            || before.nlink() != 1
            || before.ino() != entry.ino()
            || before.dev() != entry.dev()
            || before.len() != self.bytes.len() as u64
        {
            return Err(hold("staged file authority/type/size mismatch"));
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn hash_staged_file(&self, handle: &mut impl std::io::Read) -> Result<(u64, Sha256), String> {
        let mut digest = Sha256::new();
        let mut total = 0u64;
        let mut block = [0u8; 65536];
        loop {
            let read = handle.read(&mut block).map_err(|e| e.to_string())?;
            if read == 0 {
                break;
            }
            total = total.checked_add(read as u64)
                .ok_or_else(|| hold("staged image length overflow"))?;
            if total > self.bytes.len() as u64 {
                return Err(hold("staged image grew while hashing"));
            }
            digest.update(&block[..read]);
        }
        Ok((total, digest))
    }
}

fn digest_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn valid_hex(value: &str, count: usize) -> bool {
    value.len() == count
        && value.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

fn numeric_version(value: &str) -> Result<[u32; 3], String> {
    if value.is_empty() || value.len() > 32 {
        return Err(hold("invalid version"));
    }
    let parts: Vec<_> = value.split('.').collect();
    if parts.len() != 3 {
        return Err(hold("only three-part stable versions are approved"));
    }
    let mut version = [0u32; 3];
    for (i, part) in parts.into_iter().enumerate() {
        if part.is_empty()
            || part.len() > 10
            || (part.starts_with('0') && part.len() > 1)
            || !part.bytes().all(|c| c.is_ascii_digit())
        {
            return Err(hold("ambiguous or nonnumeric version"));
        }
        version[i] = part.parse().map_err(|_| hold("version overflow"))?;
    }
    Ok(version)
}

// Every PRESENT signed platform must have usable, bounded, unambiguous
// metadata; absent platforms are not claimed by a single-platform build.
// A client must reject absence of its own required signed artifact.
const MAX_RELEASE_ARTIFACT_BYTES: u64 = 1024 * 1024 * 1024;

fn validate_auxiliary_asset(
    item: &Artifact,
    expected: &str,
    platform: &str,
) -> Result<(), String> {
    if item.filename != expected
        || !valid_hex(&item.sha256, 64)
        || item.size == 0
        || item.size > MAX_RELEASE_ARTIFACT_BYTES
    {
        return Err(hold(&format!("invalid signed {platform} artifact identity")));
    }
    Ok(())
}

fn validate_windows_asset(item: &Artifact, version: &str) -> Result<(), String> {
    let prefix = format!("Akula_{version}_");
    let variant = item.filename.strip_prefix(&prefix)
        .and_then(|name| name.strip_suffix("-setup.exe"))
        .ok_or_else(|| hold("invalid signed Windows artifact filename"))?;
    if variant.is_empty()
        || !variant.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        || !valid_hex(&item.sha256, 64)
        || item.size == 0
        || item.size > MAX_WINDOWS_INSTALLER_BYTES
    {
        return Err(hold("invalid signed Windows artifact identity"));
    }
    Ok(())
}

/// Authenticated offer metadata; not a filesystem write grant.
/// In particular, a Windows NSIS offer is installer_required, never an
/// authorization to run the legacy in-place updater.
#[derive(Clone, Debug)]
pub(super) struct VerifiedOffer {
    pub(super) version: String,
    pub(super) filename: String,
    pub(super) sha256: String,
    pub(super) size: u64,
    pub(super) source_commit: String,
}

/// Parse a manifest only after its exact raw bytes have been authenticated.
/// This structural helper is also used by the byte-level admission tests;
/// it never verifies a signature on its own.
fn inspect_offer_authenticated(
    raw: &[u8],
    expected_platform: &str,
    running_version: &str,
) -> Result<Option<VerifiedOffer>, String> {
    if raw.is_empty() || raw.len() > MAX_MANIFEST_BYTES {
        return Err(hold("signed manifest size limit"));
    }
    if expected_platform != TARGET_LINUX_APPIMAGE && expected_platform != TARGET_WINDOWS_NSIS {
        return Err(hold("unsupported or unexpected platform for automatic apply"));
    }
    let manifest: SignedManifest = serde_json::from_slice(raw)
        .map_err(|_| hold("ambiguous, malformed or unknown-field manifest"))?;
    if manifest.schema != 1 || manifest.product != "Akula" {
        return Err(hold("wrong product or schema"));
    }
    if !valid_hex(&manifest.source_commit, 40)
        || !valid_hex(&manifest.cargo_lock_sha256, 64)
    {
        return Err(hold("invalid source or lock provenance"));
    }

    let next = numeric_version(&manifest.version)?;
    let current = numeric_version(running_version)?;
    if next < current {
        return Err(hold("release is not strictly newer than the installed version"));
    }

    validate_present_artifacts(&manifest)?;
    let asset = select_expected_asset(&manifest, expected_platform)?;
    if next == current {
        return Ok(None);
    }
    Ok(Some(VerifiedOffer {
        version: manifest.version.clone(),
        filename: asset.filename.clone(),
        sha256: asset.sha256.clone(),
        size: asset.size,
        source_commit: manifest.source_commit.clone(),
    }))
}

fn validate_present_artifacts(manifest: &SignedManifest) -> Result<(), String> {
    // A signed Windows-only candidate may omit unbuilt Linux artifacts.
    // Nevertheless, reject malformed cross-platform entries if they appear.
    if let Some(item) = &manifest.artifacts.windows {
        validate_windows_asset(item, &manifest.version)?;
    }
    if let Some(item) = &manifest.artifacts.appimage {
        validate_auxiliary_asset(
            item,
            &format!("akula-app_{}_x86_64.AppImage", manifest.version),
            "AppImage",
        )?;
        if item.size > MAX_LINUX_IMAGE_BYTES as u64 {
            return Err(hold("invalid signed AppImage artifact size"));
        }
    }
    if let Some(item) = &manifest.artifacts.deb {
        validate_auxiliary_asset(
            item,
            &format!("Akula_{}_amd64.deb", manifest.version),
            "DEB",
        )?;
    }
    if let Some(item) = &manifest.artifacts.rpm {
        validate_auxiliary_asset(
            item,
            &format!("Akula-{}-1.x86_64.rpm", manifest.version),
            "RPM",
        )?;
    }
    Ok(())
}

fn select_expected_asset<'a>(manifest: &'a SignedManifest, expected_platform: &str) -> Result<&'a Artifact, String> {
    let (asset, expected_name, budget) = if expected_platform == TARGET_WINDOWS_NSIS {
        (
            manifest.artifacts.windows.as_ref()
                .ok_or_else(|| hold("required signed Windows artifact missing"))?,
            format!("Akula_{}_x64-setup.exe", manifest.version),
            MAX_WINDOWS_INSTALLER_BYTES,
        )
    } else {
        (
            manifest.artifacts.appimage.as_ref()
                .ok_or_else(|| hold("required signed AppImage artifact missing"))?,
            format!("akula-app_{}_x86_64.AppImage", manifest.version),
            MAX_LINUX_IMAGE_BYTES as u64,
        )
    };
    if asset.filename != expected_name {
        return Err(hold("signed platform filename does not identify the approved Akula installer"));
    }
    if !valid_hex(&asset.sha256, 64) || asset.size == 0 || asset.size > budget {
        return Err(hold("signed asset hash format, size or budget mismatch"));
    }
    Ok(asset)
}

/// Never use this without prior signature verification. Used only after the
/// Minisign gate in admit_with_trusted_key or within synthetic unit fixtures.
fn inspect_authenticated(
    raw: &[u8],
    bytes: &[u8],
    expected_platform: &str,
    running_version: &str,
) -> Result<(String, String, String), String> {
    let offer = inspect_offer_authenticated(raw, expected_platform, running_version)?
        .ok_or_else(|| hold("release is not strictly newer than the installed version"))?;
    if offer.size != bytes.len() as u64 {
        return Err(hold("signed asset hash format, size or budget mismatch"));
    }
    if digest_hex(bytes) != offer.sha256 {
        return Err(hold("downloaded bytes are not the signed platform asset"));
    }
    Ok((offer.version, offer.source_commit, offer.sha256))
}

/// The sole positive metadata-checking routine (the key is injectable ONLY
/// within this private module, for real ephemeral Minisign CI fixtures).
fn signed_offer_with_trusted_key(
    manifest: &[u8],
    signature: &str,
    key: &str,
    platform: &str,
    current: &str,
) -> Result<Option<VerifiedOffer>, String> {
    if key.is_empty() {
        return Err(hold("Akula publisher key is not installed"));
    }
    verify(manifest, signature, key)
        .map_err(|_| hold("signed manifest publisher authentication failed"))?;
    inspect_offer_authenticated(manifest, platform, current)
}

/// A production metadata offer has neither a caller-provided trust key nor a
/// caller-provided platform/version. The release channel remains HOLD.
pub(super) fn offer(manifest: &[u8], signature: &str) -> Result<Option<VerifiedOffer>, String> {
    if !channel_ready() || PUBLIC_KEY.is_empty() {
        return Err(hold("Akula signed-release channel remains disabled"));
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        signed_offer_with_trusted_key(
            manifest, signature, PUBLIC_KEY,
            TARGET_WINDOWS_NSIS, env!("CARGO_PKG_VERSION"),
        )
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        signed_offer_with_trusted_key(
            manifest, signature, PUBLIC_KEY,
            TARGET_LINUX_APPIMAGE, env!("CARGO_PKG_VERSION"),
        )
    }
    #[cfg(not(any(
        all(target_os = "windows", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "x86_64"),
    )))]
    {
        let _ = (manifest, signature);
        Err(hold("no signed updater format for this OS/architecture"))
    }
}

fn admit_with_trusted_key(
    manifest: &[u8],
    manifest_signature: &str,
    payload: Vec<u8>,
    key: &str,
    platform: &str,
    current: &str,
) -> Result<SignedCandidate, String> {
    if key.is_empty() {
        return Err(hold("Akula publisher key is not installed"));
    }
    // Verify the exact downloaded manifest bytes BEFORE trusting even its
    // version or URLs. A signature on package bytes alone cannot authenticate
    // platform/version metadata.
    verify(manifest, manifest_signature, key)
        .map_err(|_| hold("signed manifest publisher authentication failed"))?;
    let (version, source_commit, sha256) =
        inspect_authenticated(manifest, &payload, platform, current)?;
    Ok(SignedCandidate { bytes: payload, version, source_commit, sha256 })
}

/// The only production admission entrypoint. No caller-supplied public key,
/// platform or version floor is accepted.
pub(super) fn admit(
    manifest: &[u8],
    signature: &str,
    payload: Vec<u8>,
) -> Result<SignedCandidate, String> {
    if !channel_ready() || PUBLIC_KEY.is_empty() {
        return Err(hold("Akula signed-release channel remains disabled"));
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        admit_with_trusted_key(
            manifest, signature, payload, PUBLIC_KEY,
            TARGET_LINUX_APPIMAGE, env!("CARGO_PKG_VERSION"),
        )
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        admit_with_trusted_key(
            manifest, signature, payload, PUBLIC_KEY,
            TARGET_WINDOWS_NSIS, env!("CARGO_PKG_VERSION"),
        )
    }
    #[cfg(not(any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "x86_64"),
    )))]
    {
        let _ = (manifest, signature, payload);
        Err(hold("only Windows NSIS or Linux x86_64 AppImage admission is supported"))
    }
}

#[cfg(test)]
#[path = "signed_candidate_tests.rs"]
mod tests;
