use crate::{
    engine::Progress,
    storage::{Profile, Store},
    util::*,
};
use anyhow::{bail, Context, Result};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{Read, Write},
    path::Path,
};

const MODRINTH: &str = "https://api.modrinth.com/v2";
const CURSE: &str = "https://api.curseforge.com/v1";
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub title: String,
    pub description: String,
    pub icon: String,
    pub downloads: u64,
    pub author: String,
    pub kind: String,
    pub source: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Installed {
    pub project: String,
    pub version: String,
    pub name: String,
    pub file: String,
    pub url: String,
    pub sha1: String,
    pub sha512: String,
    pub size: u64,
    pub source: String,
    pub kind: String,
    pub conflicts: Vec<String>,
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(skip)]
    pinned: bool,
}
fn mr(client: &Client, path: &str) -> Result<Value> {
    get_json(client, &format!("{MODRINTH}{path}"))
}
fn cf(client: &Client, key: &str, path: &str, query: &[(&str, String)]) -> Result<Value> {
    if key.is_empty() {
        bail!("CurseForge API is unavailable. Use the official website and import local files.");
    }
    Ok(client
        .get(format!("{CURSE}{path}"))
        .header("x-api-key", key)
        .query(query)
        .send()?
        .error_for_status()?
        .json::<Value>()?["data"]
        .clone())
}
fn class(kind: &str) -> u32 {
    match kind {
        "mod" => 6,
        "modpack" => 4471,
        "shader" => 6552,
        "resourcepack" => 12,
        "world" => 17,
        _ => 0,
    }
}
pub fn curseforge_website(kind: &str, query: &str) -> Result<reqwest::Url> {
    let category = match kind {
        "mod" => "mc-mods",
        "modpack" => "modpacks",
        "shader" => "shaders",
        "resourcepack" => "texture-packs",
        "world" => "worlds",
        _ => bail!("Unsupported catalog type"),
    };
    let mut url = reqwest::Url::parse("https://www.curseforge.com/minecraft/search")?;
    url.query_pairs_mut().append_pair("class", category);
    if !query.trim().is_empty() {
        url.query_pairs_mut().append_pair("search", query.trim());
    }
    Ok(url)
}
fn folder(kind: &str) -> Result<&'static str> {
    Ok(match kind {
        "mod" => "mods",
        "shader" => "shaderpacks",
        "resourcepack" => "resourcepacks",
        "world" => "saves",
        _ => bail!("Unsupported content type"),
    })
}
fn str_or(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or("").into()
}
fn loader_type(loader: &str) -> u32 {
    match loader {
        "forge" => 1,
        "fabric" => 4,
        "neoforge" => 6,
        _ => 0,
    }
}
pub fn search(
    store: &Store,
    query: &str,
    kind: &str,
    source: &str,
    profile: Option<&Profile>,
    offset: u32,
) -> Result<Vec<Project>> {
    if class(kind) == 0 {
        bail!("Unsupported catalog type");
    }
    let client = http()?;
    if source == "curseforge" {
        let mut params = vec![
            ("gameId", "432".into()),
            ("classId", class(kind).to_string()),
            ("searchFilter", query.into()),
            ("pageSize", "24".into()),
            ("index", offset.to_string()),
            ("sortField", "2".into()),
            ("sortOrder", "desc".into()),
        ];
        if let Some(p) = profile {
            if kind != "modpack" {
                params.push(("gameVersion", p.version.clone()));
                if kind == "mod" {
                    params.push(("modLoaderType", loader_type(&p.loader).to_string()));
                }
            }
        }
        let result = cf(
            &client,
            &store.settings()?.curseforge_key,
            "/mods/search",
            &params,
        )?;
        return Ok(result
            .as_array()
            .context("Invalid CurseForge response")?
            .iter()
            .map(|v| Project {
                id: v["id"].to_string(),
                title: str_or(v, "name"),
                description: str_or(v, "summary"),
                icon: str_or(&v["logo"], "thumbnailUrl"),
                downloads: v["downloadCount"].as_u64().unwrap_or(0),
                author: v["authors"][0]["name"].as_str().unwrap_or("").into(),
                kind: kind.into(),
                source: source.into(),
            })
            .collect());
    }
    let mut facets = vec![vec![format!("project_type:{kind}")]];
    if let Some(p) = profile {
        if kind != "modpack" {
            facets.push(vec![format!("versions:{}", p.version)]);
            if kind == "mod" && p.loader != "vanilla" {
                facets.push(vec![format!("categories:{}", p.loader)]);
            }
        }
    }
    let data: Value = client
        .get(format!("{MODRINTH}/search"))
        .query(&[
            ("query", query.to_owned()),
            ("facets", serde_json::to_string(&facets)?),
            ("limit", "24".into()),
            ("offset", offset.to_string()),
            (
                "index",
                if query.is_empty() {
                    "downloads".into()
                } else {
                    "relevance".into()
                },
            ),
        ])
        .send()?
        .error_for_status()?
        .json()?;
    Ok(data["hits"]
        .as_array()
        .context("Invalid Modrinth response")?
        .iter()
        .map(|v| Project {
            id: str_or(v, "project_id"),
            title: str_or(v, "title"),
            description: str_or(v, "description"),
            icon: str_or(v, "icon_url"),
            downloads: v["downloads"].as_u64().unwrap_or(0),
            author: str_or(v, "author"),
            kind: kind.into(),
            source: "modrinth".into(),
        })
        .collect())
}
pub fn recommendations(store: &Store, profile: Option<&Profile>) -> Result<Vec<Project>> {
    let Some(profile) = profile else {
        return search(store, "", "mod", "modrinth", None, 0);
    };
    // Filter by game/loader and omit projects already in the installation.
    let known = installed(store, &profile.id)?;
    let mut results = search(store, "", "mod", "modrinth", Some(profile), 0)?;
    results.retain(|project| {
        !known
            .iter()
            .any(|item| item.source == "modrinth" && item.project == project.id)
    });
    if let Some(item) = known
        .iter()
        .find(|item| item.source == "modrinth" && item.kind == "mod")
    {
        let client = http()?;
        if let Ok(project) = mr(&client, &format!("/project/{}", item.project)) {
            if let Some(category) = project["categories"]
                .as_array()
                .and_then(|v| v.first())
                .and_then(Value::as_str)
            {
                let facets = json!([
                    ["project_type:mod"],
                    [format!("versions:{}", profile.version)],
                    [format!("categories:{}", profile.loader)],
                    [format!("categories:{category}")]
                ]);
                let response = client
                    .get(format!("{MODRINTH}/search"))
                    .query(&[
                        ("facets", facets.to_string()),
                        ("limit", "12".into()),
                        ("index", "downloads".into()),
                    ])
                    .send();
                if let Ok(response) = response {
                    if let Ok(data) = response.error_for_status().and_then(|r| r.json::<Value>()) {
                        let related =
                            data["hits"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .map(|v| Project {
                                    id: str_or(v, "project_id"),
                                    title: str_or(v, "title"),
                                    description: str_or(v, "description"),
                                    icon: str_or(v, "icon_url"),
                                    downloads: v["downloads"].as_u64().unwrap_or(0),
                                    author: str_or(v, "author"),
                                    kind: "mod".into(),
                                    source: "modrinth".into(),
                                });
                        let mut first = related
                            .filter(|p| !known.iter().any(|i| i.project == p.id))
                            .collect::<Vec<_>>();
                        results.retain(|p| !first.iter().any(|f| f.id == p.id));
                        first.extend(results);
                        return Ok(first);
                    }
                }
            }
        }
    }
    Ok(results)
}
pub fn installed(store: &Store, id: &str) -> Result<Vec<Installed>> {
    let path = store.directory(id)?.join("garita-content.json");
    if !path.exists() {
        return Ok(vec![]);
    }
    Ok(serde_json::from_reader(fs::File::open(path)?)?)
}
fn write_installed(store: &Store, id: &str, items: &[Installed]) -> Result<()> {
    write_atomic(
        &store.directory(id)?.join("garita-content.json"),
        &serde_json::to_vec_pretty(items)?,
    )
}
fn mr_versions(
    client: &Client,
    project: &str,
    profile: &Profile,
    kind: &str,
) -> Result<Vec<Value>> {
    let mut query = vec![("game_versions", json!([profile.version]).to_string())];
    if kind == "mod" {
        query.push(("loaders", json!([profile.loader]).to_string()));
    }
    let data: Value = client
        .get(format!("{MODRINTH}/project/{project}/version"))
        .query(&query)
        .send()?
        .error_for_status()?
        .json()?;
    Ok(data
        .as_array()
        .context("Invalid Modrinth versions")?
        .clone())
}
fn compatible(version: &Value, profile: &Profile, kind: &str) -> bool {
    version["game_versions"]
        .as_array()
        .is_some_and(|v| v.iter().any(|v| v == profile.version.as_str()))
        && (kind != "mod"
            || version["loaders"]
                .as_array()
                .is_some_and(|v| v.iter().any(|v| v == profile.loader.as_str())))
}
fn resolve_mr(
    client: &Client,
    profile: &Profile,
    project: &str,
    exact: Option<&str>,
    kind: &str,
    items: &mut HashMap<String, Installed>,
    visiting: &mut HashSet<String>,
) -> Result<()> {
    if let Some(existing) = items.get_mut(project) {
        if exact.is_some_and(|e| e != existing.version) {
            if existing.pinned {
                bail!("Conflicting dependency versions for {project}");
            }
            items.remove(project);
        } else {
            existing.pinned |= exact.is_some();
            return Ok(());
        }
    }
    if !project
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        bail!("Invalid Modrinth project ID");
    }
    if !visiting.insert(project.into()) {
        return Ok(());
    }
    let version = if let Some(id) = exact {
        mr(client, &format!("/version/{id}"))?
    } else {
        mr_versions(client, project, profile, kind)?
            .into_iter()
            .next()
            .context("No compatible version")?
    };
    if !compatible(&version, profile, kind) {
        bail!("Incompatible version for {project}");
    }
    let metadata = mr(client, &format!("/project/{project}"))?;
    let file = version["files"]
        .as_array()
        .context("Missing files")?
        .iter()
        .find(|f| f["primary"] == true)
        .or_else(|| version["files"].as_array()?.first())
        .context("No downloadable file")?;
    let mut conflicts = vec![];
    let mut requires = vec![];
    for dep in version["dependencies"].as_array().into_iter().flatten() {
        let exact = dep["version_id"].as_str();
        let dep_id = if let Some(p) = dep["project_id"].as_str() {
            p.to_owned()
        } else if let Some(v) = exact {
            str_or(&mr(client, &format!("/version/{v}"))?, "project_id")
        } else {
            String::new()
        };
        match dep["dependency_type"].as_str() {
            Some("required") => {
                if dep_id.is_empty() {
                    bail!("Unresolved required dependency");
                }
                resolve_mr(client, profile, &dep_id, exact, "mod", items, visiting)?;
                requires.push(dep_id);
            }
            Some("incompatible") => {
                if !dep_id.is_empty() {
                    conflicts.push(dep_id);
                }
            }
            _ => (),
        }
    }
    items.insert(
        project.into(),
        Installed {
            project: project.into(),
            version: str_or(&version, "id"),
            name: str_or(&metadata, "title"),
            file: string(file, "filename")?.into(),
            url: string(file, "url")?.into(),
            sha1: string(&file["hashes"], "sha1")?.into(),
            sha512: string(&file["hashes"], "sha512")?.into(),
            size: file["size"].as_u64().context("File size missing")?,
            source: "modrinth".into(),
            kind: kind.into(),
            conflicts,
            requires,
            pinned: exact.is_some(),
        },
    );
    visiting.remove(project);
    Ok(())
}
fn resolve_cf(
    client: &Client,
    key: &str,
    profile: &Profile,
    project: &str,
    exact: Option<&str>,
    kind: &str,
    items: &mut HashMap<String, Installed>,
    visiting: &mut HashSet<String>,
) -> Result<()> {
    if let Some(item) = items.get(project) {
        if exact.is_some_and(|e| e != item.version) {
            bail!("Conflicting required versions");
        }
        return Ok(());
    }
    if !visiting.insert(project.into()) {
        return Ok(());
    }
    if !project.bytes().all(|b| b.is_ascii_digit()) {
        bail!("Invalid CurseForge project ID");
    }
    let meta = cf(client, key, &format!("/mods/{project}"), &[])?;
    let file = if let Some(id) = exact {
        cf(client, key, &format!("/mods/{project}/files/{id}"), &[])?
    } else {
        let mut query = vec![
            ("gameVersion", profile.version.clone()),
            ("pageSize", "50".into()),
        ];
        if kind == "mod" {
            query.push(("modLoaderType", loader_type(&profile.loader).to_string()));
        }
        cf(client, key, &format!("/mods/{project}/files"), &query)?
            .as_array()
            .and_then(|a| a.iter().find(|v| v["isAvailable"] == true))
            .cloned()
            .context("No compatible CurseForge file")?
    };
    if !file["gameVersions"]
        .as_array()
        .is_some_and(|a| a.iter().any(|v| v == profile.version.as_str()))
    {
        bail!("Incompatible CurseForge file");
    }
    if kind == "mod"
        && !file["gameVersions"].as_array().is_some_and(|a| {
            a.iter().any(|v| {
                v.as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case(&profile.loader))
            })
        })
    {
        bail!("CurseForge loader compatibility unknown");
    }
    let mut conflicts = vec![];
    let mut requires = vec![];
    for dep in file["dependencies"].as_array().into_iter().flatten() {
        let id = dep["modId"].to_string();
        match dep["relationType"].as_u64() {
            Some(3) => {
                resolve_cf(client, key, profile, &id, None, "mod", items, visiting)?;
                requires.push(id);
            }
            Some(5) => conflicts.push(id),
            _ => (),
        }
    }
    let url = file["downloadUrl"].as_str().context(
        "Author has disabled third-party distribution; install manually from CurseForge",
    )?;
    let sha1 = file["hashes"]
        .as_array()
        .and_then(|a| a.iter().find(|v| v["algo"] == 1))
        .and_then(|v| v["value"].as_str())
        .context("CurseForge SHA-1 unavailable")?;
    items.insert(
        project.into(),
        Installed {
            project: project.into(),
            version: file["id"].to_string(),
            name: str_or(&meta, "name"),
            file: string(&file, "fileName")?.into(),
            url: url.into(),
            sha1: sha1.into(),
            sha512: String::new(),
            size: file["fileLength"].as_u64().context("File size missing")?,
            source: "curseforge".into(),
            kind: kind.into(),
            conflicts,
            requires,
            pinned: exact.is_some(),
        },
    );
    visiting.remove(project);
    Ok(())
}
fn apply(store: &Store, profile: &Profile, new: Vec<Installed>, progress: Progress) -> Result<()> {
    let dir = store.directory(&profile.id)?;
    let old = installed(store, &profile.id)?;
    let mut merged = old.clone();
    for item in &new {
        merged.retain(|v| !(v.project == item.project && v.source == item.source));
        merged.push(item.clone());
    }
    for item in &merged {
        if let Some(conflict) = merged
            .iter()
            .find(|v| v.source == item.source && item.conflicts.contains(&v.project))
        {
            bail!("Declared conflict: {} / {}", item.name, conflict.name);
        }
    }
    let stage = tempfile::tempdir_in(&dir)?;
    let client = http()?;
    let mut destinations = HashSet::new();
    for (i, item) in new.iter().enumerate() {
        progress(&item.name, i, new.len());
        let target = safe_join(&dir.join(folder(&item.kind)?), &item.file)?;
        if target.file_name().and_then(|v| v.to_str()) != Some(item.file.as_str()) {
            bail!("Invalid content filename");
        }
        if !destinations.insert(target.clone()) {
            bail!("Conflicting filenames");
        }
        if target.exists()
            && !old.iter().any(|v| {
                v.file == item.file && v.project == item.project && v.source == item.source
            })
        {
            bail!("An unmanaged file already exists: {}", item.file);
        }
        let download_path = stage.path().join(format!("{i}.download"));
        download(
            &client,
            &item.url,
            &download_path,
            Some(if item.sha512.is_empty() {
                ("sha1", &item.sha1)
            } else {
                ("sha512", &item.sha512)
            }),
            Some(item.size),
        )?;
        if item.kind == "world" {
            bail!("World archives require manual extraction via the saves folder to avoid overwriting existing worlds");
        }
    }
    let backup = stage.path().join("previous");
    fs::create_dir_all(&backup)?;
    let mut moved = vec![];
    let mut added = vec![];
    let result = (|| -> Result<()> {
        for (i, item) in new.iter().enumerate() {
            let root = dir.join(folder(&item.kind)?);
            fs::create_dir_all(&root)?;
            let previous = old
                .iter()
                .find(|v| v.project == item.project && v.source == item.source);
            let disabled =
                previous.is_some_and(|v| root.join(format!("{}.disabled", v.file)).exists());
            if let Some(previous) = previous {
                let previous_name = if disabled {
                    format!("{}.disabled", previous.file)
                } else {
                    previous.file.clone()
                };
                let path = safe_join(&root, &previous_name)?;
                if path.exists() {
                    let saved = backup.join(format!("{i}"));
                    fs::rename(&path, &saved)?;
                    moved.push((saved, path));
                }
            }
            let name = if disabled {
                format!("{}.disabled", item.file)
            } else {
                item.file.clone()
            };
            let path = safe_join(&root, &name)?;
            if path.exists() {
                bail!("File already exists: {}", path.display());
            }
            fs::rename(stage.path().join(format!("{i}.download")), &path)?;
            added.push(path);
        }
        write_installed(store, &profile.id, &merged)?;
        Ok(())
    })();
    if let Err(e) = result {
        for path in added {
            let _ = fs::remove_file(path);
        }
        for (from, to) in moved {
            fs::rename(from, to)?;
        }
        return Err(e);
    }
    progress("Ready", new.len(), new.len());
    Ok(())
}
pub fn install(
    store: &Store,
    id: &str,
    project: &str,
    kind: &str,
    source: &str,
    progress: Progress,
) -> Result<()> {
    let profile = store.profile(id)?;
    if kind == "mod" && profile.loader == "vanilla" {
        bail!("Select a mod loader installation first");
    }
    if kind == "modpack" {
        bail!("Import a modpack archive as a new installation");
    }
    let client = http()?;
    let mut items = HashMap::new();
    let mut visiting = HashSet::new();
    if source == "curseforge" {
        resolve_cf(
            &client,
            &store.settings()?.curseforge_key,
            &profile,
            project,
            None,
            kind,
            &mut items,
            &mut visiting,
        )?;
    } else {
        resolve_mr(
            &client,
            &profile,
            project,
            None,
            kind,
            &mut items,
            &mut visiting,
        )?;
    }
    if kind == "world" {
        let item = items.remove(project).context("World file is unavailable")?;
        let root = store.directory(id)?.join("saves");
        fs::create_dir_all(&root)?;
        let stage = tempfile::tempdir_in(&root)?;
        let archive = stage.path().join("world.zip");
        download(
            &client,
            &item.url,
            &archive,
            Some(("sha1", &item.sha1)),
            Some(item.size),
        )?;
        import_world_archive(&root, &archive, &format!("{}-{}", source, project))?;
        progress("Ready", 1, 1);
        return Ok(());
    }
    apply(store, &profile, items.into_values().collect(), progress)
}
fn import_world_archive(root: &Path, archive: &Path, name: &str) -> Result<()> {
    let target = safe_join(root, name)?;
    if target.exists() {
        bail!("This world already exists; preserve or rename it before reinstalling");
    }
    let stage = tempfile::tempdir_in(root)?;
    let extracted = stage.path().join("extracted");
    extract_zip(archive, &extracted, "")?;
    let mut world = extracted;
    while !world.join("level.dat").is_file() {
        let dirs = fs::read_dir(&world)?
            .filter_map(|entry| entry.ok())
            .filter(|entry| {
                entry.path().is_dir() && !entry.file_name().to_string_lossy().starts_with("__")
            })
            .collect::<Vec<_>>();
        if dirs.len() != 1 {
            bail!("Cannot identify a unique Minecraft world in archive");
        }
        world = dirs[0].path();
    }
    fs::rename(world, target)?;
    Ok(())
}

pub fn import_local_content(store: &Store, id: &str, kind: &str, path: &Path) -> Result<()> {
    let profile = store.profile(id)?;
    if kind == "mod" && profile.loader == "vanilla" {
        bail!("Select a mod loader installation first");
    }
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default();
    let expected = if kind == "mod" { "jar" } else { "zip" };
    if !extension.eq_ignore_ascii_case(expected) {
        bail!("Select a .{expected} file");
    }
    let root = safe_join(&store.directory(id)?, folder(kind)?)?;
    fs::create_dir_all(&root)?;
    // JARs and ZIPs must be valid archives; local compatibility is checked by the player.
    zip::ZipArchive::new(fs::File::open(path)?)?;
    if kind == "world" {
        let name = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .context("Invalid world name")?;
        return import_world_archive(&root, path, name);
    }
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .context("Invalid filename")?;
    let target = safe_join(&root, name)?;
    if target.exists() || root.join(format!("{name}.disabled")).exists() {
        bail!("A file with that name already exists in the installation");
    }
    let mut temporary = tempfile::NamedTempFile::new_in(&root)?;
    std::io::copy(&mut fs::File::open(path)?, &mut temporary)?;
    temporary.flush()?;
    temporary.persist_noclobber(target)?;
    Ok(())
}

/// Import already downloaded user content from the official app's instance folder.
/// The selected profile supplies the Minecraft version and mod loader.
pub fn import_local_instance(store: &Store, id: &str, source: &Path) -> Result<Profile> {
    let template = store.profile(id)?;
    let directories = [
        "mods",
        "config",
        "defaultconfigs",
        "kubejs",
        "scripts",
        "resourcepacks",
        "shaderpacks",
        "saves",
    ];
    if !source.is_dir() || !directories.iter().any(|name| source.join(name).is_dir()) {
        bail!("Select the downloaded Minecraft instance folder containing mods or configuration");
    }
    if template.loader == "vanilla"
        && source.join("mods").is_dir()
        && fs::read_dir(source.join("mods"))?.next().is_some()
    {
        bail!("Select an installation with the same mod loader as the downloaded modpack");
    }
    let name = source
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.trim().is_empty() && name.len() <= 128)
        .unwrap_or("Local modpack");
    let profile = store.create(
        name,
        &template.version,
        &template.loader,
        &template.loader_version,
    )?;
    let target = store.directory(&profile.id)?;
    let result = (|| -> Result<()> {
        for folder in directories {
            let from = source.join(folder);
            if fs::symlink_metadata(&from).is_ok_and(|metadata| metadata.file_type().is_dir()) {
                copy_tree(&from, &target.join(folder))?;
            }
        }
        Ok(())
    })();
    if let Err(error) = result {
        store.discard_new(&profile.id)?;
        return Err(error);
    }
    Ok(profile)
}
pub fn download_pack(
    store: &Store,
    project: &str,
    source: &str,
    progress: Progress,
) -> Result<Profile> {
    if !project
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        bail!("Invalid project ID");
    }
    let client = http()?;
    let stage = tempfile::tempdir_in(&store.root)?;
    let path = stage.path().join("pack.zip");
    progress("Modpack", 0, 1);
    if source == "curseforge" {
        let key = store.settings()?.curseforge_key;
        let result = cf(
            &client,
            &key,
            &format!("/mods/{project}/files"),
            &[("pageSize", "10".into())],
        )?;
        let file = result
            .as_array()
            .and_then(|a| a.iter().find(|f| f["isAvailable"] == true))
            .context("No available pack")?;
        let url = file["downloadUrl"]
            .as_str()
            .context("Author has disabled third-party distribution")?;
        let sha1 = file["hashes"]
            .as_array()
            .and_then(|a| a.iter().find(|h| h["algo"] == 1))
            .and_then(|h| h["value"].as_str())
            .context("Missing SHA-1")?;
        download(
            &client,
            url,
            &path,
            Some(("sha1", sha1)),
            file["fileLength"].as_u64(),
        )?;
    } else {
        let versions = mr(&client, &format!("/project/{project}/version"))?;
        let version = versions
            .as_array()
            .and_then(|a| a.first())
            .context("No pack versions")?;
        let files = version["files"].as_array().context("Missing pack files")?;
        let file = files
            .iter()
            .find(|f| f["primary"] == true)
            .or_else(|| files.first())
            .context("No pack download")?;
        download(
            &client,
            string(file, "url")?,
            &path,
            Some(("sha512", string(&file["hashes"], "sha512")?)),
            file["size"].as_u64(),
        )?;
    }
    import_pack(store, &path, progress)
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Collection {
    pub id: String,
    pub name: String,
    pub projects: Vec<Installed>,
}
pub fn collections(store: &Store) -> Result<Vec<Collection>> {
    Ok(store.get("collections")?.unwrap_or_default())
}
pub fn save_collection(store: &Store, id: &str, name: &str) -> Result<Collection> {
    let name = name.trim();
    if name.is_empty() || name.len() > 128 {
        bail!("Invalid collection name");
    }
    let dir = store.directory(id)?.join("mods");
    let projects = installed(store, id)?
        .into_iter()
        .filter(|item| item.kind == "mod" && dir.join(&item.file).is_file())
        .collect::<Vec<_>>();
    if projects.is_empty() {
        bail!("The installation has no active catalog-managed mods");
    }
    let collection = Collection {
        id: uuid::Uuid::new_v4().to_string(),
        name: name.into(),
        projects,
    };
    let mut list = collections(store)?;
    list.push(collection.clone());
    store.set("collections", &list)?;
    Ok(collection)
}
fn mod_roots(items: &[Installed]) -> Vec<&Installed> {
    let roots = items
        .iter()
        .filter(|item| {
            item.kind == "mod"
                && !items.iter().any(|parent| {
                    parent.source == item.source && parent.requires.contains(&item.project)
                })
        })
        .collect::<Vec<_>>();
    if roots.is_empty() {
        items.iter().filter(|v| v.kind == "mod").collect()
    } else {
        roots
    }
}
pub fn apply_collection(
    store: &Store,
    id: &str,
    collection_id: &str,
    progress: Progress,
) -> Result<()> {
    let profile = store.profile(id)?;
    if profile.loader == "vanilla" {
        bail!("Select a mod loader installation first");
    }
    let list = collections(store)?;
    let collection = list
        .iter()
        .find(|c| c.id == collection_id)
        .context("Collection not found")?;
    let client = http()?;
    let mut items = HashMap::new();
    for item in mod_roots(&collection.projects) {
        if item.source == "curseforge" {
            resolve_cf(
                &client,
                &store.settings()?.curseforge_key,
                &profile,
                &item.project,
                None,
                "mod",
                &mut items,
                &mut HashSet::new(),
            )?;
        } else {
            resolve_mr(
                &client,
                &profile,
                &item.project,
                None,
                "mod",
                &mut items,
                &mut HashSet::new(),
            )?;
        }
    }
    store.backup(id, "mods")?;
    apply(store, &profile, items.into_values().collect(), progress)
}
pub fn update(store: &Store, id: &str, progress: Progress) -> Result<usize> {
    let profile = store.profile(id)?;
    let old = installed(store, id)?;
    let mut items = HashMap::new();
    let client = http()?;
    for item in mod_roots(&old) {
        if item.source == "curseforge" {
            resolve_cf(
                &client,
                &store.settings()?.curseforge_key,
                &profile,
                &item.project,
                None,
                "mod",
                &mut items,
                &mut HashSet::new(),
            )?;
        } else {
            resolve_mr(
                &client,
                &profile,
                &item.project,
                None,
                "mod",
                &mut items,
                &mut HashSet::new(),
            )?;
        }
    }
    let changed = items
        .into_values()
        .filter(|v| {
            !old.iter()
                .any(|o| o.project == v.project && o.source == v.source && o.version == v.version)
        })
        .collect::<Vec<_>>();
    if changed.is_empty() {
        return Ok(0);
    }
    store.backup(id, "mods")?;
    let count = changed.len();
    apply(store, &profile, changed, progress)?;
    Ok(count)
}
pub fn import_pack(store: &Store, path: &Path, progress: Progress) -> Result<Profile> {
    let mut archive = zip::ZipArchive::new(fs::File::open(path)?)?;
    let mut text = String::new();
    let mrpack = match archive.by_name("modrinth.index.json") {
        Ok(mut f) => {
            f.read_to_string(&mut text)?;
            true
        }
        Err(zip::result::ZipError::FileNotFound) => false,
        Err(e) => return Err(e.into()),
    };
    if !mrpack {
        archive
            .by_name("manifest.json")
            .context("Unsupported pack archive")?
            .read_to_string(&mut text)?;
    }
    let manifest: Value = serde_json::from_str(&text)?;
    let (version, loader, loader_version) = if mrpack {
        let deps = &manifest["dependencies"];
        let version = string(deps, "minecraft")?;
        let (loader, lv) = [
            ("fabric-loader", "fabric"),
            ("forge", "forge"),
            ("neoforge", "neoforge"),
        ]
        .iter()
        .find_map(|(key, loader)| deps[key].as_str().map(|v| (*loader, v)))
        .unwrap_or(("vanilla", ""));
        (version.to_owned(), loader.to_owned(), lv.to_owned())
    } else {
        let mc = &manifest["minecraft"];
        let loader = mc["modLoaders"][0]["id"].as_str().unwrap_or("vanilla-");
        let (kind, lv) = loader
            .split_once('-')
            .context("Invalid CurseForge loader")?;
        (string(mc, "version")?.into(), kind.into(), lv.into())
    };
    if !mrpack
        && store.settings()?.curseforge_key.trim().is_empty()
        && manifest["files"]
            .as_array()
            .is_some_and(|files| files.iter().any(|file| file["required"] != false))
    {
        bail!("CurseForge manifest references external files. Install the pack in the official app, then import its downloaded instance folder.");
    }
    let name = string(&manifest, "name")?;
    let stage = tempfile::tempdir_in(&store.root)?;
    let client = http()?;
    let profile = store.create(name, &version, &loader, &loader_version)?;
    let result = (|| -> Result<()> {
        let dir = store.directory(&profile.id)?;
        if mrpack {
            let files = manifest["files"].as_array().context("Missing pack files")?;
            for (i, file) in files.iter().enumerate() {
                if file["env"]["client"] == "unsupported" {
                    continue;
                }
                let target = safe_join(stage.path(), string(file, "path")?)?;
                progress("Modpack", i, files.len());
                download(
                    &client,
                    file["downloads"][0].as_str().context("Missing download")?,
                    &target,
                    Some(("sha512", string(&file["hashes"], "sha512")?)),
                    file["fileSize"].as_u64(),
                )?;
            }
            extract_zip(path, stage.path(), "overrides/")?;
            extract_zip(path, stage.path(), "client-overrides/")?;
            copy_tree(stage.path(), &dir)?;
            write_json(&dir.join("garita-imported-pack.json"), &manifest)?;
        } else {
            let mut items = HashMap::new();
            let key = store.settings()?.curseforge_key;
            for file in manifest["files"]
                .as_array()
                .context("Missing CurseForge files")?
            {
                if file["required"] == false {
                    continue;
                }
                resolve_cf(
                    &client,
                    &key,
                    &profile,
                    &file["projectID"].to_string(),
                    Some(&file["fileID"].to_string()),
                    "mod",
                    &mut items,
                    &mut HashSet::new(),
                )?;
            }
            apply(store, &profile, items.into_values().collect(), progress)?;
            let prefix = format!(
                "{}/",
                manifest["overrides"]
                    .as_str()
                    .unwrap_or("overrides")
                    .trim_end_matches('/')
            );
            extract_zip(path, &dir, &prefix)?;
        }
        Ok(())
    })();
    if let Err(error) = result {
        store.discard_new(&profile.id)?;
        return Err(error);
    }
    Ok(profile)
}
pub fn export_pack(store: &Store, id: &str, path: &Path) -> Result<()> {
    let profile = store.profile(id)?;
    let items = installed(store, id)?;
    if items.iter().any(|i| i.source != "modrinth") {
        bail!("MRPACK export supports Modrinth-managed content only");
    }
    let mut dependencies = json!({"minecraft":profile.version});
    if profile.loader != "vanilla" {
        if profile.loader_version.is_empty() {
            bail!("Select a specific loader version for reproducible packs");
        }
        dependencies[if profile.loader == "fabric" {
            "fabric-loader"
        } else {
            &profile.loader
        }] = json!(profile.loader_version);
    }
    let mut files=items.iter().filter(|i|store.directory(id).is_ok_and(|dir|dir.join(folder(&i.kind).unwrap_or("mods")).join(&i.file).is_file())).map(|i|json!({"path":format!("{}/{}",folder(&i.kind).unwrap_or("mods"),i.file),"hashes":{"sha1":i.sha1,"sha512":i.sha512},"downloads":[i.url],"fileSize":i.size,"env":{"client":"required","server":"optional"}})).collect::<Vec<_>>();
    let dir = store.directory(id)?;
    let imported = dir.join("garita-imported-pack.json");
    if imported.is_file() {
        let manifest = read_json(&imported)?;
        for entry in manifest["files"].as_array().into_iter().flatten() {
            let relative = string(entry, "path")?;
            if !files.iter().any(|f| f["path"] == relative) && safe_join(&dir, relative)?.is_file()
            {
                files.push(entry.clone());
            }
        }
    }
    for file in store
        .files(id, "mods")?
        .iter()
        .filter(|f| f.ends_with(".jar"))
    {
        let relative = format!("mods/{file}");
        if !files.iter().any(|f| f["path"] == relative) {
            bail!("Cannot redistribute unmanaged mod: {file}");
        }
    }
    let manifest = json!({"formatVersion":1,"game":"minecraft","versionId":"1.0.0","name":profile.name,"files":files,"dependencies":dependencies});
    let parent = path.parent().context("Missing pack destination")?;
    let mut output = tempfile::NamedTempFile::new_in(parent)?;
    let mut writer = zip::ZipWriter::new(output.as_file_mut());
    writer.start_file(
        "modrinth.index.json",
        zip::write::SimpleFileOptions::default(),
    )?;
    writer.write_all(&serde_json::to_vec_pretty(&manifest)?)?;
    for directory in ["config", "defaultconfigs", "kubejs", "scripts"] {
        let root = dir.join(directory);
        if root.is_dir() {
            add_pack_overrides(&mut writer, &dir, &root)?;
        }
    }
    writer.finish()?;
    output.persist(path)?;
    Ok(())
}
fn add_pack_overrides<W: Write + std::io::Seek>(
    writer: &mut zip::ZipWriter<W>,
    root: &Path,
    directory: &Path,
) -> Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_dir() {
            add_pack_overrides(writer, root, &path)?;
        } else if kind.is_file() {
            let relative = path
                .strip_prefix(root)?
                .to_string_lossy()
                .replace('\\', "/");
            writer.start_file(
                format!("overrides/{relative}"),
                zip::write::SimpleFileOptions::default(),
            )?;
            std::io::copy(&mut fs::File::open(path)?, writer)?;
        }
    }
    Ok(())
}
pub fn restore_mods(store: &Store, id: &str, name: &str) -> Result<()> {
    store.restore(id, "mods", name)?;
    let file = store.directory(id)?.join("mods/.garita-content.json");
    if file.exists() {
        let data = fs::read(&file)?;
        write_atomic(&store.directory(id)?.join("garita-content.json"), &data)?;
        fs::remove_file(file)?;
    }
    Ok(())
}
pub fn doctor(log: &str) -> Vec<String> {
    let text = log.to_lowercase();
    let mut findings = vec![];
    for (pattern,message) in [
        ("unsupportedclassversionerror","Unsupported Java class version. Verify the Java major version required by Minecraft and the loader."),
        ("outofmemoryerror","Out of memory. Review the allocated RAM and the modpack requirements."),
        ("requires version","A declared dependency or version is missing. Review the corresponding loader error in the log."),
        ("mod resolution","Fabric reported an incompatible or missing mod. Review the mod IDs and version constraints in the loader output."),
        ("mixin apply failed","A Mixin transformation failed. Check the named mod for compatibility with the Minecraft and loader versions."),
        ("failed to load","A component failed to load. Inspect the first related exception in the log."),
        ("glfw error","A graphics initialization error was reported. Check your graphics drivers and native libraries."),
    ] {if text.contains(pattern){findings.push(message.into());}}
    findings
}
