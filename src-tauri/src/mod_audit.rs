use crate::{
    catalog::{installed, matches_project},
    storage::Store,
};
use anyhow::Result;
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Read,
    path::Path,
};

#[derive(Default)]
struct Metadata {
    loaders: HashSet<&'static str>,
    ids: HashSet<String>,
    requires: HashSet<String>,
    conflicts: HashSet<String>,
}

fn read_entry(archive: &mut zip::ZipArchive<fs::File>, name: &str) -> Option<String> {
    let file = archive.by_name(name).ok()?;
    if file.size() > 512 * 1024 {
        return None;
    }
    let mut text = String::new();
    file.take(512 * 1024).read_to_string(&mut text).ok()?;
    Some(text)
}

fn metadata(path: &Path) -> Result<Metadata> {
    let mut archive = zip::ZipArchive::new(fs::File::open(path)?)?;
    let mut result = Metadata::default();
    if let Some(text) = read_entry(&mut archive, "fabric.mod.json") {
        if let Ok(data) = serde_json::from_str::<Value>(&text) {
            result.loaders.insert("fabric");
            if let Some(id) = data["id"].as_str() {
                result.ids.insert(id.into());
            }
            for provided in data["provides"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                result.ids.insert(provided.into());
            }
            if let Some(dependencies) = data["depends"].as_object() {
                result.requires.extend(dependencies.keys().cloned());
            }
            for field in ["breaks", "conflicts"] {
                if let Some(conflicts) = data[field].as_object() {
                    result.conflicts.extend(conflicts.keys().cloned());
                }
            }
        }
    }
    for (name, loaders) in [
        ("META-INF/mods.toml", &["forge", "neoforge"][..]),
        ("META-INF/neoforge.mods.toml", &["neoforge"][..]),
    ] {
        if let Some(text) = read_entry(&mut archive, name) {
            if let Ok(data) = text.parse::<toml::Value>() {
                result.loaders.extend(loaders.iter().copied());
                for entry in data
                    .get("mods")
                    .and_then(toml::Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    if let Some(id) = entry.get("modId").and_then(toml::Value::as_str) {
                        result.ids.insert(id.into());
                    }
                }
                if let Some(dependencies) = data.get("dependencies").and_then(toml::Value::as_table)
                {
                    for entries in dependencies.values().filter_map(toml::Value::as_array) {
                        for entry in entries {
                            let Some(id) = entry.get("modId").and_then(toml::Value::as_str) else {
                                continue;
                            };
                            if entry.get("mandatory").and_then(toml::Value::as_bool) == Some(true)
                                || entry.get("type").and_then(toml::Value::as_str)
                                    == Some("required")
                            {
                                result.requires.insert(id.into());
                            }
                            if entry.get("type").and_then(toml::Value::as_str)
                                == Some("incompatible")
                            {
                                result.conflicts.insert(id.into());
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(result)
}

pub fn incompatible_loader(path: &Path, loader: &str) -> Result<bool> {
    let metadata = metadata(path)?;
    Ok(!metadata.loaders.is_empty() && !metadata.loaders.contains(loader))
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Audit {
    pub findings: Vec<String>,
    pub unknown: usize,
}

pub fn audit(store: &Store, id: &str) -> Result<Audit> {
    let profile = store.profile(id)?;
    let directory = store.directory(id)?.join("mods");
    let mut result = Audit::default();
    let mut ids: HashMap<String, String> = HashMap::new();
    let mut mods = Vec::new();
    let files = store.files(id, "mods")?;
    for name in files.iter().filter(|name| name.ends_with(".jar")) {
        match metadata(&directory.join(name)) {
            Ok(meta) => {
                if meta.loaders.is_empty() || meta.ids.is_empty() {
                    result.unknown += 1;
                }
                if !meta.loaders.is_empty() && !meta.loaders.contains(profile.loader.as_str()) {
                    result.findings.push(format!(
                        "{name}: metadata does not declare support for {}",
                        profile.loader
                    ));
                }
                for mod_id in &meta.ids {
                    if let Some(previous) = ids.insert(mod_id.clone(), name.clone()) {
                        result
                            .findings
                            .push(format!("Duplicate mod ID {mod_id}: {previous} / {name}"));
                    }
                }
                mods.push((name, meta));
            }
            Err(_) => result
                .findings
                .push(format!("{name}: invalid or unreadable JAR")),
        }
    }
    let builtin = [
        "minecraft",
        "java",
        "fabricloader",
        "forge",
        "neoforge",
        "quilt_loader",
    ];
    for (name, meta) in mods {
        for dep in &meta.requires {
            if !builtin.contains(&dep.as_str()) && !ids.contains_key(dep) {
                result.findings.push(format!(
                    "{name}: dependency {dep} not found among enabled mod IDs (it may be bundled)"
                ));
            }
        }
        for conflict in &meta.conflicts {
            if let Some(other) = ids.get(conflict) {
                result.findings.push(format!(
                    "{name}: declared conflict with {other} ({conflict})"
                ));
            }
        }
    }
    let managed = installed(store, id)?;
    let active = |file: &str| files.iter().any(|name| name == file);
    for item in managed
        .iter()
        .filter(|item| item.kind == "mod" && active(&item.file))
    {
        for dependency in &item.requires {
            if !managed.iter().any(|candidate| {
                matches_project(candidate, &item.source, dependency) && active(&candidate.file)
            }) {
                result.findings.push(format!(
                    "{}: required catalog dependency {dependency} is missing or disabled",
                    item.name
                ));
            }
        }
    }
    result.findings.sort();
    result.findings.dedup();
    Ok(result)
}
