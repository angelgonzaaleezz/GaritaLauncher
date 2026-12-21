# GaritaLauncher — estat

## Desenvolupament

- Projecte Tauri 2 / Rust / React / TypeScript / SQLite, amb interfície OLED i tres idiomes.
- Motor Vanilla, versions oficials, Java autodetectat/Adoptium, Fabric i instal·ladors moderns Forge/NeoForge.
- Comptes Premium (OAuth Microsoft) i Offline (nom local personalitzable i persistent), amb joc local Offline sense comprovació de Microsoft i autenticació oficial per a Premium.
- Catàlegs Modrinth/CurseForge, resolució transitiva de dependències declarades, MRPACK i import CurseForge, gestió de mods i perfils, còpies, logs i estadístiques.
- SafeUpdate amb backup i reversió de fitxers; actualització opcional abans de jugar. Recomanacions, resum de retorn bàsic, galeria, col·leccions persistents reutilitzables i exportació MRPACK amb configuracions.

- Poliment OLED: quatre selectors personalitzats amb cerca, navegació amb teclat i estats d’accessibilitat. Color d’accent adaptat al contrast i als estats interactius.
- CurseForge sense clau per defecte: navegació web oficial, importació de fitxers locals i carpetes d’instàncies descarregades. Connexió API opcional sense exposar la clau desada a la interfície.

## Verificació

- Instal·ladors release generats per a Linux amd64 (.deb i AppImage). L’AppImage ha iniciat durant 15 segons amb dades aïllades i ha creat una base SQLite amb integritat correcta.
- Compilació TypeScript/Vite i Rust/Tauri Linux correctes.
- Proves locals de perfils independents, toggles, persistència i restauració de mons. Proves dels dos tipus de compte, importació local, Offline amb i sense sessió Microsoft, i arguments del procés de joc; la prova usa credencials i executables de prova.
- Proves reals Modrinth (Iris, dependències, col·leccions, restauració de mods i export/import MRPACK amb configuracions).
- Preparació Vanilla oficial 26.4.1 (115 biblioteques i 5.404 recursos, més preparació offline).
- Preparació real Minecraft 1.21.1 amb Java 21 gestionat i Fabric 0.20.1, Forge 52.1.22 i NeoForge 21.1.268.
- Finestra nativa Linux iniciada amb dades de prova: catàleg real i diàleg de nova instal·lació verificats per accessibilitat. GNOME ha denegat la captura visual.

- Importació local de mods, shaders, textures, mons i carpetes de modpacks provada. Validació de les URL oficials, rebuig de duplicats, preservació del perfil original i ocultació de la clau desada.
- Selectors de perfils, versions, loaders i idioma provats amb teclat al navegador a 1180×760 i 880×600, cerca i Escape, contrast amb accent fosc i flux de CurseForge. Selector de versió verificat també a la finestra nativa del paquet .deb amb la llista real de Mojang.
- Selector Premium/Offline i camp de nom local verificats a la finestra nativa. Les proves de persistència i arrencada s’han executat amb dades locals de prova; la comprovació Premium autenticada queda pendent perquè l’usuari no disposa ara d’un Client ID autoritzat.

## Pendent abans d'una versió estable

- Provar l'inici de sessió i l'execució real de Minecraft amb un compte de pagament i un client ID de Microsoft autoritzat.
- Provar l’execució de Fabric, Forge i NeoForge amb autenticació real (la instal·lació automatitzada dels loaders antics no està garantida).
- Provar la connexió API opcional de CurseForge amb una clau autoritzada. La via web/importació local està disponible sense clau.
- OptiFine requereix integració específica i verificació de les condicions aplicables.
- Completar actualitzacions signades del launcher quan Anggo Labs tingui un canal oficial de distribució.
- Validar els instal·ladors Windows/macOS amb el workflow de compilació; cap artefacte ha estat publicat.
- Millorar la gestió de conflictivitat no declarada, historial i predicció, edició avançada de packs i col·leccions.

