use anyhow::{bail, Result};
use garita::{
    auth, catalog, engine, mod_audit, release,
    storage::{Account, AccountMode, AccountSelection, Profile, Settings, Store},
    util::now,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Instant,
};
use tauri::{AppHandle, Emitter, Manager, State};

struct Shared {
    root: PathBuf,
    session: Mutex<Option<auth::Session>>,
    operation: AtomicBool,
}
type Backend = Arc<Shared>;
type Reply<T> = std::result::Result<T, String>;
fn error(e: anyhow::Error) -> String {
    format!("{e:#}")
}
fn store(shared: &Shared) -> Result<Store> {
    Store::new(shared.root.clone())
}
struct Operation<'a>(&'a AtomicBool);
impl Drop for Operation<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
fn lock(shared: &Shared) -> Result<Operation<'_>> {
    if shared.operation.swap(true, Ordering::AcqRel) {
        bail!("Another installation or game is running");
    }
    Ok(Operation(&shared.operation))
}
async fn work<T: Send + 'static>(
    state: State<'_, Backend>,
    task: impl FnOnce(&Shared, &Store) -> Result<T> + Send + 'static,
) -> Reply<T> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let store = store(&state).map_err(error)?;
        task(&state, &store).map_err(error)
    })
    .await
    .map_err(|e| e.to_string())?
}
fn progress(app: &AppHandle, phase: &str, done: usize, total: usize) {
    let _ = app.emit("progress", json!({"phase":phase,"done":done,"total":total}));
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    profiles: Vec<Profile>,
    settings: Settings,
    curseforge_configured: bool,
    account: Option<Account>,
    account_selection: AccountSelection,
    online: bool,
}
#[tauri::command]
async fn snapshot(state: State<'_, Backend>) -> Reply<Snapshot> {
    work(state, |shared, store| {
        let account = store.account()?;
        let (settings, curseforge_configured) = store.public_settings()?;
        Ok(Snapshot {
            profiles: store.profiles()?,
            settings,
            curseforge_configured,
            account,
            account_selection: store.account_selection()?,
            online: shared
                .session
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|s| s.expiry > now()),
        })
    })
    .await
}
#[tauri::command]
async fn save_settings(
    state: State<'_, Backend>,
    settings: Settings,
    clear_curseforge_key: Option<bool>,
) -> Reply<()> {
    work(state, move |shared, store| {
        let _guard = lock(shared)?;
        store.save_settings(settings, clear_curseforge_key.unwrap_or(false))
    })
    .await
}
#[tauri::command]
async fn list_versions(state: State<'_, Backend>) -> Reply<Value> {
    work(state, |_, store| engine::versions(store)).await
}
#[tauri::command]
async fn list_loaders(version: String, loader: String) -> Reply<Vec<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        engine::loader_versions(&version, &loader).map_err(error)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn create_profile(
    state: State<'_, Backend>,
    name: String,
    version: String,
    loader: String,
    loader_version: String,
) -> Reply<Profile> {
    work(state, move |shared, store| {
        let _guard = lock(shared)?;
        store.create(&name, &version, &loader, &loader_version)
    })
    .await
}
#[tauri::command]
async fn rename_profile(state: State<'_, Backend>, id: String, name: String) -> Reply<Profile> {
    work(state, move |shared, store| {
        let _guard = lock(shared)?;
        store.rename(&id, &name)
    })
    .await
}
#[tauri::command]
async fn duplicate_profile(state: State<'_, Backend>, id: String) -> Reply<Profile> {
    work(state, move |shared, store| {
        let _guard = lock(shared)?;
        store.duplicate(&id)
    })
    .await
}
#[tauri::command]
async fn install_profile(app: AppHandle, state: State<'_, Backend>, id: String) -> Reply<()> {
    work(state, move |shared, store| {
        let _guard = lock(shared)?;
        engine::prepare(
            store,
            &store.profile(&id)?,
            &|p, d, t| progress(&app, p, d, t),
            false,
        )?;
        Ok(())
    })
    .await
}
#[tauri::command]
async fn select_account(
    state: State<'_, Backend>,
    mode: AccountMode,
    name: Option<String>,
) -> Reply<AccountSelection> {
    work(state, move |shared, store| {
        let _guard = lock(shared)?;
        store.select_account(mode, name.as_deref())
    })
    .await
}
#[tauri::command]
async fn sign_in(app: AppHandle, state: State<'_, Backend>) -> Reply<Account> {
    work(state, move |shared, store| {
        let _guard = lock(shared)?;
        let session = auth::login(&store.settings()?.microsoft_client, |code| {
            let _ = app.emit("device-code", code);
        })?;
        let account = session.account.clone();
        store.set("account", &account)?;
        *shared.session.lock().unwrap() = Some(session);
        Ok(account)
    })
    .await
}
#[tauri::command]
async fn sign_out(state: State<'_, Backend>) -> Reply<()> {
    work(state, |shared, store| {
        let _guard = lock(shared)?;
        *shared.session.lock().unwrap() = None;
        store.set("account", &Option::<Account>::None)
    })
    .await
}
#[tauri::command]
async fn open_sign_in() -> Reply<()> {
    open::that("https://www.microsoft.com/link").map_err(|e| e.to_string())
}
#[tauri::command]
async fn play(app: AppHandle, state: State<'_, Backend>, id: String) -> Reply<i32> {
    work(state, move |shared, store| {
        let _guard = lock(shared)?;
        let profile = store.profile(&id)?;
        let account =
            auth::launch_account(store, &profile, shared.session.lock().unwrap().as_ref())?;
        let offline = account.mode == AccountMode::Offline;
        let dir = store.directory(&id)?;
        if !offline && store.settings()?.auto_update && profile.loader != "vanilla" {
            catalog::update(store, &id, &|p, d, t| progress(&app, p, d, t))?;
        }
        if store.settings()?.auto_backup && dir.join("saves").is_dir() {
            store.backup(&id, "saves")?;
        }
        let prepared =
            engine::prepare(store, &profile, &|p, d, t| progress(&app, p, d, t), offline)?;
        let mut game = engine::launch(store, &profile, prepared, &account)?;
        let window = app.get_webview_window("main");
        if let Some(window) = &window {
            let _ = window.hide();
        }
        let start = Instant::now();
        let status = game.wait();
        if let Some(window) = &window {
            let _ = window.show();
            let _ = window.set_focus();
        }
        store.played(&id, start.elapsed().as_secs() as i64)?;
        Ok(status?.code().unwrap_or(-1))
    })
    .await
}
#[tauri::command]
async fn search_catalog(
    state: State<'_, Backend>,
    query: String,
    kind: String,
    source: String,
    id: Option<String>,
    offset: u32,
) -> Reply<catalog::CatalogPage> {
    work(state, move |_, store| {
        let profile = id.map(|id| store.profile(&id)).transpose()?;
        catalog::search_page(store, &query, &kind, &source, profile.as_ref(), offset)
    })
    .await
}
#[tauri::command]
async fn recommendations(
    state: State<'_, Backend>,
    id: Option<String>,
) -> Reply<Vec<catalog::Project>> {
    work(state, move |_, store| {
        let profile = id.map(|id| store.profile(&id)).transpose()?;
        catalog::recommendations(store, profile.as_ref())
    })
    .await
}
#[tauri::command]
async fn install_content(
    app: AppHandle,
    state: State<'_, Backend>,
    id: String,
    project: String,
    kind: String,
    source: String,
) -> Reply<()> {
    work(state, move |shared, store| {
        let _guard = lock(shared)?;
        catalog::install(store, &id, &project, &kind, &source, &|p, d, t| {
            progress(&app, p, d, t)
        })
    })
    .await
}
#[tauri::command]
async fn import_pack(app: AppHandle, state: State<'_, Backend>, path: String) -> Reply<Profile> {
    work(state, move |shared, store| {
        let _guard = lock(shared)?;
        catalog::import_pack(store, &PathBuf::from(path), &|p, d, t| {
            progress(&app, p, d, t)
        })
    })
    .await
}
#[tauri::command]
async fn import_local_content(
    state: State<'_, Backend>,
    id: String,
    kind: String,
    path: String,
) -> Reply<()> {
    work(state, move |shared, store| {
        let _guard = lock(shared)?;
        catalog::import_local_content(store, &id, &kind, &PathBuf::from(path))
    })
    .await
}
#[tauri::command]
async fn import_local_instance(
    state: State<'_, Backend>,
    id: String,
    path: String,
) -> Reply<Profile> {
    work(state, move |shared, store| {
        let _guard = lock(shared)?;
        catalog::import_local_instance(store, &id, &PathBuf::from(path))
    })
    .await
}
#[tauri::command]
async fn browse_curseforge(kind: String, query: String) -> Reply<()> {
    let url = catalog::curseforge_website(&kind, &query).map_err(error)?;
    open::that(url.as_str()).map_err(|e| e.to_string())
}
#[tauri::command]
async fn browse_compatible_curseforge(
    state: State<'_, Backend>,
    id: String,
    project: String,
    slug: String,
) -> Reply<()> {
    work(state, move |_, store| {
        let profile = store.profile(&id)?;
        let url = catalog::compatible_curseforge_page(&profile, &project)
            .or_else(|_| catalog::curseforge_project_website("mod", &slug))?;
        open::that(url.as_str())?;
        Ok(())
    })
    .await
}
#[tauri::command]
async fn download_pack(
    app: AppHandle,
    state: State<'_, Backend>,
    project: String,
    source: String,
) -> Reply<Profile> {
    work(state, move |shared, store| {
        let _guard = lock(shared)?;
        catalog::download_pack(store, &project, &source, &|p, d, t| progress(&app, p, d, t))
    })
    .await
}
#[tauri::command]
async fn export_pack(state: State<'_, Backend>, id: String, path: String) -> Reply<()> {
    work(state, move |shared, store| {
        let _guard = lock(shared)?;
        catalog::export_pack(store, &id, &PathBuf::from(path))
    })
    .await
}
#[tauri::command]
async fn collections(state: State<'_, Backend>) -> Reply<Vec<catalog::Collection>> {
    work(state, |_, store| catalog::collections(store)).await
}
#[tauri::command]
async fn save_collection(
    state: State<'_, Backend>,
    id: String,
    name: String,
    collection_id: Option<String>,
) -> Reply<catalog::Collection> {
    work(state, move |shared, store| {
        let _guard = lock(shared)?;
        catalog::edit_collection(store, &id, &name, collection_id.as_deref())
    })
    .await
}
#[tauri::command]
async fn rename_collection(
    state: State<'_, Backend>,
    collection_id: String,
    name: String,
) -> Reply<()> {
    work(state, move |shared, store| {
        let _guard = lock(shared)?;
        catalog::rename_collection(store, &collection_id, &name)
    })
    .await
}
#[tauri::command]
async fn delete_collection(state: State<'_, Backend>, collection_id: String) -> Reply<()> {
    work(state, move |shared, store| {
        let _guard = lock(shared)?;
        catalog::delete_collection(store, &collection_id)
    })
    .await
}
#[tauri::command]
async fn apply_collection(
    app: AppHandle,
    state: State<'_, Backend>,
    id: String,
    collection_id: String,
) -> Reply<()> {
    work(state, move |shared, store| {
        let _guard = lock(shared)?;
        catalog::apply_collection(store, &id, &collection_id, &|p, d, t| {
            progress(&app, p, d, t)
        })
    })
    .await
}
#[tauri::command]
async fn update_mods(app: AppHandle, state: State<'_, Backend>, id: String) -> Reply<usize> {
    work(state, move |shared, store| {
        let _guard = lock(shared)?;
        catalog::update(store, &id, &|p, d, t| progress(&app, p, d, t))
    })
    .await
}
#[tauri::command]
async fn check_mod_updates(state: State<'_, Backend>, id: String) -> Reply<catalog::UpdateReport> {
    work(state, move |shared, store| {
        let _guard = lock(shared)?;
        catalog::check_updates(store, &id)
    })
    .await
}
#[tauri::command]
async fn audit_mods(state: State<'_, Backend>, id: String) -> Reply<mod_audit::Audit> {
    work(state, move |_, store| mod_audit::audit(store, &id)).await
}
#[tauri::command]
async fn list_files(state: State<'_, Backend>, id: String, folder: String) -> Reply<Vec<String>> {
    work(state, move |_, store| store.files(&id, &folder)).await
}
#[tauri::command]
async fn toggle_mod(state: State<'_, Backend>, id: String, name: String) -> Reply<()> {
    work(state, move |shared, store| {
        let _guard = lock(shared)?;
        catalog::toggle_mod(store, &id, &name)
    })
    .await
}
#[tauri::command]
async fn remove_mod(state: State<'_, Backend>, id: String, name: String) -> Reply<()> {
    work(state, move |shared, store| {
        let _guard = lock(shared)?;
        catalog::remove_mod(store, &id, &name)
    })
    .await
}
#[tauri::command]
async fn check_launcher_update() -> Reply<Option<release::ReleaseInfo>> {
    tauri::async_runtime::spawn_blocking(release::check)
        .await
        .map_err(|e| e.to_string())?
        .map_err(error)
}
#[tauri::command]
async fn download_launcher_update(
    app: AppHandle,
    state: State<'_, Backend>,
    name: String,
    path: String,
) -> Reply<()> {
    work(state, move |shared, _| {
        let _guard = lock(shared)?;
        progress(&app, "GaritaLauncher", 0, 1);
        release::download_update(&name, &PathBuf::from(path))?;
        progress(&app, "GaritaLauncher", 1, 1);
        Ok(())
    })
    .await
}
#[tauri::command]
async fn open_launcher_releases() -> Reply<()> {
    release::open_releases().map_err(error)
}
#[tauri::command]
async fn open_optifine() -> Reply<()> {
    open::that("https://optifine.net/downloads").map_err(|e| e.to_string())
}
#[tauri::command]
async fn backup(state: State<'_, Backend>, id: String, folder: String) -> Reply<String> {
    work(state, move |shared, store| {
        let _guard = lock(shared)?;
        store.backup(&id, &folder)
    })
    .await
}
#[tauri::command]
async fn backups(state: State<'_, Backend>, id: String, folder: String) -> Reply<Vec<String>> {
    work(state, move |_, store| store.backups(&id, &folder)).await
}
#[tauri::command]
async fn restore(state: State<'_, Backend>, id: String, folder: String, name: String) -> Reply<()> {
    work(state, move |shared, store| {
        let _guard = lock(shared)?;
        if folder == "mods" {
            catalog::restore_mods(store, &id, &name)
        } else {
            store.restore(&id, &folder, &name)
        }
    })
    .await
}
#[tauri::command]
async fn open_folder(state: State<'_, Backend>, id: String, folder: String) -> Reply<()> {
    work(state, move |_, store| store.open_folder(&id, &folder)).await
}
#[tauri::command]
async fn log(state: State<'_, Backend>, id: String) -> Reply<Value> {
    work(state, move |_, store| {
        let log = store.log(&id)?;
        Ok(json!({"findings":catalog::doctor(&log),"text":log}))
    })
    .await
}
#[tauri::command]
async fn open_project(source: String, id: String, kind: Option<String>) -> Reply<()> {
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("Invalid project ID".into());
    }
    let url = if matches!(
        source.as_str(),
        "curseforge-index" | "curseforge-mcim" | "curseforge-moddex"
    ) {
        catalog::curseforge_project_website(kind.as_deref().unwrap_or(""), &id)
            .map_err(error)?
            .to_string()
    } else if source == "curseforge" {
        format!("https://www.curseforge.com/projects/{id}")
    } else {
        format!("https://modrinth.com/project/{id}")
    };
    open::that(url).map_err(|e| e.to_string())
}
#[tauri::command]
async fn open_screenshot(state: State<'_, Backend>, id: String, name: String) -> Reply<()> {
    work(state, move |_, store| {
        let dir = store.directory(&id)?.join("screenshots");
        let path = garita::util::safe_join(&dir, &name)?;
        if path.parent() != Some(dir.as_path()) || !path.is_file() {
            bail!("Invalid capture");
        }
        open::that(path)?;
        Ok(())
    })
    .await
}
#[tauri::command]
async fn screenshot_preview(state: State<'_, Backend>, id: String, name: String) -> Reply<String> {
    work(state, move |_, store| {
        use base64::Engine;
        let dir = store.directory(&id)?.join("screenshots");
        let path = garita::util::safe_join(&dir, &name)?;
        if path.parent() != Some(dir.as_path()) || !path.is_file() {
            bail!("Invalid capture");
        }
        if std::fs::metadata(&path)?.len() > 12 * 1024 * 1024 {
            bail!("Capture too large for preview");
        }
        let mime = match path.extension().and_then(|e| e.to_str()) {
            Some("png") => "image/png",
            Some("jpg" | "jpeg") => "image/jpeg",
            _ => bail!("Unsupported image"),
        };
        Ok(format!(
            "data:{mime};base64,{}",
            base64::engine::general_purpose::STANDARD.encode(std::fs::read(path)?)
        ))
    })
    .await
}
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let root = app.path().app_data_dir()?;
            Store::new(root.clone())?;
            app.manage(Arc::new(Shared {
                root,
                session: Mutex::new(None),
                operation: AtomicBool::new(false),
            }));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            save_settings,
            list_versions,
            list_loaders,
            create_profile,
            rename_profile,
            duplicate_profile,
            install_profile,
            select_account,
            sign_in,
            sign_out,
            open_sign_in,
            play,
            search_catalog,
            recommendations,
            install_content,
            import_pack,
            import_local_content,
            import_local_instance,
            browse_curseforge,
            browse_compatible_curseforge,
            download_pack,
            export_pack,
            collections,
            save_collection,
            rename_collection,
            delete_collection,
            apply_collection,
            update_mods,
            check_mod_updates,
            audit_mods,
            list_files,
            toggle_mod,
            remove_mod,
            check_launcher_update,
            download_launcher_update,
            open_launcher_releases,
            open_optifine,
            backup,
            backups,
            restore,
            open_folder,
            log,
            open_project,
            open_screenshot,
            screenshot_preview
        ])
        .run(tauri::generate_context!())
        .expect("GaritaLauncher could not start");
}
