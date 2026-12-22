use garita::{catalog, engine, storage::Store, util};
use std::fs;

#[test]
fn smartmods_collections_and_curseforge_export_are_safe() {
    use std::io::{Read, Write};
    let temp = tempfile::tempdir().unwrap();
    let store = Store::new(temp.path().to_path_buf()).unwrap();
    let profile = store
        .create("SmartMods", "1.21.1", "fabric", "0.16.10")
        .unwrap();
    let root = store.directory(&profile.id).unwrap();
    let make_mod = |name: &str, data: serde_json::Value| {
        let path = temp.path().join(name);
        let mut writer = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        writer
            .start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(data.to_string().as_bytes()).unwrap();
        writer.finish().unwrap();
        path
    };
    let parent = make_mod(
        "parent.jar",
        serde_json::json!({"id":"parent","depends":{"library":"*"}}),
    );
    let dep = make_mod("library.jar", serde_json::json!({"id":"library"}));
    let wrong = store
        .create("Forge profile", "1.21.1", "forge", "52.1.22")
        .unwrap();
    assert!(catalog::import_local_content(&store, &wrong.id, "mod", &parent).is_err());
    catalog::import_local_content(&store, &profile.id, "mod", &parent).unwrap();
    assert!(garita::mod_audit::audit(&store, &profile.id)
        .unwrap()
        .findings
        .iter()
        .any(|finding| finding.contains("library")));
    catalog::import_local_content(&store, &profile.id, "mod", &dep).unwrap();
    assert!(garita::mod_audit::audit(&store, &profile.id)
        .unwrap()
        .findings
        .is_empty());
    let mut items = Vec::new();
    for (name, project, version, requires) in [
        ("parent.jar", "100", "101", vec!["200"]),
        ("library.jar", "200", "201", vec![]),
    ] {
        let path = root.join("mods").join(name);
        items.push(serde_json::json!({"project":project,"version":version,"name":name,"file":name,"url":"https://edge.forgecdn.net/files/0/1/a.jar","sha1":util::digest(&path,"sha1").unwrap(),"sha512":"","size":fs::metadata(path).unwrap().len(),"source":"curseforge","kind":"mod","conflicts":[],"requires":requires}));
    }
    util::write_json(&root.join("garita-content.json"), &serde_json::json!(items)).unwrap();
    assert!(catalog::toggle_mod(&store, &profile.id, "library.jar").is_err());
    assert!(catalog::remove_mod(&store, &profile.id, "library.jar").is_err());
    let collection = catalog::save_collection(&store, &profile.id, "Original").unwrap();
    catalog::rename_collection(&store, &collection.id, "Renamed").unwrap();
    assert_eq!(catalog::collections(&store).unwrap()[0].name, "Renamed");
    catalog::edit_collection(&store, &profile.id, "Edited", Some(&collection.id)).unwrap();
    assert_eq!(catalog::collections(&store).unwrap()[0].id, collection.id);
    catalog::delete_collection(&store, &collection.id).unwrap();
    assert!(catalog::collections(&store).unwrap().is_empty());
    let pack = temp.path().join("pack.zip");
    catalog::export_pack(&store, &profile.id, &pack).unwrap();
    let mut zip = zip::ZipArchive::new(fs::File::open(pack).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name("manifest.json")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(manifest["files"].as_array().unwrap().len(), 2);
    assert!(zip.by_name("mods/parent.jar").is_err());
    catalog::toggle_mod(&store, &profile.id, "parent.jar").unwrap();
    catalog::toggle_mod(&store, &profile.id, "library.jar").unwrap();
    assert!(catalog::toggle_mod(&store, &profile.id, "parent.jar.disabled").is_err());
    catalog::toggle_mod(&store, &profile.id, "library.jar.disabled").unwrap();
    catalog::toggle_mod(&store, &profile.id, "parent.jar.disabled").unwrap();
    catalog::remove_mod(&store, &profile.id, "parent.jar").unwrap();
    assert!(!root.join("mods/parent.jar").exists());
    let backup = store.backups(&profile.id, "mods").unwrap().remove(0);
    catalog::restore_mods(&store, &profile.id, &backup).unwrap();
    assert!(root.join("mods/parent.jar").is_file());
    assert_eq!(catalog::installed(&store, &profile.id).unwrap().len(), 2);
}

#[test]
fn crash_doctor_reads_reports_without_launcher_log() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::new(temp.path().to_path_buf()).unwrap();
    let profile = store.create("Crash", "1.21.1", "vanilla", "").unwrap();
    let reports = store.directory(&profile.id).unwrap().join("crash-reports");
    fs::create_dir_all(&reports).unwrap();
    fs::write(
        reports.join("crash.txt"),
        "java.lang.OutOfMemoryError: Java heap space",
    )
    .unwrap();
    let log = store.log(&profile.id).unwrap();
    assert!(log.contains("OutOfMemoryError"));
    assert!(!catalog::doctor(&log).is_empty());
}

#[test]
fn profiles_are_isolated_and_backups_restore() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().to_path_buf()).unwrap();
    let original = store
        .create("Original", "1.21.1", "fabric", "0.16.10")
        .unwrap();
    let path = store.directory(&original.id).unwrap();
    fs::write(path.join("mods/test.jar"), b"original").unwrap();
    let duplicate = store.duplicate(&original.id).unwrap();
    store.toggle(&duplicate.id, "test.jar").unwrap();
    assert!(path.join("mods/test.jar").is_file());
    assert!(store
        .directory(&duplicate.id)
        .unwrap()
        .join("mods/test.jar.disabled")
        .is_file());
    fs::create_dir_all(path.join("saves/world")).unwrap();
    fs::write(path.join("saves/world/level.dat"), b"old").unwrap();
    let backup = store.backup(&original.id, "saves").unwrap();
    fs::write(path.join("saves/world/level.dat"), b"new").unwrap();
    store.restore(&original.id, "saves", &backup).unwrap();
    assert_eq!(
        fs::read(path.join("saves/world/level.dat")).unwrap(),
        b"old"
    );
    assert_eq!(store.backups(&original.id, "saves").unwrap().len(), 2);
    assert!(util::safe_join(&path, "../escape").is_err());
    assert_eq!(
        Store::new(dir.path().to_path_buf())
            .unwrap()
            .profiles()
            .unwrap()
            .len(),
        2
    );
}

#[test]
#[ignore = "Downloads a real mod and its declared dependencies through Modrinth"]
fn modrinth_dependencies_and_pack() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().to_path_buf()).unwrap();
    let profile = store
        .create("Fabric test", "1.21.1", "fabric", "0.16.10")
        .unwrap();
    let results = catalog::search(&store, "Iris", "mod", "modrinth", Some(&profile), 0).unwrap();
    let iris = results
        .iter()
        .find(|p| p.title.to_lowercase().contains("iris"))
        .unwrap();
    catalog::install(
        &store,
        &profile.id,
        &iris.id,
        "mod",
        "modrinth",
        &|_, _, _| {},
    )
    .unwrap();
    let items = catalog::installed(&store, &profile.id).unwrap();
    assert!(items.len() >= 2, "{items:?}");
    let collection = catalog::save_collection(&store, &profile.id, "Shaders").unwrap();
    let another = store
        .create("Collection target", "1.21.1", "fabric", "0.16.10")
        .unwrap();
    catalog::apply_collection(&store, &another.id, &collection.id, &|_, _, _| {}).unwrap();
    assert_eq!(
        store.files(&profile.id, "mods").unwrap(),
        store.files(&another.id, "mods").unwrap()
    );
    let saved = store.backup(&another.id, "mods").unwrap();
    let first = store.files(&another.id, "mods").unwrap().remove(0);
    store.toggle(&another.id, &first).unwrap();
    catalog::restore_mods(&store, &another.id, &saved).unwrap();
    assert_eq!(
        store.files(&profile.id, "mods").unwrap(),
        store.files(&another.id, "mods").unwrap()
    );
    let config = store.directory(&profile.id).unwrap().join("config");
    fs::create_dir_all(&config).unwrap();
    fs::write(config.join("example.json"), b"{}").unwrap();
    let archive = dir.path().join("pack.mrpack");
    catalog::export_pack(&store, &profile.id, &archive).unwrap();
    let imported = catalog::import_pack(&store, &archive, &|_, _, _| {}).unwrap();
    assert_ne!(profile.id, imported.id);
    assert_eq!(
        fs::read(
            store
                .directory(&imported.id)
                .unwrap()
                .join("config/example.json")
        )
        .unwrap(),
        b"{}"
    );
    assert_eq!(
        store.files(&profile.id, "mods").unwrap(),
        store.files(&imported.id, "mods").unwrap()
    );
}

#[test]
#[ignore = "Downloads Minecraft client, libraries, assets and Java without launching the game"]
fn prepare_vanilla() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().to_path_buf()).unwrap();
    let manifest = engine::versions(&store).unwrap();
    let version = manifest["latest"]["release"].as_str().unwrap();
    let profile = store
        .create("Vanilla test", version, "vanilla", "")
        .unwrap();
    let prepared = engine::prepare(
        &store,
        &profile,
        &|p, d, t| {
            if d == 0 || d == t {
                eprintln!("{p}: {d}/{t}");
            }
        },
        false,
    )
    .unwrap();
    assert!(prepared.classpath.contains(version));
    assert!(store.profile(&profile.id).unwrap().installed);
    engine::prepare(
        &store,
        &store.profile(&profile.id).unwrap(),
        &|_, _, _| {},
        true,
    )
    .unwrap();
}

#[test]
#[ignore = "Downloads Java, Minecraft and the official loader installers"]
fn prepare_mod_loaders() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().to_path_buf()).unwrap();
    for loader in ["fabric", "forge", "neoforge"] {
        let version = "1.21.1";
        let loaders = engine::loader_versions(version, loader).unwrap();
        let loader_version = loaders.first().expect("No loader version");
        let p = store
            .create(loader, version, loader, loader_version)
            .unwrap();
        eprintln!("Preparing {loader} {loader_version}");
        let prepared = engine::prepare(
            &store,
            &p,
            &|phase, done, total| {
                if done == 0 || done == total {
                    eprintln!("{phase} {done}/{total}");
                }
            },
            false,
        )
        .unwrap();
        assert_ne!(
            prepared.metadata["mainClass"],
            "net.minecraft.client.main.Main"
        );
        assert!(store.profile(&p.id).unwrap().installed);
    }
}

#[test]
fn account_modes_persist_and_offline_uses_only_local_profile() {
    use garita::{
        auth::{launch_account, Session},
        storage::{Account, AccountMode},
    };
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().to_path_buf()).unwrap();
    let profile = store.create("Local", "1.21.1", "vanilla", "").unwrap();

    assert_eq!(
        store.account_selection().unwrap().mode,
        AccountMode::Premium
    );
    assert!(launch_account(&store, &profile, None).is_err());
    assert!(store
        .select_account(AccountMode::Offline, Some("bad name"))
        .is_err());
    let saved = store
        .select_account(AccountMode::Offline, Some("LocalBuilder"))
        .unwrap();
    let local_uuid = saved.offline.unwrap().uuid;
    assert_eq!(local_uuid, "c4ef3c464d7d3ca2adc28d3a4b7ef16a");

    // Management is available without a Microsoft account or connection.
    let path = store.directory(&profile.id).unwrap();
    fs::write(path.join("mods/local.jar"), b"local").unwrap();
    store.toggle(&profile.id, "local.jar").unwrap();
    assert!(path.join("mods/local.jar.disabled").is_file());
    // Fully local MRPACK imports need neither catalog networking nor an account.
    let pack_path = dir.path().join("local.mrpack");
    use std::io::Write;
    let mut pack = zip::ZipWriter::new(fs::File::create(&pack_path).unwrap());
    pack.start_file(
        "modrinth.index.json",
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    pack.write_all(br#"{"formatVersion":1,"game":"minecraft","versionId":"1.0","name":"Local pack","files":[],"dependencies":{"minecraft":"1.21.1"}}"#).unwrap();
    for file in [
        "mods/local.jar",
        "shaderpacks/local.zip",
        "resourcepacks/local.zip",
        "saves/world/level.dat",
    ] {
        pack.start_file(
            format!("overrides/{file}"),
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        pack.write_all(b"fixture").unwrap();
    }
    pack.finish().unwrap();
    let imported = catalog::import_pack(&store, &pack_path, &|_, _, _| {}).unwrap();
    for folder in ["mods", "shaderpacks", "resourcepacks", "saves"] {
        assert_eq!(store.files(&imported.id, folder).unwrap().len(), 1);
    }
    store.backup(&imported.id, "saves").unwrap();
    assert!(launch_account(&store, &profile, None).is_err());
    store.installed(&profile.id).unwrap();
    let profile = store.profile(&profile.id).unwrap();
    assert!(store.account().unwrap().is_none());
    assert_eq!(
        launch_account(&store, &profile, None).unwrap().name,
        "LocalBuilder"
    );

    // Offline launch is independent of cached Microsoft verification.
    let now = util::now();
    let mut verified = Account {
        name: "LicensedUser".into(),
        uuid: "268c2c02b52a48598aefe0b06bd85efb".into(),
        verified: now - 31 * 86400,
    };
    store.set("account", &verified).unwrap();
    assert!(launch_account(&store, &profile, None).is_ok());
    verified.verified = now + 60;
    store.set("account", &verified).unwrap();
    assert!(launch_account(&store, &profile, None).is_ok());
    verified.verified = now;
    store.set("account", &verified).unwrap();
    let incomplete = store.create("Incomplete", "1.21.1", "vanilla", "").unwrap();
    assert!(launch_account(&store, &incomplete, None).is_err());

    let reopened = Store::new(dir.path().to_path_buf()).unwrap();
    let credentials = launch_account(&reopened, &profile, None).unwrap();
    assert_eq!(credentials.mode, AccountMode::Offline);
    assert_eq!(credentials.name, "LocalBuilder");
    assert_eq!(credentials.uuid, local_uuid);
    assert_eq!(credentials.token, "0");

    let session = Session {
        account: verified.clone(),
        token: "test-session-token".into(),
        expiry: now + 3600,
    };
    assert_eq!(
        launch_account(&reopened, &profile, Some(&session))
            .unwrap()
            .token,
        "0"
    );
    reopened.select_account(AccountMode::Premium, None).unwrap();
    let credentials = launch_account(&reopened, &profile, Some(&session)).unwrap();
    assert_eq!(credentials.mode, AccountMode::Premium);
    assert_eq!(credentials.name, verified.name);
    assert_eq!(credentials.uuid, verified.uuid);
    assert_eq!(credentials.token, "test-session-token");
    assert!(launch_account(&reopened, &profile, None).is_err());
    assert_eq!(
        reopened.account_selection().unwrap().offline.unwrap().uuid,
        local_uuid
    );

    let renamed = reopened
        .select_account(AccountMode::Offline, Some("NewBuilder"))
        .unwrap()
        .offline
        .unwrap();
    assert_ne!(renamed.uuid, local_uuid);
    assert_eq!(
        reopened
            .select_account(AccountMode::Offline, Some("LocalBuilder"))
            .unwrap()
            .offline
            .unwrap()
            .uuid,
        local_uuid
    );
    reopened.set("account", &Option::<Account>::None).unwrap();
    assert!(launch_account(&reopened, &profile, None).is_ok());
    assert!(reopened.account_selection().unwrap().offline.is_some());
}

#[cfg(unix)]
#[test]
fn both_modes_launch_a_local_test_process_with_expected_arguments() {
    use garita::{
        auth::{launch_account, Session},
        storage::{Account, AccountMode},
    };
    use serde_json::json;
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().to_path_buf()).unwrap();
    let profile = store
        .create("Launch test", "1.21.1", "vanilla", "")
        .unwrap();
    store.installed(&profile.id).unwrap();
    let profile = store.profile(&profile.id).unwrap();
    let java = dir.path().join("test-java");
    fs::write(&java, b"#!/bin/sh\nprintf '%s\\n' \"$@\"\n").unwrap();
    fs::set_permissions(&java, fs::Permissions::from_mode(0o700)).unwrap();
    let verified = Account {
        name: "LicensedUser".into(),
        uuid: "268c2c02b52a48598aefe0b06bd85efb".into(),
        verified: util::now(),
    };
    let session = Session {
        account: verified,
        token: "test-session-token".into(),
        expiry: util::now() + 3600,
    };
    for (mode, player, token, user_type) in [
        (AccountMode::Offline, "LocalBuilder", "0", "legacy"),
        (
            AccountMode::Premium,
            "LicensedUser",
            "test-session-token",
            "msa",
        ),
    ] {
        store
            .select_account(
                mode,
                (mode == AccountMode::Offline).then_some("LocalBuilder"),
            )
            .unwrap();
        let login = if mode == AccountMode::Premium {
            Some(&session)
        } else {
            None
        };
        assert!(store.account().unwrap().is_none());
        let credential = launch_account(&store, &profile, login).unwrap();
        let prepared = engine::Prepared {
            metadata: json!({"id":"1.21.1","assetIndex":{"id":"test"},"mainClass":"test.Main",
                "arguments":{"game":["--username","${auth_player_name}","--uuid","${auth_uuid}","--accessToken","${auth_access_token}","--userType","${user_type}","--clientId","${clientid}"]}}),
            java: java.clone(),
            root: dir.path().to_path_buf(),
            classpath: "fixture".into(),
            natives: dir.path().join("natives"),
            assets: dir.path().join("assets"),
        };
        let mut child = engine::launch(&store, &profile, prepared, &credential).unwrap();
        assert!(child.wait().unwrap().success());
        let output = store.log(&profile.id).unwrap();
        assert!(output.contains(&format!("--username\n{player}\n")));
        assert!(output.contains(&format!("--uuid\n{}\n", credential.uuid)));
        assert!(output.contains(&format!("--accessToken\n{token}\n")));
        assert!(output.contains(&format!("--userType\n{user_type}\n")));
        if mode == AccountMode::Offline {
            assert!(!output.contains("test-session-token"));
        }
    }
}

#[test]
fn curseforge_fallback_imports_local_content_without_a_key() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().to_path_buf()).unwrap();
    let profile = store
        .create("Local", "1.21.1", "fabric", "0.16.10")
        .unwrap();

    let website = catalog::curseforge_website("mod", "A & B").unwrap();
    assert_eq!(website.host_str(), Some("www.curseforge.com"));
    assert_eq!(
        website.query_pairs().find(|(k, _)| k == "class").unwrap().1,
        "mc-mods"
    );
    assert_eq!(
        website
            .query_pairs()
            .find(|(k, _)| k == "search")
            .unwrap()
            .1,
        "A & B"
    );
    assert!(catalog::curseforge_website("bad", "").is_err());
    assert_eq!(
        catalog::curseforge_project_website("mod", "ftb-chunks-forge")
            .unwrap()
            .as_str(),
        "https://www.curseforge.com/minecraft/mc-mods/ftb-chunks-forge"
    );
    assert!(catalog::curseforge_project_website("mod", "../bad").is_err());
    assert!(catalog::curseforge_project_website("bad", "project").is_err());

    let create_zip = |name: &str, entry: &str| {
        let path = dir.path().join(name);
        let mut writer = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        writer
            .start_file(entry, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"fixture").unwrap();
        writer.finish().unwrap();
        path
    };
    for (kind, filename, entry, folder, expected) in [
        ("mod", "local.jar", "fabric.mod.json", "mods", "local.jar"),
        (
            "shader",
            "shader.zip",
            "shaders/index.glsl",
            "shaderpacks",
            "shader.zip",
        ),
        (
            "resourcepack",
            "textures.zip",
            "pack.mcmeta",
            "resourcepacks",
            "textures.zip",
        ),
        ("world", "world.zip", "World/level.dat", "saves", "world"),
    ] {
        let file = create_zip(filename, entry);
        catalog::import_local_content(&store, &profile.id, kind, &file).unwrap();
        assert_eq!(
            store.files(&profile.id, folder).unwrap(),
            vec![expected.to_string()]
        );
        assert!(catalog::import_local_content(&store, &profile.id, kind, &file).is_err());
    }
    let instance = dir.path().join("Downloaded pack");
    fs::create_dir_all(instance.join("mods")).unwrap();
    fs::create_dir_all(instance.join("config")).unwrap();
    fs::write(instance.join("mods/mod.jar"), b"local fixture").unwrap();
    fs::write(instance.join("config/local.json"), b"{}").unwrap();
    fs::write(instance.join("client.jar"), b"excluded").unwrap();
    let imported = catalog::import_local_instance(&store, &profile.id, &instance).unwrap();
    assert_ne!(profile.id, imported.id);
    assert_eq!(profile.version, imported.version);
    assert_eq!(profile.loader_version, imported.loader_version);
    let imported_root = store.directory(&imported.id).unwrap();
    assert!(imported_root.join("mods/mod.jar").is_file());
    assert!(imported_root.join("config/local.json").is_file());
    assert!(!imported_root.join("client.jar").exists());
    assert_eq!(store.files(&profile.id, "mods").unwrap(), vec!["local.jar"]);

    // A reference-only manifest cannot be treated as a complete pack without API access.
    let manifest = dir.path().join("manifest.zip");
    let mut writer = zip::ZipWriter::new(fs::File::create(&manifest).unwrap());
    writer
        .start_file("manifest.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    writer.write_all(br#"{"name":"External files","minecraft":{"version":"1.21.1","modLoaders":[{"id":"fabric-0.16.10"}]},"files":[{"projectID":238222,"fileID":1,"required":true}],"overrides":"overrides"}"#).unwrap();
    writer.finish().unwrap();
    assert!(catalog::import_pack(&store, &manifest, &|_, _, _| {})
        .unwrap_err()
        .to_string()
        .contains("downloaded instance folder"));
    assert_eq!(store.profiles().unwrap().len(), 2);
}

#[test]
#[ignore = "Queries the public CurseForge catalogs"]
fn curseforge_index_search_without_key() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().to_path_buf()).unwrap();
    let profile = store
        .create("Index test", "1.21.1", "neoforge", "")
        .unwrap();
    let first = catalog::search_page(&store, "", "mod", "curseforge", Some(&profile), 0).unwrap();
    assert!(first.has_more);
    let second = catalog::search_page(&store, "", "mod", "curseforge", Some(&profile), 24).unwrap();
    assert!(!first.items.is_empty() && !second.items.is_empty());
    assert_ne!(first.items[0].id, second.items[0].id);
    for (kind, query, expected) in [
        ("mod", "FTB Chunks", "FTB Chunks"),
        ("modpack", "All the Mods 10", "All the Mods 10"),
        ("shader", "Complementary", "Complementary"),
        ("resourcepack", "Faithful", "Faithful"),
    ] {
        let filter = (kind == "mod").then_some(&profile);
        let projects = catalog::search(&store, query, kind, "curseforge", filter, 0).unwrap();
        let project = projects
            .iter()
            .find(|p| p.title.contains(expected))
            .unwrap();
        assert!(
            project.source == "curseforge-index"
                || (kind == "mod" && project.source == "curseforge-mcim")
                || (matches!(kind, "mod" | "modpack") && project.source == "curseforge-moddex")
        );
        assert_eq!(project.kind, kind);
        if project.source != "curseforge-moddex" {
            assert!(!project.author.is_empty());
        }
        assert_eq!(
            catalog::curseforge_project_website(kind, &project.id)
                .unwrap()
                .host_str(),
            Some("www.curseforge.com")
        );
    }
    let results =
        catalog::search(&store, "FTB Chunks", "mod", "curseforge", Some(&profile), 0).unwrap();
    assert!(catalog::install(
        &store,
        &profile.id,
        &results[0].id,
        "mod",
        "curseforge-index",
        &|_, _, _| {}
    )
    .is_err());
}

#[test]
#[ignore = "Downloads JourneyMap through the verified alternate Modrinth publication"]
fn curseforge_installs_journeymap_without_key() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().to_path_buf()).unwrap();
    let profile = store.create("Direct test", "26.4.1", "forge", "").unwrap();
    let dir = store.directory(&profile.id).unwrap();
    fs::write(dir.join("mods/old-journeymap.jar"), b"old").unwrap();
    fs::write(dir.join("garita-content.json"), serde_json::json!([{
        "project":"32274", "version":"1", "name":"JourneyMap", "file":"old-journeymap.jar", "url":"https://edge.forgecdn.net/files/0/1/old.jar", "sha1":"", "sha512":"", "size":3, "source":"curseforge", "kind":"mod", "conflicts":[], "requires":[]
    }]).to_string()).unwrap();
    let projects =
        catalog::search(&store, "JourneyMap", "mod", "curseforge", Some(&profile), 0).unwrap();
    let project = projects
        .iter()
        .find(|p| p.install_id.as_deref() == Some("32274"))
        .unwrap_or_else(|| {
            panic!("JourneyMap must be directly installable from the catalog: {projects:?}")
        });
    catalog::install(
        &store,
        &profile.id,
        project.install_id.as_deref().unwrap(),
        "mod",
        "curseforge",
        &|_, _, _| {},
    )
    .unwrap();
    let items = catalog::installed(&store, &profile.id).unwrap();
    let item = items
        .iter()
        .find(|item| item.curseforge_project.as_deref() == Some("32274"))
        .unwrap();
    assert_eq!(item.source, "modrinth");
    assert_eq!(item.project, "lfHFW1mp");
    assert!(!dir.join("mods/old-journeymap.jar").exists());
    assert_eq!(items.len(), 1);
    let path = store
        .directory(&profile.id)
        .unwrap()
        .join("mods")
        .join(&item.file);
    assert!(item.file.contains("26.4.1"));
    assert_eq!(util::digest(&path, "sha1").unwrap(), item.sha1);
    assert_eq!(fs::metadata(path).unwrap().len(), item.size);
}

#[test]
#[ignore = "Downloads JourneyMap and its dependencies through official Modrinth releases"]
fn curseforge_installs_required_dependencies() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().to_path_buf()).unwrap();
    let profile = store
        .create("Dependency test", "26.4.1", "fabric", "")
        .unwrap();
    catalog::install(
        &store,
        &profile.id,
        "32274",
        "mod",
        "curseforge",
        &|_, _, _| {},
    )
    .unwrap();
    let items = catalog::installed(&store, &profile.id).unwrap();
    let journey = items
        .iter()
        .find(|item| item.project == "lfHFW1mp")
        .unwrap();
    assert_eq!(journey.curseforge_project.as_deref(), Some("32274"));
    assert!(journey.requires.contains(&"P7dR8mSH".to_owned()));
    let dependency = items
        .iter()
        .find(|item| item.project == "P7dR8mSH")
        .unwrap();
    let path = store
        .directory(&profile.id)
        .unwrap()
        .join("mods")
        .join(&dependency.file);
    assert_eq!(util::digest(&path, "sha1").unwrap(), dependency.sha1);
}

#[test]
#[ignore = "Queries the official download page for a CurseForge-only mod"]
fn exclusive_curseforge_mod_has_compatible_download_page() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().to_path_buf()).unwrap();
    let profile = store.create("FTB test", "1.21.1", "neoforge", "").unwrap();
    let url = catalog::compatible_curseforge_page(&profile, "314906").unwrap();
    assert_eq!(url.host_str(), Some("www.curseforge.com"));
    assert!(url
        .path()
        .starts_with("/minecraft/mc-mods/ftb-chunks-forge/download/"));
}

#[test]
#[ignore = "Downloads a shader from the matching Modrinth publication"]
fn curseforge_installs_linked_shader() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().to_path_buf()).unwrap();
    let profile = store.create("Shader test", "1.21.1", "fabric", "").unwrap();
    let projects = catalog::search(
        &store,
        "Complementary Reimagined",
        "shader",
        "curseforge",
        Some(&profile),
        0,
    )
    .unwrap();
    let project = projects
        .iter()
        .find(|p| p.title.to_lowercase().contains("reimagined") && p.install_id.is_some())
        .unwrap();
    catalog::install(
        &store,
        &profile.id,
        project.install_id.as_deref().unwrap(),
        "shader",
        "curseforge",
        &|_, _, _| {},
    )
    .unwrap();
    let items = catalog::installed(&store, &profile.id).unwrap();
    let shader = items.iter().find(|item| item.kind == "shader").unwrap();
    assert_eq!(shader.source, "modrinth");
    let path = store
        .directory(&profile.id)
        .unwrap()
        .join("shaderpacks")
        .join(&shader.file);
    assert_eq!(util::digest(&path, "sha1").unwrap(), shader.sha1);
}

#[test]
fn saved_curseforge_key_is_never_returned_to_the_frontend() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().to_path_buf()).unwrap();
    let mut settings = store.settings().unwrap();
    settings.curseforge_key = "private-test-key".into();
    store.save_settings(settings, false).unwrap();
    let (mut public, configured) = store.public_settings().unwrap();
    assert!(configured);
    assert!(public.curseforge_key.is_empty());
    public.language = "es".into();
    store.save_settings(public, false).unwrap();
    assert_eq!(store.settings().unwrap().curseforge_key, "private-test-key");
    assert_eq!(store.settings().unwrap().language, "es");
    let (public, _) = store.public_settings().unwrap();
    store.save_settings(public, true).unwrap();
    let (public, configured) = store.public_settings().unwrap();
    assert!(!configured);
    assert!(public.curseforge_key.is_empty());
}
