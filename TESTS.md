# Tests sur Windows x64 · Windows x64 tests

Dans un export propre des sources, commencez par le [contrôle de présentation](BUILD.md). Il vérifie les documents et les médias, y compris les quatre vignettes de la file et de la démo. Un fichier ajouté ou une empreinte modifiée doit faire échouer le contrôle.

Start with the [presentation check](BUILD.md) in a clean source export. It verifies documents and media, including the four queue and demo previews. An extra file or a changed digest must cause the check to fail.

Après la construction légère documentée dans les guides, lancez la suite suivante dans PowerShell. Edge et Pillow sont nécessaires. La suite visuelle utilise un profil de recette local. Les tests de confidentialité emploient des marqueurs artificiels.

After building the lightweight package as described in the guides, run these checks in PowerShell with Edge and Pillow available. The visual test uses an isolated profile. Privacy tests use synthetic markers.

```powershell
$env:FOURMAT_UI_DIST="dist-light"
npm.cmd test
npm.cmd run test:ui
python -B tests/confidentialite.py
python -B scripts/controle-confidentialite.py light
```

## Essais natifs facultatifs · Optional native tests

Travaillez dans une copie jetable. Les essais natifs utilisent les moteurs officiels comme mires. Cette étape distincte télécharge les fichiers publics, vérifie les signatures et les empreintes, puis les place hors des ressources du setup léger. Prévoyez Git pour Windows ou GnuPG et curl. L’essai de mise à jour manuelle contacte la publication officielle. La suite inclut des jonctions temporaires et un passage à la Corbeille Windows sur un fichier synthétique.

Use a disposable copy. Native tests require the four official programs as fixtures. This separate step downloads them, verifies the published yt-dlp signature and pinned digests, and places them outside the lightweight resources. Git for Windows or GnuPG and curl are required. The manual update test contacts the official release site. The suite creates temporary junctions and uses the Windows Recycle Bin for a synthetic file.

```powershell
.\scripts\prepare-tools.ps1 -Full
$env:CARGO_HOME = Join-Path $PWD ".build/Distribution/cargo-home"
$env:CARGO_TARGET_DIR = Join-Path $PWD ".build/tests"
$env:FOURMAT_TEST_IMPORT = Join-Path $PWD ".build/test-import"
New-Item $env:FOURMAT_TEST_IMPORT -ItemType Directory -Force | Out-Null
Copy-Item src-tauri/full-bin/yt-dlp.exe $env:FOURMAT_TEST_IMPORT
Copy-Item .build/Full/downloads/deno-v2.9.9-win64.zip (Join-Path $env:FOURMAT_TEST_IMPORT "deno-x86_64-pc-windows-msvc.zip")
Copy-Item .build/Full/downloads/ffmpeg-9.1-essentials.zip (Join-Path $env:FOURMAT_TEST_IMPORT "ffmpeg-9.1-essentials_build.zip")
cargo test --locked --features light-engines --manifest-path src-tauri/Cargo.toml -- --include-ignored --test-threads=1
```

Les tests de reprise figurent dans [operation.rs](src-tauri/src/provision/operation.rs). Le mode léger utilise exclusivement le ZIP officiel Essentials de Gyan. Les répertoires de test, caches et fichiers binaires n’ont pas à accompagner les sources.

See [operation.rs](src-tauri/src/provision/operation.rs) for recovery tests. The lightweight build exclusively uses the official Gyan Essentials ZIP. Keep generated binaries, test directories and caches out of source distributions.

## Clonage et contrôles ciblés · Checkout checks

Conservez .gitattributes avant la première indexation. Après clonage, exécutez `node scripts/check-resources.mjs --light` avant de construire. Les ressources et les fichiers de signature de test doivent rester identiques octet par octet. La recette Edge inclut des scénarios simulés pour les réponses 206 et 200, une panne de lecture et les journaux hors ligne.

Keep .gitattributes before the first Git add. After checkout, run `node scripts/check-resources.mjs --light` before building. Resources and test signature fixtures must stay byte-identical. Edge tests include simulated 206 and 200 responses, status failure and offline logs.
