# Build 4MAT / Compiler 4MAT

[English](README.md) · [Français](README.fr.md) · [Tests](TESTS.md)

## Windows x64

Verified configuration for **1.0.10**. These versions describe the tested environment. Older versions have not been qualified.

Configuration vérifiée pour **1.0.10**. Les versions antérieures des prérequis restent à qualifier.

- Windows 11 x64, build 26300. PowerShell 7, Git for Windows, Microsoft Edge and WebView2 Evergreen.
- Visual Studio Build Tools with Desktop development with C++, MSVC x64 and a Windows SDK.
- Node.js 26.13.0 with npm 11.20.0, Python 3.14.7 with Pillow 12.3.0.
- Rust 1.99.1 and Cargo 1.99.1, `x86_64-pc-windows-msvc`. Use the local Tauri CLI resolved by npm.

Extract the entire ZIP into an empty, short local path. Keep dotfiles, binary resources and line endings intact. Run PowerShell in the folder containing `package.json`. The first build fetches public dependencies, the NSIS toolchain and the Microsoft bootstrapper. Media tools are unnecessary for this build.

Extrayez le ZIP complet dans un dossier local vide au chemin court. Préservez les fichiers commençant par un point, les ressources et les fins de ligne. Ouvrez PowerShell à la racine contenant `package.json`. La première compilation récupère les dépendances, NSIS et l’amorceur Microsoft. Les outils multimédias sont facultatifs pour cette construction.

```powershell
$env:PYTHONUTF8 = "1"
python -m pip install Pillow==12.3.0
# Clean source export before building / Export propre des sources avant compilation
python -B scripts/controle-confidentialite.py presentation .
node scripts/check-resources.mjs --light
npm.cmd ci --no-audit --fund=false
.\scripts\build-windows.ps1 -Light -Setup -Distribution
Get-FileHash -Algorithm SHA256 ".build/Distribution/target/release/bundle/nsis/4MAT_1.0.10_x64-setup.exe"
```

Run the presentation check on a clean source export before adding generated files. The inventory covers this revision of the documentation, screenshots and demo. Pillow is required. From a Git clone, export tracked files with `git archive --format=zip -o ../4mat-source.zip HEAD` and extract the ZIP into an empty directory. Run the presentation check there. Run the remaining build commands from the build directory. Review changes before updating the inventory. [Test instructions](TESTS.md)

Contrôlez la présentation dans un export propre des sources avant d’ajouter les fichiers générés. L’inventaire couvre cette révision des guides, des captures et de la démo. Le contrôle exige Pillow. Depuis un clone Git, créez un export avec la commande `git archive` ci-dessus. Extrayez-le dans un dossier vide et lancez-y le contrôle de présentation. Exécutez les autres commandes depuis le dossier de compilation. Examinez les modifications avant toute mise à jour de l’inventaire.

## Windows identities / Identités Windows

| Build | Product and Start menu | AppUserModelID |
| --- | --- | --- |
| `-Light -Setup` | 4MAT RC1 | app.fourmat.desktop.rc1 |
| `-Light -Setup -Distribution` | 4MAT | app.fourmat.desktop |

Both produce `4MAT.exe`. The first configuration isolates the candidate. The second uses the historical 4MAT identity, which can replace an existing 4MAT installation. Its separate output is `.build/Distribution/target/release/bundle/nsis/4MAT_1.0.10_x64-setup.exe`. Do not install it alongside an existing 4MAT profile for evaluation. These technical identifiers imply no domain ownership.

Les deux configurations produisent `4MAT.exe`. Utilisez la première pour évaluer la RC1. La seconde reprend l’identité historique et peut remplacer une installation existante. Les profils de test ne sont jamais fusionnés automatiquement. Fermez l’application avant une sauvegarde. Conservez une copie séparée du profil, de la bibliothèque et des médias avant une reprise volontaire sur le même compte Windows. Ne fusionnez pas de bases actives.

The lockfiles constrain application dependencies. SDKs, the signing state, PE timestamps and supplier bootstrapper revisions may affect binary hashes. Compare a downloaded candidate against the checksum for that exact file. A local rebuild can have a different hash.

Les verrous fixent les dépendances du projet. Les outils système, les horodatages et l’amorceur peuvent faire varier les octets. Vérifiez le fichier reçu avec sa propre empreinte.
