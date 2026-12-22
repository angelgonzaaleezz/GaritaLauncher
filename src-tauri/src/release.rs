use crate::util::{download, http};
use anyhow::{bail, Context, Result};
use serde::Serialize;
use serde_json::Value;
use std::{path::Path, time::Duration};

const REPOSITORY: &str = "https://github.com/angelgonzaaleezz/GaritaLauncher";
const LATEST: &str = "https://api.github.com/repos/angelgonzaaleezz/GaritaLauncher/releases/latest";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseAsset {
    pub name: String,
    pub size: u64,
    pub sha256: String,
    #[serde(skip)]
    url: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseInfo {
    pub current: &'static str,
    pub latest: String,
    pub available: bool,
    pub assets: Vec<ReleaseAsset>,
}

fn version(value: &str) -> Option<[u64; 3]> {
    let parts: Vec<_> = value.trim_start_matches('v').split('.').collect();
    if parts.len() != 3 {
        return None;
    }
    Some([
        parts[0].parse().ok()?,
        parts[1].parse().ok()?,
        parts[2].parse().ok()?,
    ])
}

fn supported_asset(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let extension = match std::env::consts::OS {
        "linux" => name.ends_with(".appimage") || name.ends_with(".deb"),
        "windows" => name.ends_with(".msi") || name.ends_with(".exe"),
        "macos" => name.ends_with(".dmg"),
        _ => false,
    };
    let architecture = match std::env::consts::ARCH {
        "x86_64" => ["amd64", "x64", "x86_64", "universal"]
            .iter()
            .any(|a| name.contains(a)),
        "aarch64" => ["arm64", "aarch64", "universal"]
            .iter()
            .any(|a| name.contains(a)),
        _ => false,
    };
    extension && architecture
}

fn parse_release(data: &Value) -> Result<ReleaseInfo> {
    let current = env!("CARGO_PKG_VERSION");
    let tag = data["tag_name"]
        .as_str()
        .context("Release has no version")?;
    let latest = version(tag).context("Invalid release version")?;
    let available = data["draft"] != true
        && data["prerelease"] != true
        && latest > version(current).context("Invalid launcher version")?;
    let prefix = format!("{REPOSITORY}/releases/download/{tag}/");
    let assets = data["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|asset| {
            let name = asset["name"].as_str()?;
            let url = asset["browser_download_url"].as_str()?;
            let sha256 = asset["digest"].as_str()?.strip_prefix("sha256:")?;
            if !supported_asset(name)
                || !url.starts_with(&prefix)
                || sha256.len() != 64
                || !sha256.bytes().all(|b| b.is_ascii_hexdigit())
                || asset["state"] != "uploaded"
            {
                return None;
            }
            Some(ReleaseAsset {
                name: name.into(),
                size: asset["size"].as_u64()?,
                sha256: sha256.into(),
                url: url.into(),
            })
        })
        .collect();
    Ok(ReleaseInfo {
        current,
        latest: tag.trim_start_matches('v').into(),
        available,
        assets,
    })
}

pub fn check() -> Result<Option<ReleaseInfo>> {
    let response = http()?
        .get(LATEST)
        .timeout(Duration::from_secs(15))
        .send()?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    Ok(Some(parse_release(&response.error_for_status()?.json()?)?))
}

pub fn download_update(name: &str, path: &Path) -> Result<()> {
    let release = check()?.context("No published release is available")?;
    if !release.available {
        bail!("The launcher is already up to date");
    }
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name == name)
        .context("The selected installer has no verified release digest")?;
    download(
        &http()?,
        &asset.url,
        path,
        Some(("sha256", &asset.sha256)),
        Some(asset.size),
    )?;
    #[cfg(unix)]
    if asset.name.ends_with(".AppImage") {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = std::fs::metadata(path)?.permissions();
        permissions.set_mode(permissions.mode() | 0o100);
        std::fs::set_permissions(path, permissions)?;
    }
    Ok(())
}

pub fn open_releases() -> Result<()> {
    open::that(format!("{REPOSITORY}/releases"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detects_only_new_stable_releases() {
        let data =
            serde_json::json!({"tag_name":"v99.0.0","draft":false,"prerelease":false,"assets":[]});
        assert!(parse_release(&data).unwrap().available);
        let mut preview = data.clone();
        preview["prerelease"] = true.into();
        assert!(!parse_release(&preview).unwrap().available);
        assert!(
            !parse_release(&serde_json::json!({"tag_name":"v0.1.0"}))
                .unwrap()
                .available
        );
    }
}
