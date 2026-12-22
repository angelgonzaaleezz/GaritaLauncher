use anyhow::{anyhow, bail, Context, Result};
use reqwest::blocking::Client;
use serde_json::Value;
use sha1::{Digest, Sha1};
use sha2::{Sha256, Sha512};
use std::{
    fs,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    time::Duration,
};

pub fn http() -> Result<Client> {
    Ok(Client::builder()
        .user_agent(concat!(
            "AnggoLabs/GaritaLauncher/",
            env!("CARGO_PKG_VERSION")
        ))
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(180))
        .build()?)
}
pub fn get_json(client: &Client, url: &str) -> Result<Value> {
    Ok(client.get(url).send()?.error_for_status()?.json()?)
}
pub fn read_json(path: &Path) -> Result<Value> {
    Ok(serde_json::from_reader(
        fs::File::open(path).with_context(|| format!("Reading {}", path.display()))?,
    )?)
}
pub fn write_json(path: &Path, value: &Value) -> Result<()> {
    write_atomic(path, &serde_json::to_vec_pretty(value)?)
}
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    let dir = path.parent().context("Missing parent")?;
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(data)?;
    tmp.persist(path)?;
    Ok(())
}
pub fn string<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value[key]
        .as_str()
        .ok_or_else(|| anyhow!("Missing metadata field: {key}"))
}
pub fn safe_join(root: &Path, relative: &str) -> Result<PathBuf> {
    if relative.is_empty()
        || relative.contains('\\')
        || relative.contains(':')
        || relative.contains('\0')
    {
        bail!("Invalid path: {relative}");
    }
    let path = Path::new(relative);
    if path
        .components()
        .any(|c| !matches!(c, Component::Normal(_)))
    {
        bail!("Unsafe path: {relative}");
    }
    let mut target = root.to_path_buf();
    for component in path.components() {
        target.push(component);
        if fs::symlink_metadata(&target).is_ok_and(|m| m.file_type().is_symlink()) {
            bail!("Symbolic link in destination: {}", target.display());
        }
    }
    Ok(target)
}
pub fn digest(path: &Path, algorithm: &str) -> Result<String> {
    let mut file = fs::File::open(path)?;
    let mut bytes = [0; 65536];
    macro_rules! hash {
        ($ty:ty) => {{
            let mut hasher = <$ty>::new();
            loop {
                let n = file.read(&mut bytes)?;
                if n == 0 {
                    break;
                }
                hasher.update(&bytes[..n]);
            }
            format!("{:x}", hasher.finalize())
        }};
    }
    Ok(match algorithm {
        "sha1" => hash!(Sha1),
        "sha256" => hash!(Sha256),
        "sha512" => hash!(Sha512),
        _ => bail!("Unsupported checksum"),
    })
}
pub fn verified_file(path: &Path, hash: Option<(&str, &str)>, size: Option<u64>) -> Result<bool> {
    if !path.is_file() || size.is_some_and(|s| fs::metadata(path).map_or(true, |m| m.len() != s)) {
        return Ok(false);
    }
    Ok(match hash {
        Some((algorithm, expected)) => digest(path, algorithm)?.eq_ignore_ascii_case(expected),
        None => size.is_some(),
    })
}
pub fn download(
    client: &Client,
    url: &str,
    path: &Path,
    hash: Option<(&str, &str)>,
    size: Option<u64>,
) -> Result<()> {
    download_mode(client, url, path, hash, size, false)
}
pub fn download_mode(
    client: &Client,
    url: &str,
    path: &Path,
    hash: Option<(&str, &str)>,
    size: Option<u64>,
    offline: bool,
) -> Result<()> {
    if !url.starts_with("https://") {
        bail!("Downloads require HTTPS");
    }
    if verified_file(path, hash, size)? {
        return Ok(());
    }
    if offline {
        bail!("Missing or damaged offline file: {}", path.display());
    }
    let dir = path.parent().context("Missing download directory")?;
    fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    let mut response = client.get(url).send()?.error_for_status()?;
    if response.url().scheme() != "https" {
        bail!("Insecure download redirect");
    }
    std::io::copy(&mut response, &mut file)?;
    file.flush()?;
    if size.is_some_and(|s| file.as_file().metadata().map_or(true, |m| m.len() != s)) {
        bail!("Incorrect file size: {url}");
    }
    if let Some((alg, expected)) = hash {
        if !digest(file.path(), alg)?.eq_ignore_ascii_case(expected) {
            bail!("Checksum mismatch: {url}");
        }
    }
    file.persist(path)?;
    Ok(())
}
pub fn extract_zip(source: &Path, root: &Path, prefix: &str) -> Result<()> {
    let mut zip = zip::ZipArchive::new(fs::File::open(source)?)?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let Some(name) = entry.name().strip_prefix(prefix) else {
            continue;
        };
        let name = name.trim_end_matches('/').to_owned();
        if name.is_empty() {
            continue;
        }
        if entry.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000) {
            bail!("Archive contains symbolic links");
        }
        let target = safe_join(root, &name)?;
        if entry.is_dir() {
            fs::create_dir_all(target)?;
        } else {
            fs::create_dir_all(target.parent().context("Invalid archive entry")?)?;
            let mut file = fs::File::create(&target)?;
            std::io::copy(&mut entry, &mut file)?;
            #[cfg(unix)]
            if let Some(mode) = entry.unix_mode() {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&target, fs::Permissions::from_mode(mode & 0o777))?;
            }
        }
    }
    Ok(())
}
pub fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    if !from.exists() {
        return Ok(());
    }
    fs::create_dir_all(to)?;
    for item in fs::read_dir(from)? {
        let item = item?;
        let kind = item.file_type()?;
        let dest = to.join(item.file_name());
        if kind.is_dir() {
            copy_tree(&item.path(), &dest)?;
        } else if kind.is_file() {
            fs::copy(item.path(), dest)?;
        }
    }
    Ok(())
}
pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}
