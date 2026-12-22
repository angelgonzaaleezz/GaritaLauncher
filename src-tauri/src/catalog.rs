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
    sync::Mutex,
    time::{Duration, Instant},
};

const MODRINTH: &str = "https://api.modrinth.com/v2";
const CURSE: &str = "https://api.curseforge.com/v1";
const MCIM: &str = "https://mod.mcimirror.top/curseforge/v1";
const MODDEX: &str = "https://moddex.gg/api/v2";
const MODPACK_INDEX: &str = "https://www.modpackindex.com/api/v1";
// Reuse fresh metadata from the visible search when the user clicks Install.
static MCIM_RECENT_SEARCH: Mutex<Option<(Instant, Vec<Value>)>> = Mutex::new(None);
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub install_id: Option<String>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogPage {
    pub items: Vec<Project>,
    pub has_more: bool,
    pub filter_relaxed: bool,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curseforge_project: Option<String>,
    pub kind: String,
    pub conflicts: Vec<String>,
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(skip)]
    pinned: bool,
}
fn moddex(client: &Client, path: &str, query: &[(&str, String)]) -> Result<Value> {
    Ok(client
        .get(format!("{MODDEX}{path}"))
        .header(
            "X-Client",
            concat!("GaritaLauncher/", env!("CARGO_PKG_VERSION")),
        )
        .timeout(Duration::from_secs(8))
        .query(query)
        .send()?
        .error_for_status()?
        .json()?)
}
fn moddex_project(client: &Client, project: &str) -> Result<Value> {
    let response = moddex(client, "/lookup", &[("curseforge_id", project.into())])?;
    let data = &response["data"];
    if data["curseforge"]["id"].to_string() != project || data["available"] != true {
        bail!("ModDex did not confirm the requested CurseForge project");
    }
    Ok(data.clone())
}
pub fn compatible_curseforge_page(profile: &Profile, project: &str) -> Result<reqwest::Url> {
    let client = http()?;
    let data = moddex_project(&client, project)?;
    let base = curseforge_project_website("mod", string(&data["curseforge"], "slug")?)?;
    let response = moddex(
        &client,
        &format!(
            "/projects/{}/files",
            data["id"].as_u64().context("Invalid ModDex ID")?
        ),
        &[
            ("platform", "curseforge".into()),
            ("minecraft_version", profile.version.clone()),
            ("loader", profile.loader.clone()),
            ("per_page", "5".into()),
        ],
    )?;
    let files = response["data"]
        .as_array()
        .context("Missing CurseForge files")?;
    for file in files {
        if !file["minecraft_versions"]
            .as_array()
            .is_some_and(|v| v.iter().any(|v| v == profile.version.as_str()))
            || !file["loaders"]
                .as_array()
                .is_some_and(|v| v.iter().any(|v| v == profile.loader.as_str()))
        {
            continue;
        }
        if let Some(id) = file["curseforge_file_id"]
            .as_str()
            .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
        {
            let expected = reqwest::Url::parse(&format!("{}/download/{id}", base.as_str()))?;
            if file["download_url"]
                .as_str()
                .and_then(|url| reqwest::Url::parse(url).ok())
                == Some(expected.clone())
            {
                return Ok(expected);
            }
        }
    }
    bail!("No matching CurseForge file found for this installation")
}
fn linked_modrinth(client: &Client, project: &str, kind: &str) -> Option<String> {
    if matches!(kind, "mod" | "modpack") {
        if let Ok(data) = moddex_project(client, project) {
            if data["type"] == kind && data["modrinth"]["delisted_at"].is_null() {
                if let Some(id) = data["modrinth"]["id"]
                    .as_str()
                    .filter(|id| valid_modrinth_id(id))
                {
                    return Some(id.into());
                }
            }
        }
    }
    let response: Value = client
        .get(format!("{MODPACK_INDEX}/lookup"))
        .header(
            "User-Agent",
            concat!(
                "GaritaLauncher/",
                env!("CARGO_PKG_VERSION"),
                " (https://github.com/angelgonzaaleezz/GaritaLauncher)"
            ),
        )
        .timeout(Duration::from_secs(8))
        .query(&[("curseforge_id", project), ("type", kind)])
        .send()
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .ok()?;
    let data = &response["data"];
    if response["type"] != kind || data["curse_info"]["curse_id"].to_string() != project {
        return None;
    }
    let info = &data["modrinth_info"];
    let id = if let Some(entries) = info.as_array() {
        if entries.len() != 1 {
            return None;
        }
        entries[0]["project_id"].as_str()?
    } else {
        info["project_id"].as_str()?
    };
    valid_modrinth_id(id).then(|| id.to_owned())
}
fn valid_modrinth_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric())
}
fn search_moddex(
    client: &Client,
    query: &str,
    kind: &str,
    profile: Option<&Profile>,
    offset: u32,
) -> Result<CatalogPage> {
    let mut params = vec![
        ("type", kind.into()),
        ("platforms", "curseforge".into()),
        ("per_page", "24".into()),
        ("page", (offset / 24 + 1).to_string()),
    ];
    if query.trim().chars().count() >= 3 {
        params.push(("q", query.trim().chars().take(200).collect()));
    } else if query.trim().is_empty() {
        params.push(("sort", "downloads_count".into()));
    } else {
        bail!("ModDex search requires at least three characters");
    }
    if kind == "mod" {
        if let Some(p) = profile {
            params.push(("minecraft_versions", p.version.clone()));
            if p.loader != "vanilla" {
                params.push(("loaders", p.loader.clone()));
            }
        }
    }
    let response = moddex(client, "/projects", &params)?;
    let items = response["data"]
        .as_array()
        .context("Invalid ModDex catalog")?
        .iter()
        .filter_map(|v| {
            let cf = &v["curseforge"];
            let slug = cf["slug"].as_str()?;
            let id = cf["id"].as_u64()?;
            let url = reqwest::Url::parse(cf["url"].as_str()?).ok()?;
            if url != curseforge_project_website(kind, slug).ok()? || v["available"] != true {
                return None;
            }
            Some(Project {
                id: slug.into(),
                title: str_or(v, "name"),
                description: str_or(v, "summary"),
                icon: str_or(v, "logo_url"),
                downloads: v["downloads_count"].as_u64().unwrap_or(0),
                author: String::new(),
                kind: kind.into(),
                source: "curseforge-moddex".into(),
                install_id: if kind == "mod" || v["modrinth"]["id"].is_string() {
                    Some(id.to_string())
                } else {
                    None
                },
            })
        })
        .collect();
    Ok(CatalogPage {
        items,
        has_more: response["links"]["next"].as_str().is_some(),
        filter_relaxed: false,
    })
}
fn mr(client: &Client, path: &str) -> Result<Value> {
    get_json(client, &format!("{MODRINTH}{path}"))
}
fn cf(key: &str, path: &str, query: &[(&str, String)]) -> Result<Value> {
    if key.is_empty() {
        bail!("CurseForge API is unavailable. Use the official website and import local files.");
    }
    let client = Client::builder()
        .user_agent(concat!("GaritaLauncher/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let mut value = reqwest::header::HeaderValue::from_str(key)?;
    value.set_sensitive(true);
    Ok(client
        .get(format!("{CURSE}{path}"))
        .header("x-api-key", value)
        .query(query)
        .send()?
        .error_for_status()?
        .json::<Value>()?["data"]
        .clone())
}
fn cf_mods(client: &Client, key: &str, path: &str, query: &[(&str, String)]) -> Result<Value> {
    if !key.is_empty() {
        return cf(key, path, query);
    }
    if let Some(id) = path
        .strip_prefix("/mods/")
        .and_then(|id| id.parse::<u64>().ok())
    {
        if let Ok(recent) = MCIM_RECENT_SEARCH.lock() {
            if let Some((at, projects)) = recent.as_ref() {
                if at.elapsed() < Duration::from_secs(60) {
                    if let Some(project) = projects.iter().find(|p| {
                        p["id"].as_u64() == Some(id)
                            && p["latestFiles"].is_array()
                            && p["allowModDistribution"].is_boolean()
                            && p["isAvailable"].is_boolean()
                    }) {
                        return Ok(project.clone());
                    }
                }
            }
        }
    }
    let request = client
        .get(format!("{MCIM}{path}"))
        .version(reqwest::Version::HTTP_11)
        .header(
            "User-Agent",
            concat!("GaritaLauncher/", env!("CARGO_PKG_VERSION")),
        )
        .timeout(Duration::from_secs(12))
        .query(query);
    let mut response = request
        .try_clone()
        .context("Invalid MCIM request")?
        .send()
        .context("MCIM connection failed; try again or use the official project page")?;
    if path != "/mods/search" && response.status().as_u16() == 522 {
        std::thread::sleep(Duration::from_millis(750));
        response = request
            .send()
            .context("MCIM connection failed; try again or use the official project page")?;
    }
    let response: Value = response
        .error_for_status()
        .context("MCIM is temporarily unavailable")?
        .json()?;
    let data = response
        .get("data")
        .cloned()
        .context("Invalid MCIM response")?;
    if path == "/mods/search" {
        if let (Ok(mut recent), Some(projects)) = (MCIM_RECENT_SEARCH.lock(), data.as_array()) {
            *recent = Some((Instant::now(), projects.clone()));
        }
    }
    Ok(data)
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
fn curseforge_category(kind: &str) -> Result<&'static str> {
    Ok(match kind {
        "mod" => "mc-mods",
        "modpack" => "modpacks",
        "shader" => "shaders",
        "resourcepack" => "texture-packs",
        "world" => "worlds",
        _ => bail!("Unsupported catalog type"),
    })
}
pub fn curseforge_website(kind: &str, query: &str) -> Result<reqwest::Url> {
    let category = curseforge_category(kind)?;
    let mut url = reqwest::Url::parse("https://www.curseforge.com/minecraft/search")?;
    url.query_pairs_mut().append_pair("class", category);
    if !query.trim().is_empty() {
        url.query_pairs_mut().append_pair("search", query.trim());
    }
    Ok(url)
}
pub fn curseforge_project_website(kind: &str, slug: &str) -> Result<reqwest::Url> {
    if slug.is_empty()
        || !slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        bail!("Invalid CurseForge project slug");
    }
    let category = curseforge_category(kind)?;
    Ok(reqwest::Url::parse(&format!(
        "https://www.curseforge.com/minecraft/{category}/{slug}"
    ))?)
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
fn search_curseforge_index(
    client: &Client,
    query: &str,
    kind: &str,
    profile: Option<&Profile>,
    offset: u32,
) -> Result<CatalogPage> {
    let endpoint = if kind == "modpack" {
        "modpacks"
    } else {
        "mods"
    };
    let mut params = vec![
        ("launchers", "curseforge".to_owned()),
        ("limit", "24".into()),
        ("page", (offset / 24 + 1).to_string()),
        ("q", query.trim().to_owned()),
    ];
    if query.trim().is_empty() {
        params.push(("sort", "downloads".into()));
    }
    if kind != "modpack" {
        params.push(("type", kind.into()));
        if let Some(profile) = profile {
            params.push(("versions", profile.version.clone()));
            if kind == "mod" && profile.loader != "vanilla" {
                params.push(("loaders", profile.loader.clone()));
            }
        }
    }
    let response: Value = client
        .get(format!("{MODPACK_INDEX}/{endpoint}"))
        .header(
            "User-Agent",
            concat!(
                "GaritaLauncher/",
                env!("CARGO_PKG_VERSION"),
                " (https://github.com/angelgonzaaleezz/GaritaLauncher)"
            ),
        )
        .query(&params)
        .send()?
        .error_for_status()?
        .json()?;
    let entries = response["data"]
        .as_array()
        .context("Invalid Modpack Index response")?;
    let items: Vec<_> = entries
        .iter()
        .filter_map(|entry| {
            let url = reqwest::Url::parse(entry["links"]["curseforge"].as_str()?).ok()?;
            let slug = url.path_segments()?.last()?;
            let official = curseforge_project_website(kind, slug).ok()?;
            if url != official {
                return None;
            }
            let author = entry["authors"]
                .as_array()
                .map(|authors| {
                    authors
                        .iter()
                        .filter_map(|author| author["name"].as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            Some(Project {
                id: slug.into(),
                title: str_or(entry, "name"),
                description: str_or(entry, "summary"),
                icon: str_or(entry, "thumbnail_url"),
                downloads: entry["download_count"].as_u64().unwrap_or(0),
                author,
                kind: kind.into(),
                source: "curseforge-index".into(),
                install_id: if kind == "mod"
                    || (kind != "world" && entry["links"]["modrinth"].is_string())
                {
                    entry["curse_info"]["curse_id"]
                        .as_u64()
                        .filter(|id| *id != 0)
                        .map(|id| id.to_string())
                } else {
                    None
                },
            })
        })
        .collect();
    if items.is_empty() && kind == "mod" && profile.is_some() && !query.trim().is_empty() {
        let mut page = search_curseforge_index(client, query, kind, None, offset)?;
        page.filter_relaxed = !page.items.is_empty();
        return Ok(page);
    }
    let has_more = response["links"]["next"].as_str().is_some();
    Ok(CatalogPage {
        items,
        has_more,
        filter_relaxed: false,
    })
}
pub fn search(
    store: &Store,
    query: &str,
    kind: &str,
    source: &str,
    profile: Option<&Profile>,
    offset: u32,
) -> Result<Vec<Project>> {
    Ok(search_page(store, query, kind, source, profile, offset)?.items)
}
pub fn search_page(
    store: &Store,
    query: &str,
    kind: &str,
    source: &str,
    profile: Option<&Profile>,
    offset: u32,
) -> Result<CatalogPage> {
    if class(kind) == 0 {
        bail!("Unsupported catalog type");
    }
    let client = http()?;
    if source == "curseforge" {
        let key = store.settings()?.curseforge_key;
        if key.is_empty() && matches!(kind, "mod" | "modpack") {
            if let Ok(page) = search_moddex(&client, query, kind, profile, offset) {
                if !page.items.is_empty() || offset > 0 {
                    return Ok(page);
                }
            }
            match search_curseforge_index(&client, query, kind, profile, offset) {
                Ok(page) => return Ok(page),
                Err(error) if kind == "mod" => {
                    eprintln!("Alternative catalog unavailable: {error:#}")
                }
                Err(error) => return Err(error),
            }
        }
        if key.is_empty() && kind != "mod" && kind != "world" {
            return search_curseforge_index(&client, query, kind, profile, offset);
        }
        if key.is_empty() && kind == "world" {
            bail!("Browse worlds on the official CurseForge website");
        }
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
        let result = match cf_mods(&client, &key, "/mods/search", &params) {
            Ok(result)
                if !key.is_empty() || result.as_array().is_some_and(|items| !items.is_empty()) =>
            {
                result
            }
            Err(error) if key.is_empty() => {
                eprintln!("MCIM search unavailable: {error:#}");
                return search_curseforge_index(&client, query, kind, profile, offset);
            }
            Ok(_) if key.is_empty() => {
                return search_curseforge_index(&client, query, kind, profile, offset)
            }
            other => other?,
        };
        let entries = result.as_array().context("Invalid CurseForge response")?;
        let items: Vec<_> = entries
            .iter()
            .filter_map(|v| {
                Some(Project {
                    id: if key.is_empty() {
                        v["slug"].as_str()?.to_owned()
                    } else {
                        v["id"].to_string()
                    },
                    title: str_or(v, "name"),
                    description: str_or(v, "summary"),
                    icon: str_or(&v["logo"], "thumbnailUrl"),
                    downloads: v["downloadCount"].as_u64().unwrap_or(0),
                    author: v["authors"][0]["name"].as_str().unwrap_or("").into(),
                    kind: kind.into(),
                    source: if key.is_empty() {
                        "curseforge-mcim".into()
                    } else {
                        source.into()
                    },
                    install_id: if key.is_empty() && v["allowModDistribution"] == true {
                        v["id"]
                            .as_u64()
                            .filter(|id| *id != 0)
                            .map(|id| id.to_string())
                    } else {
                        None
                    },
                })
            })
            .collect();
        return Ok(CatalogPage {
            has_more: entries.len() == 24,
            items,
            filter_relaxed: false,
        });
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
    let items: Vec<_> = data["hits"]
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
            install_id: None,
        })
        .collect();
    Ok(CatalogPage {
        has_more: items.len() == 24,
        items,
        filter_relaxed: false,
    })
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
                                    install_id: None,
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
// Recover managed project identities for MRPACK imports, including older profiles.
fn hydrate_imported_pack(store: &Store, id: &str) -> Result<()> {
    let dir = store.directory(id)?;
    let imported = dir.join("garita-imported-pack.json");
    if !imported.is_file() {
        return Ok(());
    }
    let profile = store.profile(id)?;
    let manifest = read_json(&imported)?;
    let mut items = installed(store, id)?;
    let mut candidates = Vec::new();
    for entry in manifest["files"].as_array().into_iter().flatten() {
        if entry["env"]["client"] == "unsupported" {
            continue;
        }
        let Some(relative) = entry["path"].as_str() else {
            continue;
        };
        let Some((parent, name)) = relative.split_once('/') else {
            continue;
        };
        let kind = match parent {
            "mods" => "mod",
            "shaderpacks" => "shader",
            "resourcepacks" => "resourcepack",
            _ => continue,
        };
        if name.contains('/')
            || items
                .iter()
                .any(|item| item.kind == kind && item.file == name)
        {
            continue;
        }
        let Some(hash) = entry["hashes"]["sha1"]
            .as_str()
            .filter(|hash| hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
        else {
            continue;
        };
        let path = safe_join(&dir, relative)?;
        let check = if path.is_file() {
            path
        } else {
            safe_join(&dir, &format!("{relative}.disabled"))?
        };
        if verified_file(&check, Some(("sha1", hash)), entry["fileSize"].as_u64())? {
            candidates.push((kind, name, hash));
        }
    }
    if candidates.is_empty() {
        return Ok(());
    }
    let client = http()?;
    let mut versions = HashMap::new();
    for chunk in candidates.chunks(100) {
        let response: Value = client.post(format!("{MODRINTH}/version_files")).timeout(Duration::from_secs(30))
            .json(&json!({"hashes":chunk.iter().map(|(_,_,hash)| *hash).collect::<Vec<_>>(),"algorithm":"sha1"}))
            .send()?.error_for_status()?.json()?;
        for (hash, version) in response
            .as_object()
            .context("Invalid Modrinth version lookup")?
        {
            versions.insert(hash.clone(), version.clone());
        }
    }
    for (kind, name, hash) in candidates {
        let Some(version) = versions.get(hash) else {
            continue;
        };
        if !compatible(version, &profile, kind) {
            continue;
        }
        let project = string(version, "project_id")?;
        let Some(file) = version["files"]
            .as_array()
            .and_then(|files| files.iter().find(|file| file["hashes"]["sha1"] == hash))
        else {
            continue;
        };
        if items
            .iter()
            .any(|item| item.source == "modrinth" && item.project == project)
        {
            continue;
        }
        let mut requires = Vec::new();
        let mut conflicts = Vec::new();
        for dep in version["dependencies"].as_array().into_iter().flatten() {
            let project_id = dep["project_id"].as_str().or_else(|| {
                versions
                    .values()
                    .find(|v| v["id"] == dep["version_id"])
                    .and_then(|v| v["project_id"].as_str())
            });
            if let Some(project_id) = project_id {
                match dep["dependency_type"].as_str() {
                    Some("required") => requires.push(project_id.into()),
                    Some("incompatible") => conflicts.push(project_id.into()),
                    _ => {}
                }
            }
        }
        items.push(Installed {
            project: project.into(),
            version: string(version, "id")?.into(),
            name: version["name"].as_str().unwrap_or(name).into(),
            file: name.into(),
            url: string(file, "url")?.into(),
            sha1: hash.into(),
            sha512: string(&file["hashes"], "sha512")?.into(),
            size: file["size"].as_u64().context("File size missing")?,
            source: "modrinth".into(),
            curseforge_project: None,
            kind: kind.into(),
            conflicts,
            requires,
            pinned: false,
        });
    }
    write_installed(store, id, &items)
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
    if version["project_id"] != metadata["id"] {
        bail!("Modrinth version does not belong to the requested project");
    }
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
            curseforge_project: None,
            kind: kind.into(),
            conflicts,
            requires,
            pinned: exact.is_some(),
        },
    );
    visiting.remove(project);
    Ok(())
}
fn cf_file_compatible(file: &Value, profile: &Profile, kind: &str) -> bool {
    file["isAvailable"] == true
        && file["isServerPack"] != true
        && file["gameVersions"].as_array().is_some_and(|versions| {
            versions.iter().any(|v| v == profile.version.as_str())
                && (kind != "mod"
                    || versions.iter().any(|v| {
                        v.as_str()
                            .is_some_and(|s| s.eq_ignore_ascii_case(&profile.loader))
                    }))
        })
}
fn official_cf_cdn(parsed: &reqwest::Url) -> bool {
    parsed.scheme() == "https"
        && matches!(
            parsed.host_str(),
            Some("edge.forgecdn.net" | "mediafilez.forgecdn.net" | "media.forgecdn.net")
        )
        && parsed.path().starts_with("/files/")
        && parsed.username().is_empty()
        && parsed.password().is_none()
}
fn mcim_download_url(file: &Value) -> Result<&str> {
    let url = file["downloadUrl"]
        .as_str()
        .context("No authorized CurseForge download URL; use the official project page")?;
    if !official_cf_cdn(&reqwest::Url::parse(url)?) {
        bail!("MCIM did not provide an official CurseForge file URL");
    }
    Ok(url)
}
fn download_catalog_file(
    client: &Client,
    url: &str,
    path: &Path,
    hash: Option<(&str, &str)>,
    size: Option<u64>,
    key: &str,
) -> Result<()> {
    let parsed = reqwest::Url::parse(url)?;
    if !key.is_empty() && official_cf_cdn(&parsed) {
        let mut headers = reqwest::header::HeaderMap::new();
        let mut value = reqwest::header::HeaderValue::from_str(key)?;
        value.set_sensitive(true);
        headers.insert("x-api-key", value);
        let authorized = Client::builder()
            .user_agent(concat!("GaritaLauncher/", env!("CARGO_PKG_VERSION")))
            .default_headers(headers)
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(180))
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() >= 5 || !official_cf_cdn(attempt.url()) {
                    attempt.error("Untrusted CurseForge redirect")
                } else {
                    attempt.follow()
                }
            }))
            .build()?;
        return download(&authorized, url, path, hash, size);
    }
    download(client, url, path, hash, size).map_err(|error| {
        if official_cf_cdn(&parsed)
            && error
                .downcast_ref::<reqwest::Error>()
                .and_then(|e| e.status())
                == Some(reqwest::StatusCode::UNAUTHORIZED)
        {
            error.context("CurseForge requires an authorized API key for this download")
        } else {
            error
        }
    })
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
    if key.is_empty() && matches!(kind, "mod" | "shader" | "resourcepack") && exact.is_none() {
        // A release published by the same author on Modrinth is independent of
        // CurseForge mirror availability and can use the normal dependency resolver.
        if items
            .values()
            .any(|item| matches_project(item, "curseforge", project))
        {
            return Ok(());
        }
        if let Some(alternate) = linked_modrinth(client, project, kind) {
            let mut trial = items.clone();
            if resolve_mr(
                client,
                profile,
                &alternate,
                None,
                kind,
                &mut trial,
                &mut visiting.clone(),
            )
            .is_ok()
            {
                if let Some(item) = trial.get_mut(&alternate) {
                    item.curseforge_project = Some(project.into());
                    *items = trial;
                    return Ok(());
                }
            }
        }
    }
    if let Some(item) = items.get(project) {
        if exact.is_some_and(|e| e != item.version) {
            bail!("Conflicting required versions");
        }
        return Ok(());
    }
    if !visiting.insert(project.into()) {
        return Ok(());
    }
    if project.is_empty() || !project.bytes().all(|b| b.is_ascii_digit()) {
        bail!("Invalid CurseForge project ID");
    }
    if key.is_empty() && kind != "mod" {
        bail!("An authorized CurseForge API key is required for automatic installation of this content type");
    }
    let meta = cf_mods(client, key, &format!("/mods/{project}"), &[])?;
    if meta["allowModDistribution"] == false
        || (key.is_empty() && meta["allowModDistribution"] != true)
    {
        bail!(
            "Author has not permitted third-party distribution; install manually from CurseForge"
        );
    }
    if key.is_empty() && (meta["id"].to_string() != project || meta["isAvailable"] != true) {
        bail!("MCIM could not verify the CurseForge project");
    }
    let cached = if key.is_empty() {
        meta["latestFiles"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|file| {
                cf_file_compatible(file, profile, kind)
                    && exact.is_none_or(|id| file["id"].to_string() == id)
            })
            .max_by_key(|file| file["id"].as_u64().unwrap_or(0))
            .cloned()
    } else {
        None
    };
    let file = if let Some(file) = cached {
        file
    } else if let Some(id) = exact {
        cf_mods(client, key, &format!("/mods/{project}/files/{id}"), &[])?
    } else {
        let mut query = vec![
            ("gameVersion", profile.version.clone()),
            ("pageSize", "50".into()),
        ];
        if kind == "mod" {
            query.push(("modLoaderType", loader_type(&profile.loader).to_string()));
        }
        cf_mods(client, key, &format!("/mods/{project}/files"), &query)?
            .as_array()
            .and_then(|a| {
                a.iter().find(|v| {
                    if key.is_empty() {
                        cf_file_compatible(v, profile, kind)
                    } else {
                        v["isAvailable"] == true
                    }
                })
            })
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
    if key.is_empty() {
        if !cf_file_compatible(&file, profile, kind)
            || file["modId"].to_string() != project
            || file["id"].as_u64().is_none()
            || exact.is_some_and(|id| file["id"].to_string() != id)
            || !file["dependencies"].is_array()
        {
            bail!("MCIM could not verify the compatible file and dependencies");
        }
        mcim_download_url(&file)?;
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
            curseforge_project: None,
            kind: kind.into(),
            conflicts,
            requires,
            pinned: exact.is_some(),
        },
    );
    visiting.remove(project);
    Ok(())
}
pub(crate) fn matches_project(item: &Installed, source: &str, project: &str) -> bool {
    (item.source == source && item.project == project)
        || (source == "curseforge" && item.curseforge_project.as_deref() == Some(project))
}
fn same_project(a: &Installed, b: &Installed) -> bool {
    matches_project(a, &b.source, &b.project)
        || matches_project(b, &a.source, &a.project)
        || (a.curseforge_project.is_some() && a.curseforge_project == b.curseforge_project)
}
fn apply(store: &Store, profile: &Profile, new: Vec<Installed>, progress: Progress) -> Result<()> {
    let dir = store.directory(&profile.id)?;
    let old = installed(store, &profile.id)?;
    let mut merged = old.clone();
    let mut new = new;
    for item in &mut new {
        if item.curseforge_project.is_none() && item.source == "modrinth" {
            item.curseforge_project = old
                .iter()
                .find(|v| same_project(v, item))
                .and_then(|v| v.curseforge_project.clone());
        }
        if old.iter().filter(|v| same_project(v, item)).count() > 1 {
            bail!(
                "Multiple installed copies of {}; remove the duplicate before updating",
                item.name
            );
        }
        merged.retain(|v| !same_project(v, item));
        merged.push(item.clone());
    }
    let active_after = |item: &Installed| {
        let root = dir.join(folder(&item.kind).unwrap_or("mods"));
        if let Some(previous) = old.iter().find(|v| same_project(v, item)) {
            if root.join(format!("{}.disabled", previous.file)).is_file() {
                return false;
            }
        }
        new.iter().any(|v| same_project(v, item)) || root.join(&item.file).is_file()
    };
    for item in merged.iter().filter(|item| active_after(item)) {
        if let Some(conflict) = merged.iter().find(|v| {
            active_after(v)
                && item
                    .conflicts
                    .iter()
                    .any(|id| matches_project(v, &item.source, id))
        }) {
            bail!("Declared conflict: {} / {}", item.name, conflict.name);
        }
        for dependency in &item.requires {
            if !merged.iter().any(|candidate| {
                matches_project(candidate, &item.source, dependency) && active_after(candidate)
            }) {
                bail!("{} requires an enabled dependency: {dependency}", item.name);
            }
        }
    }
    let stage = tempfile::tempdir_in(&dir)?;
    let client = http()?;
    let key = store.settings()?.curseforge_key;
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
            && !old
                .iter()
                .any(|v| v.file == item.file && same_project(v, item))
        {
            bail!("An unmanaged file already exists: {}", item.file);
        }
        let download_path = stage.path().join(format!("{i}.download"));
        download_catalog_file(
            &client,
            &item.url,
            &download_path,
            Some(if item.sha512.is_empty() {
                ("sha1", &item.sha1)
            } else {
                ("sha512", &item.sha512)
            }),
            Some(item.size),
            &key,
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
            let previous = old.iter().find(|v| same_project(v, item));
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
    if source == "curseforge-index" {
        bail!("Download from the official CurseForge project page and import the file locally");
    }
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
        download_catalog_file(
            &client,
            &item.url,
            &archive,
            Some(("sha1", &item.sha1)),
            Some(item.size),
            &store.settings()?.curseforge_key,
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
    // Unknown local metadata is reported in SmartMods rather than guessed.
    zip::ZipArchive::new(fs::File::open(path)?)?;
    if kind == "mod" && crate::mod_audit::incompatible_loader(path, &profile.loader)? {
        bail!("The mod metadata targets a different mod loader than this installation");
    }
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

fn mod_path(store: &Store, id: &str, name: &str) -> Result<std::path::PathBuf> {
    let root = store.directory(id)?.join("mods");
    let path = safe_join(&root, name)?;
    if path.parent() != Some(root.as_path())
        || !path.is_file()
        || !(name.ends_with(".jar") || name.ends_with(".jar.disabled"))
    {
        bail!("Invalid mod file");
    }
    Ok(path)
}
fn check_mod_removal(items: &[Installed], root: &Path, name: &str) -> Result<()> {
    let filename = name.strip_suffix(".disabled").unwrap_or(name);
    if let Some(item) = items
        .iter()
        .find(|item| item.kind == "mod" && item.file == filename)
    {
        if let Some(parent) = items.iter().find(|parent| {
            parent.kind == "mod"
                && root.join(&parent.file).is_file()
                && parent
                    .requires
                    .iter()
                    .any(|id| matches_project(item, &parent.source, id))
        }) {
            bail!(
                "{} is required by enabled mod {}. Disable or remove that mod first.",
                item.name,
                parent.name
            );
        }
    }
    Ok(())
}
pub fn toggle_mod(store: &Store, id: &str, name: &str) -> Result<()> {
    let path = mod_path(store, id, name)?;
    let root = path.parent().context("Missing mods directory")?;
    let items = installed(store, id)?;
    if let Some(filename) = name.strip_suffix(".disabled") {
        if let Some(item) = items
            .iter()
            .find(|item| item.kind == "mod" && item.file == filename)
        {
            for dependency in &item.requires {
                if !items.iter().any(|candidate| {
                    matches_project(candidate, &item.source, dependency)
                        && root.join(&candidate.file).is_file()
                }) {
                    bail!(
                        "Enable required dependency {dependency} before {}",
                        item.name
                    );
                }
            }
            for other in items.iter().filter(|v| root.join(&v.file).is_file()) {
                if item
                    .conflicts
                    .iter()
                    .any(|id| matches_project(other, &item.source, id))
                    || other
                        .conflicts
                        .iter()
                        .any(|id| matches_project(item, &other.source, id))
                {
                    bail!("Declared conflict: {} / {}", item.name, other.name);
                }
            }
        }
    } else {
        check_mod_removal(&items, root, name)?;
    }
    store.toggle(id, name)
}
pub fn remove_mod(store: &Store, id: &str, name: &str) -> Result<()> {
    let path = mod_path(store, id, name)?;
    let root = path.parent().context("Missing mods directory")?;
    let mut items = installed(store, id)?;
    check_mod_removal(&items, root, name)?;
    store.backup(id, "mods")?;
    let stage = tempfile::tempdir_in(root)?;
    let saved = stage.path().join("removed");
    fs::rename(&path, &saved)?;
    let filename = name.strip_suffix(".disabled").unwrap_or(name);
    items.retain(|item| item.kind != "mod" || item.file != filename);
    if let Err(error) = write_installed(store, id, &items) {
        fs::rename(saved, path)?;
        return Err(error);
    }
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
    if source == "curseforge-index" {
        bail!("Download the pack from CurseForge and import its installed instance folder");
    }
    if !project
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        bail!("Invalid project ID");
    }
    let client = http()?;
    if source == "curseforge" && store.settings()?.curseforge_key.is_empty() {
        let alternate = linked_modrinth(&client, project, "modpack").context("This modpack has no verified Modrinth release. Download its official CurseForge pack and import the installed instance")?;
        return download_pack(store, &alternate, "modrinth", progress);
    }
    let stage = tempfile::tempdir_in(&store.root)?;
    let path = stage.path().join("pack.zip");
    progress("Modpack", 0, 1);
    if source == "curseforge" {
        let key = store.settings()?.curseforge_key;
        let result = cf(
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
        download_catalog_file(
            &client,
            url,
            &path,
            Some(("sha1", sha1)),
            file["fileLength"].as_u64(),
            &key,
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
    edit_collection(store, id, name, None)
}
pub fn edit_collection(
    store: &Store,
    id: &str,
    name: &str,
    collection_id: Option<&str>,
) -> Result<Collection> {
    let name = name.trim();
    if name.is_empty() || name.len() > 128 {
        bail!("Invalid collection name");
    }
    hydrate_imported_pack(store, id)?;
    let dir = store.directory(id)?.join("mods");
    let projects = installed(store, id)?
        .into_iter()
        .filter(|item| item.kind == "mod" && dir.join(&item.file).is_file())
        .collect::<Vec<_>>();
    if projects.is_empty() {
        bail!("The installation has no active catalog-managed mods");
    }
    let mut list = collections(store)?;
    let collection = Collection {
        id: collection_id
            .map(str::to_owned)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
        name: name.into(),
        projects,
    };
    if let Some(id) = collection_id {
        let current = list
            .iter_mut()
            .find(|item| item.id == id)
            .context("Collection not found")?;
        *current = collection.clone();
    } else {
        list.push(collection.clone());
    }
    store.set("collections", &list)?;
    Ok(collection)
}
pub fn rename_collection(store: &Store, id: &str, name: &str) -> Result<()> {
    let name = name.trim();
    if name.is_empty() || name.len() > 128 {
        bail!("Invalid collection name");
    }
    let mut list = collections(store)?;
    list.iter_mut()
        .find(|item| item.id == id)
        .context("Collection not found")?
        .name = name.into();
    store.set("collections", &list)
}
pub fn delete_collection(store: &Store, id: &str) -> Result<()> {
    let mut list = collections(store)?;
    let index = list
        .iter()
        .position(|item| item.id == id)
        .context("Collection not found")?;
    list.remove(index);
    store.set("collections", &list)
}
fn mod_roots(items: &[Installed]) -> Vec<&Installed> {
    let roots = items
        .iter()
        .filter(|item| {
            item.kind == "mod"
                && !items.iter().any(|parent| {
                    parent
                        .requires
                        .iter()
                        .any(|id| matches_project(item, &parent.source, id))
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
            if let Some(resolved) = items.get_mut(&item.project) {
                if resolved.curseforge_project.is_none() {
                    resolved.curseforge_project = item.curseforge_project.clone();
                }
            }
        }
    }
    store.backup(id, "mods")?;
    apply(store, &profile, items.into_values().collect(), progress)
}
pub fn update(store: &Store, id: &str, progress: Progress) -> Result<usize> {
    let profile = store.profile(id)?;
    hydrate_imported_pack(store, id)?;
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
    let dir = store.directory(id)?;
    let mut changed = Vec::new();
    for item in items.into_values() {
        if needs_update(&dir, &old, &item)? {
            changed.push(item);
        }
    }
    if changed.is_empty() {
        return Ok(0);
    }
    store.backup(id, "mods")?;
    let count = changed.len();
    apply(store, &profile, changed, progress)?;
    Ok(count)
}
fn needs_update(dir: &Path, old: &[Installed], item: &Installed) -> Result<bool> {
    let Some(previous) = old.iter().find(|old| same_project(old, item)) else {
        return Ok(true);
    };
    if previous.source != item.source
        || previous.version != item.version
        || previous.sha1 != item.sha1
    {
        return Ok(true);
    }
    let root = dir.join(folder(&item.kind)?);
    let active = safe_join(&root, &previous.file)?;
    let local = if active.is_file() {
        active
    } else {
        safe_join(&root, &format!("{}.disabled", previous.file))?
    };
    Ok(!verified_file(
        &local,
        Some(("sha1", &item.sha1)),
        Some(item.size),
    )?)
}
#[derive(Debug, Serialize)]
pub struct UpdateReport {
    pub available: Vec<String>,
    pub unavailable: Vec<String>,
}
pub fn check_updates(store: &Store, id: &str) -> Result<UpdateReport> {
    let profile = store.profile(id)?;
    hydrate_imported_pack(store, id)?;
    let old = installed(store, id)?;
    let key = store.settings()?.curseforge_key;
    let client = http()?;
    let dir = store.directory(id)?;
    let mut report = UpdateReport {
        available: vec![],
        unavailable: vec![],
    };
    for item in mod_roots(&old) {
        let mut items = HashMap::new();
        let result = if item.source == "curseforge" {
            resolve_cf(
                &client,
                &key,
                &profile,
                &item.project,
                None,
                "mod",
                &mut items,
                &mut HashSet::new(),
            )
        } else {
            resolve_mr(
                &client,
                &profile,
                &item.project,
                None,
                "mod",
                &mut items,
                &mut HashSet::new(),
            )
        };
        if let Err(error) = result {
            report.unavailable.push(format!("{}: {error:#}", item.name));
            continue;
        }
        for candidate in items.values() {
            if needs_update(&dir, &old, candidate)? && !report.available.contains(&candidate.name) {
                report.available.push(candidate.name.clone());
            }
        }
    }
    report.available.sort();
    Ok(report)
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
            if let Err(error) = hydrate_imported_pack(store, &profile.id) {
                eprintln!("Imported pack metadata will be retried on update: {error:#}");
            }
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
    let dir = store.directory(id)?;
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
    {
        let mut files = Vec::new();
        for name in store
            .files(id, "mods")?
            .into_iter()
            .filter(|name| name.ends_with(".jar"))
        {
            let item = items
                .iter()
                .find(|item| item.kind == "mod" && item.file == name && item.source == "curseforge")
                .with_context(|| {
                    format!("CurseForge export requires an exact CurseForge file ID: {name}")
                })?;
            let project_id = item.project.parse::<u64>()?;
            let file_id = item.version.parse::<u64>()?;
            if project_id == 0
                || file_id == 0
                || !verified_file(
                    &dir.join("mods").join(&name),
                    Some(("sha1", &item.sha1)),
                    Some(item.size),
                )?
            {
                bail!("The managed file changed: {name}");
            }
            files.push(json!({"projectID":project_id,"fileID":file_id,"required":true}));
        }
        let loaders = if profile.loader == "vanilla" {
            vec![]
        } else {
            if profile.loader_version.is_empty() {
                bail!("Select a specific loader version for reproducible packs");
            }
            vec![
                json!({"id":format!("{}-{}",profile.loader,profile.loader_version),"primary":true}),
            ]
        };
        let manifest = json!({"manifestType":"minecraftModpack","manifestVersion":1,"name":profile.name,"version":"1.0.0","minecraft":{"version":profile.version,"modLoaders":loaders},"files":files,"overrides":"overrides"});
        return write_pack_archive(path, &dir, "manifest.json", &manifest);
    }
    if items.iter().any(|i| i.source != "modrinth") {
        bail!("MRPACK export supports Modrinth-managed content only. Use CurseForge ZIP for CurseForge-managed mods.");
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
    let mut files = Vec::new();
    for item in &items {
        let relative = format!("{}/{}", folder(&item.kind)?, item.file);
        let local = safe_join(&dir, &relative)?;
        if !local.is_file() {
            continue;
        }
        if !verified_file(&local, Some(("sha512", &item.sha512)), Some(item.size))? {
            bail!("Managed file changed: {}", item.file);
        }
        files.push(json!({"path":relative,"hashes":{"sha1":item.sha1,"sha512":item.sha512},"downloads":[item.url],"fileSize":item.size,"env":{"client":"required","server":"optional"}}));
    }
    let imported = dir.join("garita-imported-pack.json");
    if imported.is_file() {
        let manifest = read_json(&imported)?;
        for entry in manifest["files"].as_array().into_iter().flatten() {
            let relative = string(entry, "path")?;
            if !files.iter().any(|f| f["path"] == relative) && safe_join(&dir, relative)?.is_file()
            {
                let hash = string(&entry["hashes"], "sha512")?;
                if !verified_file(
                    &safe_join(&dir, relative)?,
                    Some(("sha512", hash)),
                    entry["fileSize"].as_u64(),
                )? {
                    bail!("Imported pack file changed: {relative}");
                }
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
    write_pack_archive(path, &dir, "modrinth.index.json", &manifest)
}
fn write_pack_archive(
    path: &Path,
    dir: &Path,
    manifest_name: &str,
    manifest: &Value,
) -> Result<()> {
    let parent = path.parent().context("Missing pack destination")?;
    let mut output = tempfile::NamedTempFile::new_in(parent)?;
    let mut writer = zip::ZipWriter::new(output.as_file_mut());
    writer.start_file(manifest_name, zip::write::SimpleFileOptions::default())?;
    writer.write_all(&serde_json::to_vec_pretty(manifest)?)?;
    for directory in ["config", "defaultconfigs", "kubejs", "scripts"] {
        let root = dir.join(directory);
        if root.is_dir() {
            add_pack_overrides(&mut writer, dir, &root)?;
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
        ("duplicate mod","Multiple copies of a mod were detected. Check the duplicate IDs in SmartMods."),
        ("mod loading has failed","Forge or NeoForge rejected one or more mods. Check the listed mod IDs and required versions."),
        ("noclassdeffounderror","A required class was missing. Check the first named mod and its dependencies."),
        ("failed to download","A required file could not be downloaded. Check your network connection and prepare the profile again."),
        ("java heap space","The Java heap ran out of memory. Review the allocated RAM."),
    ] {if text.contains(pattern){findings.push(message.into());}}
    findings
}
