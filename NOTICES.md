# Third-party notices / Notices des tiers

Original code licensed by the project uses [GPL-3.0-only](LICENSE). Each third-party component retains its own terms. Le code original autorisé relève de la GPL version 3 uniquement. Les textes des tiers, y compris les variantes de GPL, restent applicables séparément.

The full existing notices, copyright lines and original licence grants are in [the resources notice directory](src-tauri/resources/licenses). The source of 4MAT and its visual assets retain the attribution boundaries described in [RIGHTS.md](RIGHTS.md). The two large notice supplements are checked by SHA-256 during the build. They include original text and indicate where each original notice was found.

After consent, 4MAT retrieves yt-dlp from its official release authenticated by the signed checksum list, Deno from denoland/deno and FFmpeg/ffprobe from GyanD/codexffmpeg. It downloads complete, pinned packages. The published engine key fingerprint is `AC0C BBE6 848D 6A87 3464 AF4E 57CF 6593 3B5A 7581`. No engine is included in this source copy. [yt-dlp key](https://github.com/yt-dlp/yt-dlp/blob/2026.12.06/public.key) · [Gyan build](https://github.com/GyanD/codexffmpeg/releases/tag/9.1) · [Deno release](https://github.com/denoland/deno/releases/tag/v2.9.9)

After npm installation and Cargo dependency fetch, `node scripts/prepare-notices.mjs` regenerates the Rust/JavaScript inventory from the matching package texts. The [main source list](scripts/distribution-sources.json) and [additional FFmpeg input list](scripts/ffmpeg-sources.json) record the sources, hashes, revisions and original notice members. To independently recheck the two supplements, run `python -B scripts/source-notices.py --fetch`. Downloads go in `.build/notice-sources`. Use `--archives DIRECTORY` to verify an existing archive collection, and `--write` to regenerate the two supplements after inspection. Rebuilding the application uses the checked-in full notices.

Repackaging the engines would require separate checks of the Gyan patch set, the Windows wheel build inputs and transitive Deno/V8 notices. This lightweight package leaves the engines with their original suppliers.

## Lightweight build

The setup includes the user interface, the 4MAT program and linked libraries, notices, public verification material, NSIS components and the Microsoft WebView2 bootstrapper. [Installed notice index](src-tauri/resources/licenses/LIRE-MOI.txt) includes exact source links and SHA-256 values for the five MPL packages in the Cargo inventory. This inventory also covers build-time dependencies. The Rust DEFLATE decoder uses flate2 1.1.11, covered by [Dependencies.txt](src-tauri/resources/licenses/Dependencies.txt).

The four media programs come directly from their suppliers or from the local folder chosen by the user. FFmpeg and ffprobe share the Gyan Essentials ZIP. The [download and extraction code](src-tauri/src/provision.rs) and [operation recovery code](src-tauri/src/provision/operation.rs) use pinned archive data and [executable hashes](src-tauri/resources/versions.json). Their licences and supplier notices remain available alongside the application. Review the supplier terms before repackaging or mirroring any of these files.

## Stylesheet and Windows packaging

The compiled stylesheet contains Tailwind CSS 4.3.5 styles. The exact [MIT text](src-tauri/resources/licenses/Tailwind-MIT.txt) is copied from node_modules/tailwindcss/LICENSE and distributed separately from Dependencies.txt. The lockfile and resource checks pin this input. 

The reference Windows setup uses NSIS 3.13 with System, nsDialogs, StartMenu and LangDLL. The uninstaller includes System and LangDLL. The NSIS files retain the zlib/libpng terms and LZMA retains CPL 1.0 with the explicit linking permission in [NSIS-COPYING.txt](src-tauri/resources/licenses/NSIS-COPYING.txt). Changes to the LZMA module itself remain subject to CPL 1.0. [Upstream information](https://nsis.sourceforge.io/License)

Both include [nsis_tauri_utils 0.6.1](https://github.com/tauri-apps/nsis-tauri-utils/releases/tag/nsis_tauri_utils-v0.6.1), with the [MIT](src-tauri/resources/licenses/NSIS-Tauri-MIT.txt) and [Apache 2.0](src-tauri/resources/licenses/NSIS-Tauri-Apache-2.0.txt) texts.

The static x64 loader from [Microsoft.Web.WebView2 1.0.3800.47](https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47) is covered by the [SDK licence](src-tauri/resources/licenses/WebView2-SDK-LICENSE.txt) and [SDK notices](src-tauri/resources/licenses/WebView2-SDK-NOTICE.txt). Preserve the copyright, terms and disclaimer. The Microsoft-signed Evergreen bootstrapper is a separate component included as described by [Microsoft](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution). Runtime installation is subject to Microsoft's own terms. The setup does not contain a full WebView2 runtime.

Les textes complets restent accessibles hors ligne dans le dossier resources/licenses de l’application. Le module LZMA conserve sa licence et son exception de liaison. Le chargeur statique du SDK, l’amorceur Evergreen et l’environnement d’exécution relèvent de conditions distinctes. Les moteurs multimédias proviennent de leurs fournisseurs ou d’un dossier local choisi par l’utilisateur.
