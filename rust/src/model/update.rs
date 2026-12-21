//! Reading a GitHub release: which version it is and what its program file must hash to.
use serde::Deserialize;

pub type Version = (u32, u32, u32);

/// "v1.2.3" or "1.2.3". Anything else is refused, which also keeps a tag safe to put in a URL.
pub fn parse_version(text: &str) -> Option<Version> {
    let mut parts = text.strip_prefix('v').unwrap_or(text).split('.');
    let mut next = || {
        let part = parts.next()?;
        (!part.is_empty() && part.len() <= 9 && part.bytes().all(|b| b.is_ascii_digit())).then(|| part.parse().ok())?
    };
    let version = (next()?, next()?, next()?);
    parts.next().is_none().then_some(version)
}

pub fn is_newer(candidate: Version, current: Version) -> bool {
    candidate > current
}

#[derive(Debug, PartialEq)]
pub struct Release {
    pub version: Version,
    pub tag: String,
    /// SHA-256 of the program file, as GitHub recorded it when the file was uploaded.
    pub sha256: [u8; 32],
}

#[derive(Deserialize)]
struct RawRelease {
    tag_name: Option<String>,
    #[serde(default)]
    assets: Vec<RawAsset>,
}

#[derive(Deserialize)]
struct RawAsset {
    name: Option<String>,
    digest: Option<String>,
}

fn parse_sha256(text: &str) -> Option<[u8; 32]> {
    let hex = text.strip_prefix("sha256:")?;
    if hex.len() != 64 || !hex.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// The body of GitHub's "latest release" answer. Err says what is wrong with it, for the log.
pub fn parse_release(json: &str, asset_name: &str) -> Result<Release, String> {
    let raw: RawRelease = serde_json::from_str(json).map_err(|e| format!("the release information is not readable: {e}"))?;
    let tag = raw.tag_name.ok_or("the release information names no version")?;
    let version = parse_version(&tag).ok_or_else(|| format!("the release tag {tag:?} is not a version"))?;
    let asset = raw
        .assets
        .iter()
        .find(|a| a.name.as_deref() == Some(asset_name))
        .ok_or_else(|| format!("release {tag} has no {asset_name}"))?;
    let sha256 = asset
        .digest
        .as_deref()
        .and_then(parse_sha256)
        .ok_or_else(|| format!("release {tag} gives no SHA-256 for {asset_name}, so the download could not be checked"))?;
    Ok(Release { version, tag, sha256 })
}
