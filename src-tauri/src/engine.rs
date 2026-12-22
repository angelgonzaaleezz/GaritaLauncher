use crate::{
    auth::LaunchAccount,
    storage::{AccountMode, Profile, Store},
    util::*,
};
use anyhow::{bail, Context, Result};
use reqwest::blocking::Client;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
pub type Progress<'a> = &'a (dyn Fn(&str, usize, usize) + Sync);

pub fn versions(store: &Store) -> Result<Value> {
    let path = store.root.join("manifest.json");
    match get_json(&http()?, MANIFEST) {
        Ok(value) => {
            write_json(&path, &value)?;
            Ok(value)
        }
        Err(e) => read_json(&path).context(e),
    }
}
pub fn loader_versions(version: &str, loader: &str) -> Result<Vec<String>> {
    let client = http()?;
    match loader {
        "vanilla" => Ok(vec![]),
        "fabric" => {
            let value = get_json(
                &client,
                &format!("https://meta.fabricmc.net/v2/versions/loader/{version}"),
            )?;
            Ok(value
                .as_array()
                .context("Invalid Fabric response")?
                .iter()
                .filter_map(|v| v["loader"]["version"].as_str().map(str::to_owned))
                .collect())
        }
        "forge" => {
            let value = get_json(
                &client,
                "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json",
            )?;
            Ok(["recommended", "latest"]
                .iter()
                .filter_map(|label| {
                    value["promos"][format!("{version}-{label}")]
                        .as_str()
                        .map(str::to_owned)
                })
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect())
        }
        "neoforge" => {
            let value = get_json(
                &client,
                "https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/neoforge",
            )?;
            let minor = version.strip_prefix("1.").unwrap_or(version);
            let prefix = if minor.contains('.') {
                format!("{minor}.")
            } else {
                format!("{minor}.0.")
            };
            let mut list = value["versions"]
                .as_array()
                .context("Invalid NeoForge response")?
                .iter()
                .filter_map(Value::as_str)
                .filter(|v| v.starts_with(&prefix) && !v.contains("beta"))
                .map(str::to_owned)
                .collect::<Vec<_>>();
            list.reverse();
            Ok(list)
        }
        _ => bail!("Unsupported loader"),
    }
}
fn os() -> &'static str {
    match std::env::consts::OS {
        "macos" => "osx",
        x => x,
    }
}
fn arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x86_64",
        "aarch64" => "arm64",
        x => x,
    }
}
fn allowed(value: &Value) -> bool {
    let Some(rules) = value["rules"].as_array() else {
        return true;
    };
    let mut result = false;
    for rule in rules {
        let condition = &rule["os"];
        let name = condition["name"].as_str().map_or(true, |v| v == os());
        let architecture = condition["arch"].as_str().map_or(true, |v| {
            v == arch() || (v == "aarch64" && arch() == "arm64") || (v == "x86" && arch() == "x86")
        });
        let version = condition["version"].as_str().map_or(true, |pattern| {
            let platform = Command::new("uname")
                .arg("-r")
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                .unwrap_or_default();
            regex::Regex::new(pattern).is_ok_and(|r| r.is_match(&platform))
        });
        let features = rule["features"]
            .as_object()
            .map_or(true, |map| map.values().all(|v| v == &Value::Bool(false)));
        if name && architecture && version && features {
            result = rule["action"] == "allow";
        }
    }
    result
}
fn arguments(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|item| {
            if let Some(text) = item.as_str() {
                vec![text.to_owned()]
            } else if allowed(item) {
                if let Some(text) = item["value"].as_str() {
                    vec![text.to_owned()]
                } else {
                    item["value"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                }
            } else {
                vec![]
            }
        })
        .collect()
}
fn artifact(client: &Client, value: &Value, path: &Path, offline: bool) -> Result<()> {
    download_mode(
        client,
        string(value, "url")?,
        path,
        value["sha1"].as_str().map(|s| ("sha1", s)),
        value["size"].as_u64(),
        offline,
    )
}
fn maven_path(name: &str) -> Result<String> {
    let (name, extension) = name.split_once('@').unwrap_or((name, "jar"));
    let parts: Vec<_> = name.split(':').collect();
    if !(3..=4).contains(&parts.len()) || parts.iter().any(|p| p.is_empty()) {
        bail!("Invalid Maven coordinate: {name}");
    }
    Ok(format!(
        "{}/{}/{}/{}-{}{}.{}",
        parts[0].replace('.', "/"),
        parts[1],
        parts[2],
        parts[1],
        parts[2],
        parts.get(3).map(|p| format!("-{p}")).unwrap_or_default(),
        extension
    ))
}
fn library(client: &Client, root: &Path, lib: &Value, offline: bool) -> Result<Option<PathBuf>> {
    if !allowed(lib) {
        return Ok(None);
    }
    if let Some(path) = lib["downloads"]["artifact"]["path"].as_str() {
        let target = safe_join(&root.join("libraries"), path)?;
        let metadata = &lib["downloads"]["artifact"];
        if metadata["url"].as_str().is_some_and(|u| !u.is_empty()) {
            artifact(client, metadata, &target, offline)?;
        } else if !target.is_file() {
            bail!("Installer library missing: {path}");
        }
        return Ok(Some(target));
    }
    if lib["downloads"].is_object() {
        return Ok(None);
    }
    let path = maven_path(string(lib, "name")?)?;
    let target = safe_join(&root.join("libraries"), &path)?;
    if !target.is_file() {
        if offline {
            bail!("Library unavailable offline: {path}");
        }
        let base = lib["url"]
            .as_str()
            .unwrap_or("https://libraries.minecraft.net/");
        let url = format!("{}/{}", base.trim_end_matches('/'), path);
        let hash = client
            .get(format!("{url}.sha1"))
            .send()?
            .error_for_status()?
            .text()?;
        let checksum = hash
            .split_whitespace()
            .next()
            .context("Missing Maven checksum")?;
        download(client, &url, &target, Some(("sha1", checksum)), None)?;
    }
    Ok(Some(target))
}
fn java_major(path: &Path) -> Option<u32> {
    let output = Command::new(path).arg("-version").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let content = String::from_utf8_lossy(&output.stderr);
    let version = content.split('"').nth(1)?;
    let value = version.strip_prefix("1.").unwrap_or(version);
    value.split(['.', '-', '+']).next()?.parse().ok()
}
fn java_binary(root: &Path) -> Option<PathBuf> {
    let bin = if cfg!(windows) { "java.exe" } else { "java" };
    for candidate in [
        root.join("bin").join(bin),
        root.join("Contents/Home/bin").join(bin),
    ] {
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}
pub fn java_path(store: &Store, major: u32, progress: Progress, offline: bool) -> Result<PathBuf> {
    let settings = store.settings()?;
    let mut candidates = vec![];
    if !settings.java.is_empty() {
        candidates.push(PathBuf::from(settings.java));
    }
    if let Some(path) = std::env::var_os("JAVA_HOME") {
        if let Some(p) = java_binary(Path::new(&path)) {
            candidates.push(p);
        }
    }
    candidates.push(PathBuf::from("java"));
    let runtimes = store.root.join("java");
    let managed = runtimes.join(major.to_string());
    for parent in [
        &managed,
        Path::new("/usr/lib/jvm"),
        Path::new("/Library/Java/JavaVirtualMachines"),
    ] {
        if let Ok(entries) = fs::read_dir(parent) {
            for e in entries.flatten() {
                if let Some(p) = java_binary(&e.path()) {
                    candidates.push(p);
                }
            }
        }
    }
    if let Some(path) = candidates
        .into_iter()
        .find(|p| java_major(p) == Some(major))
    {
        return Ok(path);
    }
    if offline {
        bail!("Compatible Java {major} is unavailable offline");
    }
    progress(&format!("Java {major}"), 0, 1);
    let client = http()?;
    let java_os = if os() == "osx" { "mac" } else { os() };
    let java_arch = if arch() == "x86_64" {
        "x64"
    } else if arch() == "arm64" {
        "aarch64"
    } else {
        arch()
    };
    let assets=get_json(&client,&format!("https://api.adoptium.net/v3/assets/latest/{major}/hotspot?architecture={java_arch}&image_type=jre&os={java_os}&vendor=eclipse"))?;
    let package = &assets[0]["binary"]["package"];
    fs::create_dir_all(&runtimes)?;
    let stage = tempfile::tempdir_in(&runtimes)?;
    let archive = stage.path().join("runtime");
    download(
        &client,
        string(package, "link")?,
        &archive,
        Some(("sha256", string(package, "checksum")?)),
        package["size"].as_u64(),
    )?;
    let extracted = stage.path().join("extracted");
    fs::create_dir_all(&extracted)?;
    if string(package, "name")?.ends_with(".zip") {
        extract_zip(&archive, &extracted, "")?;
    } else {
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(fs::File::open(&archive)?));
        for entry in tar.entries()? {
            let mut e = entry?;
            if !e.unpack_in(&extracted)? {
                bail!("Unsafe Java archive");
            }
        }
    }
    if managed.exists() {
        bail!("Managed Java directory is invalid; remove it or configure Java manually");
    }
    fs::rename(&extracted, &managed)?;
    for item in fs::read_dir(&managed)? {
        if let Some(path) = java_binary(&item?.path()) {
            if java_major(&path) == Some(major) {
                progress("Java", 1, 1);
                return Ok(path);
            }
        }
    }
    bail!("Java installation did not contain a compatible executable")
}
fn maven_key(name: &str) -> String {
    let (coordinate, extension) = name.split_once('@').unwrap_or((name, "jar"));
    let parts = coordinate.split(':').collect::<Vec<_>>();
    format!(
        "{}:{}:{}@{}",
        parts.first().unwrap_or(&""),
        parts.get(1).unwrap_or(&""),
        parts.get(3).unwrap_or(&""),
        extension
    )
}
fn merge(base: &Value, extra: &Value) -> Value {
    let mut combined = base.clone();
    if let Some(object) = extra.as_object() {
        for (key, value) in object {
            if !matches!(
                key.as_str(),
                "libraries" | "arguments" | "inheritsFrom" | "downloads" | "jar"
            ) {
                combined[key] = value.clone();
            }
        }
    }
    let mut libs = extra["libraries"].as_array().cloned().unwrap_or_default();
    let coordinates = libs
        .iter()
        .filter_map(|l| l["name"].as_str())
        .map(maven_key)
        .collect::<Vec<_>>();
    for lib in base["libraries"].as_array().into_iter().flatten() {
        if !lib["name"]
            .as_str()
            .is_some_and(|name| coordinates.contains(&maven_key(name)))
        {
            libs.push(lib.clone());
        }
    }
    combined["libraries"] = json!(libs);
    for kind in ["game", "jvm"] {
        let mut args = base["arguments"][kind]
            .as_array()
            .cloned()
            .unwrap_or_default();
        args.extend(
            extra["arguments"][kind]
                .as_array()
                .cloned()
                .unwrap_or_default(),
        );
        if !args.is_empty() {
            combined["arguments"][kind] = json!(args);
        }
    }
    combined
}
fn loader_metadata(
    store: &Store,
    profile: &Profile,
    base: &Value,
    java: &Path,
    client: &Client,
    progress: Progress,
) -> Result<Value> {
    if profile.loader == "vanilla" {
        return Ok(base.clone());
    }
    let loader_version = if profile.loader_version.is_empty() {
        loader_versions(&profile.version, &profile.loader)?
            .into_iter()
            .next()
            .context("No compatible loader")?
    } else {
        profile.loader_version.clone()
    };
    let root = store.root.join("game");
    if profile.loader == "fabric" {
        let metadata = get_json(
            client,
            &format!(
                "https://meta.fabricmc.net/v2/versions/loader/{}/{}/profile/json",
                profile.version, loader_version
            ),
        )?;
        return Ok(merge(base, &metadata));
    }
    let (url, flag) = if profile.loader == "forge" {
        let version = format!("{}-{loader_version}", profile.version);
        (format!("https://maven.minecraftforge.net/net/minecraftforge/forge/{version}/forge-{version}-installer.jar"),"--installClient")
    } else {
        (format!("https://maven.neoforged.net/releases/net/neoforged/neoforge/{loader_version}/neoforge-{loader_version}-installer.jar"),"--install-client")
    };
    let hash = client
        .get(format!("{url}.sha1"))
        .send()?
        .error_for_status()?
        .text()?;
    let installer = root.join("installers").join(format!(
        "{}-{}-{loader_version}.jar",
        profile.loader, profile.version
    ));
    download(
        client,
        &url,
        &installer,
        Some((
            "sha1",
            hash.split_whitespace()
                .next()
                .context("Installer checksum missing")?,
        )),
        None,
    )?;
    let version_json = {
        let mut archive = zip::ZipArchive::new(fs::File::open(&installer)?)?;
        let mut entry = archive
            .by_name("version.json")
            .context("Legacy Forge installer is unsupported")?;
        let mut text = String::new();
        entry.read_to_string(&mut text)?;
        serde_json::from_str::<Value>(&text)?
    };
    let id = string(&version_json, "id")?;
    let directory = safe_join(&root.join("versions"), id)?;
    let metadata_path = directory.join(format!("{id}.json"));
    if !metadata_path.is_file() {
        progress("Mod loader installer", 0, 1);
        let launcher_profiles = root.join("launcher_profiles.json");
        if !launcher_profiles.exists() {
            write_json(
                &launcher_profiles,
                &json!({"profiles":{},"settings":{},"version":3}),
            )?;
        }
        let log = fs::File::create(store.directory(&profile.id)?.join("installer.log"))?;
        let status = Command::new(java)
            .arg("-Djava.awt.headless=true")
            .arg("-jar")
            .arg(&installer)
            .arg(flag)
            .arg(&root)
            .current_dir(&root)
            .stdout(Stdio::from(log.try_clone()?))
            .stderr(Stdio::from(log))
            .status()?;
        if !status.success() || !metadata_path.is_file() {
            bail!("Mod loader installation failed; see installer.log");
        }
    }
    Ok(merge(base, &read_json(&metadata_path)?))
}
pub struct Prepared {
    pub metadata: Value,
    pub java: PathBuf,
    pub root: PathBuf,
    pub classpath: String,
    pub natives: PathBuf,
    pub assets: PathBuf,
}
pub fn prepare(
    store: &Store,
    profile: &Profile,
    progress: Progress,
    offline: bool,
) -> Result<Prepared> {
    let root = store.root.join("game");
    let client = http()?;
    let version = &profile.version;
    let version_dir = safe_join(&root.join("versions"), version)?;
    let base_path = version_dir.join(format!("{version}.json"));
    let effective_path = store.directory(&profile.id)?.join("garita-version.json");
    let base = if base_path.exists() {
        read_json(&base_path)?
    } else {
        if offline {
            bail!("Version is unavailable offline");
        }
        let manifest = versions(store)?;
        let entry = manifest["versions"]
            .as_array()
            .context("Invalid manifest")?
            .iter()
            .find(|v| v["id"] == version.as_str())
            .context("Unknown Minecraft version")?;
        artifact(&client, entry, &base_path, false)?;
        read_json(&base_path)?
    };
    let major = base["javaVersion"]["majorVersion"].as_u64().unwrap_or(8) as u32;
    let java = java_path(store, major, progress, offline)?;
    let jar = version_dir.join(format!("{version}.jar"));
    progress("Minecraft", 0, 1);
    artifact(&client, &base["downloads"]["client"], &jar, offline)?;
    let metadata = if effective_path.exists() {
        read_json(&effective_path)?
    } else {
        if offline && profile.loader != "vanilla" {
            bail!("Loader is unavailable offline");
        }
        let value = loader_metadata(store, profile, &base, &java, &client, progress)?;
        write_json(&effective_path, &value)?;
        value
    };
    let natives = store.directory(&profile.id)?.join("natives");
    fs::create_dir_all(&natives)?;
    let libraries = metadata["libraries"]
        .as_array()
        .context("Missing libraries")?;
    let mut paths = Vec::new();
    for (i, lib) in libraries.iter().enumerate() {
        progress("Libraries", i, libraries.len());
        if let Some(path) = library(&client, &root, lib, offline)? {
            paths.push(path);
        }
        if !allowed(lib) {
            continue;
        }
        if let Some(classifier) = lib["natives"][os()].as_str() {
            let classifier =
                classifier.replace("${arch}", if arch() == "x86" { "32" } else { "64" });
            let native = &lib["downloads"]["classifiers"][classifier];
            if let Some(relative) = native["path"].as_str() {
                let target = safe_join(&root.join("libraries"), relative)?;
                artifact(&client, native, &target, offline)?;
                let mut archive = zip::ZipArchive::new(fs::File::open(target)?)?;
                for i in 0..archive.len() {
                    let mut e = archive.by_index(i)?;
                    if e.is_dir() || e.name().starts_with("META-INF/") {
                        continue;
                    }
                    let dest = safe_join(&natives, e.name())?;
                    fs::create_dir_all(dest.parent().context("Native path")?)?;
                    std::io::copy(&mut e, &mut fs::File::create(dest)?)?;
                }
            }
        }
    }
    paths.push(jar);
    let classpath = std::env::join_paths(paths)?
        .into_string()
        .map_err(|_| anyhow::anyhow!("Classpath encoding"))?;
    let asset_index = &base["assetIndex"];
    let asset_id = string(asset_index, "id")?;
    let assets = root.join("assets");
    let index = safe_join(&assets.join("indexes"), &format!("{asset_id}.json"))?;
    artifact(&client, asset_index, &index, offline)?;
    let index_data = read_json(&index)?;
    let objects = index_data["objects"]
        .as_object()
        .context("Invalid asset index")?;
    let entries = objects.iter().collect::<Vec<_>>();
    let completed = std::sync::atomic::AtomicUsize::new(0);
    let game_dir = store.directory(&profile.id)?;
    std::thread::scope(|scope| -> Result<()> {
        let mut jobs = vec![];
        for chunk in entries.chunks(entries.len().div_ceil(12).max(1)) {
            let client = &client;
            let assets = &assets;
            let game_dir = &game_dir;
            let index_data = &index_data;
            let completed = &completed;
            let total = entries.len();
            jobs.push(scope.spawn(move || -> Result<()> {
                for (name, obj) in chunk {
                    let hash = string(obj, "hash")?;
                    if hash.len() != 40 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                        bail!("Invalid asset hash");
                    }
                    let relative = format!("{}/{hash}", &hash[..2]);
                    let target = safe_join(&assets.join("objects"), &relative)?;
                    download_mode(
                        client,
                        &format!("https://resources.download.minecraft.net/{relative}"),
                        &target,
                        Some(("sha1", hash)),
                        obj["size"].as_u64(),
                        offline,
                    )?;
                    if index_data["virtual"] == true {
                        let dst = safe_join(&assets.join("virtual").join(asset_id), name)?;
                        fs::create_dir_all(dst.parent().context("Asset path")?)?;
                        if !dst.exists() {
                            fs::copy(&target, dst)?;
                        }
                    }
                    if index_data["map_to_resources"] == true {
                        let dst = safe_join(&game_dir.join("resources"), name)?;
                        fs::create_dir_all(dst.parent().context("Asset path")?)?;
                        if !dst.exists() {
                            fs::copy(&target, dst)?;
                        }
                    }
                    let n = completed.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                    if n % 10 == 0 || n == total {
                        progress("Assets", n, total);
                    }
                }
                Ok(())
            }));
        }
        for job in jobs {
            job.join()
                .map_err(|_| anyhow::anyhow!("Asset worker failed"))??;
        }
        Ok(())
    })?;
    if let Some(file) = metadata["logging"]["client"]["file"].as_object() {
        let id = file
            .get("id")
            .and_then(Value::as_str)
            .context("Missing logging configuration")?;
        let path = safe_join(&assets.join("log_configs"), id)?;
        artifact(
            &client,
            &metadata["logging"]["client"]["file"],
            &path,
            offline,
        )?;
    }
    progress("Ready", 1, 1);
    store.installed(&profile.id)?;
    Ok(Prepared {
        metadata,
        java,
        root,
        classpath,
        natives,
        assets,
    })
}
pub fn launch(
    store: &Store,
    profile: &Profile,
    prepared: Prepared,
    account: &LaunchAccount,
) -> Result<std::process::Child> {
    let dir = store.directory(&profile.id)?;
    let settings = store.settings()?;
    let meta = &prepared.metadata;
    let asset_id = string(&meta["assetIndex"], "id")?;
    let mut vars = HashMap::<&str, String>::new();
    for (key, value) in [
        ("auth_player_name", account.name.clone()),
        ("auth_uuid", account.uuid.clone()),
        ("auth_access_token", account.token.clone()),
        ("auth_session", account.token.clone()),
        (
            "user_type",
            if account.mode == AccountMode::Offline {
                "legacy".into()
            } else {
                "msa".into()
            },
        ),
        (
            "clientid",
            if account.mode == AccountMode::Offline {
                String::new()
            } else {
                settings.microsoft_client.clone()
            },
        ),
        ("auth_xuid", String::new()),
        ("user_properties", "{}".into()),
        ("version_name", string(meta, "id")?.into()),
        ("version_type", "release".into()),
        ("game_directory", dir.to_string_lossy().into_owned()),
        (
            "assets_root",
            prepared.assets.to_string_lossy().into_owned(),
        ),
        (
            "game_assets",
            prepared
                .assets
                .join("virtual")
                .join(asset_id)
                .to_string_lossy()
                .into_owned(),
        ),
        ("assets_index_name", asset_id.into()),
        (
            "natives_directory",
            prepared.natives.to_string_lossy().into_owned(),
        ),
        ("launcher_name", "GaritaLauncher".into()),
        ("launcher_version", env!("CARGO_PKG_VERSION").into()),
        ("classpath", prepared.classpath.clone()),
        (
            "library_directory",
            prepared
                .root
                .join("libraries")
                .to_string_lossy()
                .into_owned(),
        ),
        (
            "classpath_separator",
            if cfg!(windows) {
                ";".into()
            } else {
                ":".into()
            },
        ),
        ("resolution_width", "1280".into()),
        ("resolution_height", "720".into()),
    ] {
        vars.insert(key, value);
    }
    let replace = |input: String| {
        let mut output = input;
        for (key, value) in &vars {
            output = output.replace(&format!("${{{key}}}"), value);
        }
        output
    };
    let mut command = Command::new(prepared.java);
    if cfg!(target_os = "macos") {
        command.arg("-XstartOnFirstThread");
    }
    command
        .arg(format!("-Xmx{}M", settings.ram.clamp(1024, 32768)))
        .arg("-Xms512M");
    let jvm = arguments(&meta["arguments"]["jvm"]);
    if jvm.is_empty() {
        command
            .arg(format!(
                "-Djava.library.path={}",
                prepared.natives.display()
            ))
            .arg("-cp")
            .arg(&prepared.classpath);
    } else {
        command.args(jvm.into_iter().map(&replace));
    }
    if let Some(logging) = meta["logging"]["client"]["file"].as_object() {
        let path = prepared.assets.join("log_configs").join(
            logging["id"]
                .as_str()
                .context("Missing logging configuration")?,
        );
        if let Some(arg) = meta["logging"]["client"]["argument"].as_str() {
            command.arg(arg.replace("${path}", &path.to_string_lossy()));
        }
    }
    command.arg(string(meta, "mainClass")?);
    let args = arguments(&meta["arguments"]["game"]);
    if args.is_empty() {
        command.args(
            meta["minecraftArguments"]
                .as_str()
                .unwrap_or("")
                .split_whitespace()
                .map(str::to_owned)
                .map(replace),
        );
    } else {
        command.args(args.into_iter().map(replace));
    }
    let log = fs::File::create(dir.join("garita.log"))?;
    Ok(command
        .current_dir(dir)
        .stdout(Stdio::from(log.try_clone()?))
        .stderr(Stdio::from(log))
        .spawn()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rules_and_maven() {
        assert_eq!(
            maven_path("org.example:example:1.2:natives-linux").unwrap(),
            "org/example/example/1.2/example-1.2-natives-linux.jar"
        );
        assert!(!allowed(
            &json!({"rules":[{"action":"allow","features":{"is_demo_user":true}}]})
        ));
        assert!(allowed(
            &json!({"rules":[{"action":"allow"},{"action":"disallow","os":{"name":"never"}}]})
        ));
    }
}
