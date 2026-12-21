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
- CurseForge browsing on the official website, local file imports and import of downloaded modpack instance folders, with optional authorized API integration.
- MRPACK import and export, reusable mod collections, mod toggles and profile duplication.
- World backups, mod-update rollback, crash log analysis, screenshots and playtime statistics.
- Customizable accent colors, searchable dark selectors and keyboard navigation. Available in Catalan, Spanish and English.

## Screenshots

Screenshots were captured from the application using isolated test data.

| Profile creation and version selection | CurseForge local import |
| --- | --- |
| ![Searchable game-version selector in the installation dialog](docs/screenshots/version-selector.png) | ![Official CurseForge browsing and local content import](docs/screenshots/curseforge.png) |

## Installation

The [GitHub Actions workflow](https://github.com/angelgonzaaleezz/GaritaLauncher/actions/workflows/build.yml) builds distributable artifacts for Linux, Windows and macOS. Download the corresponding artifact from a successful workflow run, or build locally using the instructions below.

| Platform | Package |
| --- | --- |
| Linux | `.deb` or `.AppImage` |
| Windows | `.msi` or NSIS `.exe` |
| macOS | `.dmg` |

For Debian/Ubuntu, install the locally built package:

```sh
sudo apt install ./src-tauri/target/release/bundle/deb/GaritaLauncher_0.1.0_amd64.deb
```

For the portable Linux AppImage:

```sh
chmod +x ./src-tauri/target/release/bundle/appimage/GaritaLauncher_0.1.0_amd64.AppImage
./src-tauri/target/release/bundle/appimage/GaritaLauncher_0.1.0_amd64.AppImage
```

If FUSE is unavailable, set `APPIMAGE_EXTRACT_AND_RUN=1` when running the AppImage.

## Getting started

1. Create an installation with the game version and mod loader you want to use.
2. Download its game files from the installation management screen.
3. Browse the catalog or import content compatible with that installation.
4. Choose a player account type, select the installation and click **Play**.

**Premium** uses Microsoft's official authentication flow. Configure an approved Microsoft application client ID in Settings and authenticate using your licensed Minecraft account. Online session tokens are kept in memory.

**Offline** saves a local player name and permits local play with a complete, authorized Minecraft installation. Authenticated multiplayer services require a valid Premium session. The user must have permission to use their copy of Minecraft. See the [Minecraft EULA](https://www.minecraft.net/en-us/eula).

## CurseForge integration

The default CurseForge workflow opens the official CurseForge website and imports files downloaded by the user. Mods, shaders, resource packs, worlds and downloaded modpack instance folders are supported. Choose the correct Minecraft version and loader for local content.

CurseForge ZIP manifests referencing external files require those files to be obtained through an authorized distribution method. Install the pack with the official CurseForge app and use **Import instance folder** to copy the downloaded files into a separate GaritaLauncher installation. Manually imported mods are updated manually.

The [official CurseForge API](https://docs.curseforge.com/rest-api/) requires authorization and a non-transferable developer key. An optional API connection is available for authorized users. Existing keys are withheld from the frontend when settings are loaded. GaritaLauncher does not embed a shared key, derive restricted download URLs, or redistribute mods. Third-party distribution restrictions are respected. Fully automated integration without user configuration requires an approved credential-management solution under the [API terms](https://support.curseforge.com/support/solutions/articles/9000207405-curse-forge-3rd-party-api-terms-and-conditions).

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

The current development version is **0.1.0**. Linux builds, local installation management, official game preparation, Java detection, modern loader preparation, Modrinth dependencies, backups, local imports and the native UI have been tested. Full Microsoft-authenticated gameplay, the optional CurseForge API connection and cross-platform installer testing require further validation. See [PROGRESS.md](PROGRESS.md) for development notes.

## License

GaritaLauncher is licensed under the [MIT License](LICENSE). Contributions are welcome.

Minecraft is a trademark of Mojang Studios and Microsoft. GaritaLauncher is an independent project and is not affiliated with Mojang, Microsoft or CurseForge. No proprietary Minecraft files are included.
