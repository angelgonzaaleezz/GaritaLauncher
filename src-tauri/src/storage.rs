use crate::util::{copy_tree, now, safe_join};
use anyhow::{bail, Context, Result};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub version: String,
    pub loader: String,
    pub loader_version: String,
    pub installed: bool,
    pub play_seconds: i64,
    pub last_played: Option<i64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub language: String,
    pub accent: String,
    pub ram: u32,
    pub java: String,
    pub microsoft_client: String,
    pub auto_backup: bool,
    pub auto_update: bool,
    pub curseforge_key: String,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "ca".into(),
            accent: "#ffdf89".into(),
            ram: 4096,
            java: String::new(),
            microsoft_client: String::new(),
            auto_backup: true,
            auto_update: false,
            curseforge_key: String::new(),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub name: String,
    pub uuid: String,
    pub verified: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccountMode {
    #[default]
    Premium,
    Offline,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfflineAccount {
    pub name: String,
    pub uuid: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AccountSelection {
    pub mode: AccountMode,
    pub offline: Option<OfflineAccount>,
}

pub struct Store {
    pub root: PathBuf,
}
impl Store {
    pub fn new(root: PathBuf) -> Result<Self> {
        fs::create_dir_all(&root)?;
        let store = Self { root };
        store.db()?.execute_batch(
            "CREATE TABLE IF NOT EXISTS profiles (id TEXT PRIMARY KEY, name TEXT NOT NULL, version TEXT NOT NULL, loader TEXT NOT NULL, loader_version TEXT NOT NULL, installed INTEGER DEFAULT 0, play_seconds INTEGER DEFAULT 0, last_played INTEGER);
             CREATE TABLE IF NOT EXISTS config (key TEXT PRIMARY KEY, value TEXT NOT NULL);"
        )?;
        Ok(store)
    }
    fn db(&self) -> Result<Connection> {
        let db = Connection::open(self.root.join("launcher.sqlite3"))?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        Ok(db)
    }
    pub fn profiles(&self) -> Result<Vec<Profile>> {
        let db = self.db()?;
        let mut stmt = db.prepare("SELECT id,name,version,loader,loader_version,installed,play_seconds,last_played FROM profiles ORDER BY rowid DESC")?;
        let rows = stmt.query_map([], |r| {
            Ok(Profile {
                id: r.get(0)?,
                name: r.get(1)?,
                version: r.get(2)?,
                loader: r.get(3)?,
                loader_version: r.get(4)?,
                installed: r.get(5)?,
                play_seconds: r.get(6)?,
                last_played: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn profile(&self, id: &str) -> Result<Profile> {
        self.profiles()?
            .into_iter()
            .find(|p| p.id == id)
            .context("Installation not found")
    }
    pub fn create(
        &self,
        name: &str,
        version: &str,
        loader: &str,
        loader_version: &str,
    ) -> Result<Profile> {
        if name.trim().is_empty()
            || name.len() > 128
            || version.is_empty()
            || !matches!(loader, "vanilla" | "fabric" | "forge" | "neoforge")
        {
            bail!("Invalid installation");
        }
        for part in [version, loader_version] {
            if !part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
                || part == ".."
                || part == "."
            {
                bail!("Invalid version");
            }
        }
        let id = Uuid::new_v4().to_string();
        let directory = self.root.join("instances").join(&id);
        fs::create_dir_all(directory.join("mods"))?;
        self.db()?.execute(
            "INSERT INTO profiles(id,name,version,loader,loader_version) VALUES (?1,?2,?3,?4,?5)",
            params![id, name.trim(), version, loader, loader_version],
        )?;
        self.profile(&id)
    }
    pub fn directory(&self, id: &str) -> Result<PathBuf> {
        self.profile(id)?;
        safe_join(&self.root.join("instances"), id)
    }
    pub fn rename(&self, id: &str, name: &str) -> Result<Profile> {
        let name = name.trim();
        if name.is_empty() || name.len() > 128 {
            bail!("Invalid profile name");
        }
        self.profile(id)?;
        self.db()?
            .execute("UPDATE profiles SET name=?2 WHERE id=?1", params![id, name])?;
        self.profile(id)
    }
    pub fn discard_new(&self, id: &str) -> Result<()> {
        let dir = self.directory(id)?;
        self.db()?.execute(
            "DELETE FROM profiles WHERE id=?1 AND installed=0 AND play_seconds=0",
            [id],
        )?;
        fs::remove_dir_all(dir)?;
        Ok(())
    }
    pub fn installed(&self, id: &str) -> Result<()> {
        self.db()?
            .execute("UPDATE profiles SET installed=1 WHERE id=?1", [id])?;
        Ok(())
    }
    pub fn played(&self, id: &str, seconds: i64) -> Result<()> {
        self.db()?.execute(
            "UPDATE profiles SET play_seconds=play_seconds+?2,last_played=?3 WHERE id=?1",
            params![id, seconds, now()],
        )?;
        Ok(())
    }
    pub fn duplicate(&self, id: &str) -> Result<Profile> {
        let old = self.profile(id)?;
        let new = self.create(
            &format!("{} · Copy", old.name),
            &old.version,
            &old.loader,
            &old.loader_version,
        )?;
        if let Err(error) = copy_tree(&self.directory(id)?, &self.directory(&new.id)?) {
            self.discard_new(&new.id)?;
            return Err(error);
        }
        if old.installed {
            self.installed(&new.id)?;
        }
        self.profile(&new.id)
    }
    pub fn get<T: serde::de::DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let db = self.db()?;
        let mut stmt = db.prepare("SELECT value FROM config WHERE key=?1")?;
        let mut rows = stmt.query([key])?;
        match rows.next()? {
            Some(row) => {
                let value: String = row.get(0)?;
                Ok(Some(serde_json::from_str(&value)?))
            }
            None => Ok(None),
        }
    }
    pub fn set<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        self.db()?.execute("INSERT INTO config(key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",params![key,serde_json::to_string(value)?])?;
        Ok(())
    }
    pub fn settings(&self) -> Result<Settings> {
        Ok(self.get("settings")?.unwrap_or_default())
    }
    pub fn public_settings(&self) -> Result<(Settings, bool)> {
        let mut settings = self.settings()?;
        let configured = !settings.curseforge_key.trim().is_empty();
        settings.curseforge_key.clear();
        Ok((settings, configured))
    }
    pub fn save_settings(&self, mut settings: Settings, clear_curseforge_key: bool) -> Result<()> {
        settings.curseforge_key = if clear_curseforge_key {
            String::new()
        } else if settings.curseforge_key.trim().is_empty() {
            self.settings()?.curseforge_key
        } else {
            settings.curseforge_key.trim().to_owned()
        };
        self.set("settings", &settings)
    }
    pub fn account(&self) -> Result<Option<Account>> {
        Ok(self.get::<Option<Account>>("account")?.flatten())
    }
    pub fn account_selection(&self) -> Result<AccountSelection> {
        Ok(self.get("account_selection")?.unwrap_or_default())
    }
    pub fn select_account(
        &self,
        mode: AccountMode,
        name: Option<&str>,
    ) -> Result<AccountSelection> {
        let mut selection = self.account_selection()?;
        if mode == AccountMode::Offline {
            let name = name.context("Enter an offline username")?.trim();
            if !(3..=16).contains(&name.len())
                || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
            {
                bail!("Offline username must contain 3–16 letters, numbers or underscores");
            }
            if !selection
                .offline
                .as_ref()
                .is_some_and(|profile| profile.name == name)
            {
                use md5::{Digest, Md5};
                let hash = Md5::digest(format!("OfflinePlayer:{name}").as_bytes());
                let uuid = uuid::Builder::from_md5_bytes(hash.into()).into_uuid();
                // Existing offline launches used the verified account's UUID.
                // Keep that identity when the owner selects their original name.
                let legacy_uuid = self
                    .account()?
                    .filter(|account| account.name == name)
                    .and_then(|account| Uuid::parse_str(&account.uuid).ok());
                selection.offline = Some(OfflineAccount {
                    name: name.into(),
                    uuid: legacy_uuid.unwrap_or(uuid).simple().to_string(),
                });
            }
        }
        selection.mode = mode;
        self.set("account_selection", &selection)?;
        Ok(selection)
    }
    pub fn backup(&self, id: &str, folder: &str) -> Result<String> {
        if !matches!(folder, "saves" | "mods") {
            bail!("Invalid backup source");
        }
        let source = self.directory(id)?.join(folder);
        if !source.is_dir() {
            bail!("No files to back up");
        }
        let name = format!(
            "{}-{}",
            chrono::Utc::now().format("%Y%m%d-%H%M%S"),
            &Uuid::new_v4().to_string()[..8]
        );
        let destination = self.root.join("backups").join(id).join(folder).join(&name);
        let parent = destination.parent().context("Backup directory")?;
        fs::create_dir_all(parent)?;
        let staging = tempfile::tempdir_in(parent)?;
        let copy = staging.path().join("backup");
        copy_tree(&source, &copy)?;
        if folder == "mods" {
            let metadata = self.directory(id)?.join("garita-content.json");
            if metadata.exists() {
                fs::copy(metadata, copy.join(".garita-content.json"))?;
            } else {
                fs::write(copy.join(".garita-content.json"), b"[]")?;
            }
        }
        fs::create_dir_all(destination.parent().context("Backup directory")?)?;
        fs::rename(copy, destination)?;
        Ok(name)
    }
    pub fn backups(&self, id: &str, folder: &str) -> Result<Vec<String>> {
        self.profile(id)?;
        if !matches!(folder, "saves" | "mods") {
            bail!("Invalid backup source");
        }
        let dir = self.root.join("backups").join(id).join(folder);
        if !dir.exists() {
            return Ok(vec![]);
        }
        let mut names = fs::read_dir(dir)?
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_dir() && !e.file_name().to_string_lossy().starts_with('.'))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        names.sort_by(|a, b| b.cmp(a));
        Ok(names)
    }
    pub fn restore(&self, id: &str, folder: &str, name: &str) -> Result<()> {
        if !matches!(folder, "saves" | "mods") {
            bail!("Invalid backup source");
        }
        let source = safe_join(&self.root.join("backups").join(id).join(folder), name)?;
        if !source.is_dir() {
            bail!("Backup not found");
        }
        let directory = self.directory(id)?;
        let target = directory.join(folder);
        let stage = tempfile::tempdir_in(&directory)?;
        let replacement = stage.path().join("replacement");
        copy_tree(&source, &replacement)?;
        let old = stage.path().join("previous");
        if target.exists() {
            self.backup(id, folder)?;
            fs::rename(&target, &old)?;
        }
        if let Err(e) = fs::rename(&replacement, &target) {
            if old.exists() {
                fs::rename(&old, &target)?;
            }
            return Err(e.into());
        }
        Ok(())
    }
    pub fn files(&self, id: &str, folder: &str) -> Result<Vec<String>> {
        if !matches!(
            folder,
            "mods" | "screenshots" | "crash-reports" | "saves" | "shaderpacks" | "resourcepacks"
        ) {
            bail!("Invalid folder");
        }
        let dir = self.directory(id)?.join(folder);
        if !dir.is_dir() {
            return Ok(vec![]);
        }
        let mut names = fs::read_dir(dir)?
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        names.sort();
        Ok(names)
    }
    pub fn toggle(&self, id: &str, name: &str) -> Result<()> {
        let root = self.directory(id)?.join("mods");
        let from = safe_join(&root, name)?;
        if from.parent() != Some(root.as_path()) || !from.is_file() {
            bail!("Invalid mod");
        }
        let next = if let Some(active) = name.strip_suffix(".jar.disabled") {
            format!("{active}.jar")
        } else if name.ends_with(".jar") {
            format!("{name}.disabled")
        } else {
            bail!("Invalid mod extension")
        };
        let to = safe_join(&root, &next)?;
        if to.exists() {
            bail!("Destination already exists");
        }
        fs::rename(from, to)?;
        Ok(())
    }
    pub fn log(&self, id: &str) -> Result<String> {
        let directory = self.directory(id)?;
        let path = if directory.join("garita.log").is_file() {
            directory.join("garita.log")
        } else {
            directory.join("logs/latest.log")
        };
        use std::io::{Read, Seek, SeekFrom};
        let mut text = String::new();
        if path.is_file() {
            let mut file = fs::File::open(path)?;
            let size = file.metadata()?.len();
            file.seek(SeekFrom::Start(size.saturating_sub(256 * 1024)))?;
            let mut bytes = vec![];
            file.take(256 * 1024).read_to_end(&mut bytes)?;
            text = String::from_utf8_lossy(&bytes).into_owned();
        }
        if let Ok(reports) = fs::read_dir(directory.join("crash-reports")) {
            let recent = reports
                .flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "txt"))
                .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok());
            if let Some(report) = recent {
                let mut crash = vec![];
                fs::File::open(report.path())?
                    .take(256 * 1024)
                    .read_to_end(&mut crash)?;
                text.push_str("\n\n--- Crash report ---\n");
                text.push_str(&String::from_utf8_lossy(&crash));
            }
        }
        Ok(text)
    }
    pub fn open_folder(&self, id: &str, folder: &str) -> Result<()> {
        if !matches!(
            folder,
            "" | "mods" | "saves" | "screenshots" | "logs" | "shaderpacks" | "resourcepacks"
        ) {
            bail!("Invalid folder");
        }
        let directory = self.directory(id)?.join(Path::new(folder));
        fs::create_dir_all(&directory)?;
        open::that(directory)?;
        Ok(())
    }
}
