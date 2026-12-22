# GaritaLauncher — estat

## Desenvolupament

- Projecte Tauri 2 / Rust / React / TypeScript / SQLite, amb interfície OLED i tres idiomes.
- Motor Vanilla, versions oficials, Java autodetectat/Adoptium, Fabric i instal·ladors moderns Forge/NeoForge.
- Comptes Premium (OAuth Microsoft) i Offline (nom local personalitzable i persistent), amb joc local Offline sense comprovació de Microsoft i autenticació oficial per a Premium.
- Catàlegs Modrinth/CurseForge, resolució transitiva de dependències declarades, MRPACK i import CurseForge, gestió de mods i perfils, còpies, logs i estadístiques.
- SafeUpdate amb backup i reversió de fitxers; actualització opcional abans de jugar. Recomanacions, resum de retorn bàsic, galeria, col·leccions persistents reutilitzables i exportació MRPACK amb configuracions.

- Poliment OLED: quatre selectors personalitzats amb cerca, navegació amb teclat i estats d’accessibilitat. Color d’accent adaptat al contrast i als estats interactius.
- CurseForge sense clau per defecte: cerca amb ModDex i instal·lació directa des de Modrinth quan hi ha una publicació compatible del mateix projecte. Modpack Index i MCIM són alternatives; els mods exclusius poden requerir una clau autoritzada o la descàrrega oficial. Connexió API oficial opcional amb autenticació de CDN i sense exposar la clau desada.
- Versió 1.0.0: SmartMods analitza metadades i protegeix dependències en canviar o eliminar mods; SmartPacks edita col·leccions, recupera metadades MRPACK, exporta manifests CurseForge, verifica l'integritat i permet recuperar còpies. Comeback comprova actualitzacions reals. Crash Doctor llegeix informes encara que falti el log principal. Actualitzacions del launcher des de GitHub amb verificació SHA-256 i instal·lació manual. Import local d'OptiFine compatible amb Forge.

## Verificació

- Instal·ladors release generats per a Linux amd64 (.deb i AppImage). L’AppImage ha iniciat durant 15 segons amb dades aïllades i ha creat una base SQLite amb integritat correcta.
- Compilació TypeScript/Vite i Rust/Tauri Linux correctes.
- Proves locals de perfils independents, toggles, persistència i restauració de mons. Proves dels dos tipus de compte, importació local, Offline amb i sense sessió Microsoft, i arguments del procés de joc; la prova usa credencials i executables de prova.
- Proves reals Modrinth (Iris, dependències, col·leccions, restauració de mods i export/import MRPACK amb configuracions).
- Preparació Vanilla oficial 26.4.1 (115 biblioteques i 5.404 recursos, més preparació offline).
- Preparació real Minecraft 1.21.1 amb Java 21 gestionat i Fabric 0.20.1, Forge 52.1.22 i NeoForge 21.1.268.
- Finestra nativa Linux iniciada amb dades de prova: catàleg real i diàleg de nova instal·lació verificats per accessibilitat. GNOME ha denegat la captura visual.

- Importació local de mods, shaders, textures, mons i carpetes de modpacks provada. Validació de les URL oficials, rebuig de duplicats, preservació del perfil original i ocultació de la clau desada.
- Cerca real amb Modpack Index verificada per a les quatre categories, incloent FTB Chunks amb filtre de versió i loader, i paginació sense clau. Les cinc proves locals del motor també han passat.
- Cerca i instal·lació real de JourneyMap per a Forge i Fabric 26.4.1 sense clau des del catàleg CurseForge mitjançant la correspondència ModDex/Modrinth, incloent les dependències de Fabric. Reemplaçament d'una instal·lació anterior i enllaç de descàrrega compatible de FTB Chunks verificats.
- Selectors de perfils, versions, loaders i idioma provats amb teclat al navegador a 1180×760 i 880×600, cerca i Escape, contrast amb accent fosc i flux de CurseForge. Selector de versió verificat també a la finestra nativa del paquet .deb amb la llista real de Mojang.
- Selector Premium/Offline i camp de nom local verificats a la finestra nativa. Les proves de persistència i arrencada s’han executat amb dades locals de prova; la comprovació Premium autenticada queda pendent perquè l’usuari no disposa ara d’un Client ID autoritzat.

## Limitacions i verificacions externes

- Provar l'inici de sessió i l'execució real de Minecraft amb un compte de pagament i un client ID de Microsoft autoritzat.
- Provar l’execució de Fabric, Forge i NeoForge amb autenticació real (la instal·lació automatitzada dels loaders antics no està garantida).
- Provar la connexió API opcional de CurseForge amb una clau autoritzada. La via web/importació local està disponible sense clau.
- OptiFine es limita a la importació del JAR oficial per a una combinació compatible de Minecraft i Forge; cal provar cada combinació amb el fitxer de l'usuari.
- Les actualitzacions es descarreguen amb SHA-256 de GitHub i l'usuari executa l'instal·lador. La instal·lació automàtica signada requeriria una clau de signatura persistent.
- Els instal·ladors Windows/macOS es compilen amb GitHub Actions; l'execució nativa depèn de sistemes de prova disponibles.
- Els conflictes no declarats només es poden determinar amb proves en execució; SmartMods presenta avisos basats en les metadades locals.

