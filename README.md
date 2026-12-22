# GaritaLauncher

[![Build GaritaLauncher](https://github.com/angelgonzaaleezz/GaritaLauncher/actions/workflows/build.yml/badge.svg)](https://github.com/angelgonzaaleezz/GaritaLauncher/actions/workflows/build.yml)
[![MIT License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

GaritaLauncher is a free, open-source desktop launcher for **Minecraft Java Edition**, developed by Anggo Labs. It combines independent game installations, mod management and an OLED-dark interface in a lightweight Tauri application. It contains no advertising or bundled credentials.

## Features

- Minecraft version selection, official game downloads and integrity checks.
- Independent installations with dedicated worlds, mods, configuration and game logs.
- Vanilla, Fabric, Forge and NeoForge installation support, with automatic Java detection and managed Java runtimes.
- Microsoft-authenticated Premium accounts and persistent local Offline profiles for authorized Minecraft installations.
- Modrinth catalog with version and loader filtering, declared dependency resolution and compatible mod updates.
- CurseForge search via ModDex, direct installation from verified matching Modrinth projects, Modpack Index and MCIM fallbacks, official download pages and optional authorized API integration.
- MRPACK import/export, CurseForge ZIP manifest export and import, reusable editable mod collections, dependency-aware mod toggles and removal with backups.
- SmartMods local metadata diagnostics for Fabric, Forge and NeoForge, duplicate mod IDs, missing dependencies and declared conflicts.
- World backups, SafeUpdate repair and rollback, Comeback update summaries, crash log analysis, screenshots and playtime statistics.
- GitHub release checks and checksum-verified installer downloads directly from Settings.
- OptiFine support via import of a compatible official Forge JAR supplied by the user.
- Customizable accent colors, searchable dark selectors and keyboard navigation. Available in Catalan, Spanish and English.

## Screenshots

Screenshots were captured from the application using isolated test data.

| Profile creation and version selection | CurseForge local import |
| --- | --- |
| ![Searchable game-version selector in the installation dialog](docs/screenshots/version-selector.png) | ![Official CurseForge browsing and local content import](docs/screenshots/curseforge.png) |

## Installation

Download an installer from [GitHub Releases](https://github.com/angelgonzaaleezz/GaritaLauncher/releases/latest). The [GitHub Actions workflow](https://github.com/angelgonzaaleezz/GaritaLauncher/actions/workflows/build.yml) builds and attaches Linux, Windows and macOS installers with SHA-256 checksums. Settings can check for newer stable releases and download a verified installer for manual installation.

| Platform | Package |
| --- | --- |
| Linux | `.deb` or `.AppImage` |
| Windows | `.msi` or NSIS `.exe` |
| macOS | `.dmg` |

For Debian/Ubuntu, install the locally built package:

```sh
sudo apt install ./src-tauri/target/release/bundle/deb/GaritaLauncher_1.0.0_amd64.deb
```

For the portable Linux AppImage:

```sh
chmod +x ./src-tauri/target/release/bundle/appimage/GaritaLauncher_1.0.0_amd64.AppImage
./src-tauri/target/release/bundle/appimage/GaritaLauncher_1.0.0_amd64.AppImage
```

If FUSE is unavailable, set `APPIMAGE_EXTRACT_AND_RUN=1` when running the AppImage.

## Getting started

1. Create an installation with the game version and mod loader you want to use.
2. Download its game files from the installation management screen.
3. Browse the catalog or import content compatible with that installation.
4. Choose a player account type, select the installation and click **Play**.

**Premium** uses Microsoft's official authentication flow. Configure an approved Microsoft application client ID in Settings and authenticate using your licensed Minecraft account. Online session tokens are kept in memory.

**Offline** saves a local player name and permits local play with a complete, authorized Minecraft installation. Authenticated multiplayer services require a valid Premium session. The user must have permission to use their copy of Minecraft. See the [Minecraft EULA](https://www.minecraft.net/en-us/eula).

## SmartMods and SmartPacks

Open an installation to inspect local mod metadata, check compatible updates, toggle or remove mods, and create, rename, replace or delete reusable collections. Removing a mod creates a backup. Managed dependencies are checked before changes; local JAR metadata can reveal duplicate IDs and missing dependencies, but cannot predict all runtime conflicts.

Export an MRPACK for Modrinth-managed content or a CurseForge ZIP manifest for exact CurseForge-managed mods. Both formats keep configuration overrides and reference authorized files without bundling game binaries or unmanaged mods. Imported MRPACK files are matched to Modrinth by their hashes when possible. For compatible OptiFine versions, download the JAR from the [official OptiFine site](https://optifine.net/downloads) and import it into a matching Forge installation.

## CurseForge integration

Without a CurseForge key, the mod and modpack catalog uses [ModDex](https://moddex.gg/api/docs), with [Modpack Index](https://www.modpackindex.com/api) as an alternative. When the same project has a compatible release on Modrinth, GaritaLauncher installs that release and its required dependencies through the official Modrinth API. Mods exclusive to CurseForge may use the [MCIM](https://www.mcimirror.top/) metadata mirror when third-party distribution is explicitly permitted. Downloads are verified by hash and size. MCIM can be unavailable, and CurseForge announced API-key authentication for direct CDN downloads. The official compatible file page and local import remain available for exclusive content. Shaders and resource packs use Modpack Index and matching Modrinth releases when available; worlds can be browsed on the official website.

CurseForge ZIP manifests referencing external files require those files to be obtained through an authorized distribution method. Install the pack with the official CurseForge app and use **Import instance folder** to copy the downloaded files into a separate GaritaLauncher installation. Manually imported mods are updated manually.

The [official CurseForge API](https://docs.curseforge.com/rest-api/) requires authorization and a non-transferable developer key. Configuring an authorized key switches the CurseForge catalog to the official API and authenticates official CDN downloads using the `x-api-key` header. Existing keys are withheld from the frontend when settings are loaded. GaritaLauncher does not embed a shared key, derive restricted download URLs, or redistribute mods. Third-party distribution restrictions are respected. Fully automated integration without user configuration requires an approved credential-management solution under the [API terms](https://support.curseforge.com/support/solutions/articles/9000207405-curse-forge-3rd-party-api-terms-and-conditions).

## Development and compilation

Requirements:

- Node.js 22 or newer and npm.
- Stable Rust and Cargo.
- [Tauri 2 platform prerequisites](https://v2.tauri.app/start/prerequisites/).

On Debian/Ubuntu, install the native build dependencies:

```sh
sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev patchelf
```

On Windows, install Microsoft C++ Build Tools and WebView2. On macOS, install the Xcode Command Line Tools.

Clone and start the project:

```sh
git clone https://github.com/angelgonzaaleezz/GaritaLauncher.git
cd GaritaLauncher
npm ci
npm run tauri dev
```

Build distributable installers:

```sh
npm run tauri build
```

Packages are written to `src-tauri/target/release/bundle/`. The frontend can be built independently with `npm run build`.

### Tests

```sh
npm run build
cargo test --locked --manifest-path src-tauri/Cargo.toml --no-default-features
```

Optional network integration tests download official Minecraft game files and public mod dependencies into isolated temporary directories:

```sh
cargo test --locked --manifest-path src-tauri/Cargo.toml --no-default-features --test launcher -- --ignored --nocapture
```

## Architecture

| Layer | Technology |
| --- | --- |
| Desktop | Tauri 2 |
| Interface | React, TypeScript, Vite |
| Game engine and integrations | Rust |
| Local persistence | SQLite |
| Build automation | GitHub Actions (Linux, Windows, macOS) |

GaritaLauncher downloads game files at runtime from official services. This repository contains the launcher source, assets and build configuration. User installations and secrets stay in the local application data directory. Dependency libraries retain their own licenses.

## Project status

Version **1.0.0** includes the installation manager, content catalogs, SmartMods, SmartPacks, backups, Crash Doctor, collections and release update checks. Linux compilation and local integration tests have been exercised, including direct installation from matching Modrinth projects. Full Premium gameplay requires an approved Microsoft client ID and a licensed account. Exclusive CurseForge downloads require an authorized API key when the CDN enforces authentication or the mirror is unavailable. OptiFine is limited to user-supplied compatible Forge JARs. Cross-platform builds are tracked in GitHub Actions. See [PROGRESS.md](PROGRESS.md) for validation details.

## License

GaritaLauncher is licensed under the [MIT License](LICENSE). Contributions are welcome.

Minecraft is a trademark of Mojang Studios and Microsoft. GaritaLauncher is an independent project and is not affiliated with Mojang, Microsoft or CurseForge. No proprietary Minecraft files are included.
