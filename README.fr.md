<p align="center">
  <img src="visuels/banner-fr.png" width="100%" alt="4MAT — Du lien au fichier.">
</p>

<p align="center">
  <strong>Téléchargeur universel de vidéos et d’audio pour Windows</strong><br>
  YouTube, TikTok, Instagram, Snapchat, lecteurs intégrés et liens directs dans une seule file.
</p>

<p align="center">
  <a href="https://github.com/MarcoLancellotti/4MAT/releases/download/v1.0.10/4MAT_1.0.10_x64-setup.exe"><img src="visuels/download-fr.png" width="282" alt="Télécharger 4MAT pour Windows x64"></a>
  <a href="visuels/demo.mp4"><img src="visuels/demo-fr.png" width="200" alt="Voir la démo de 38 secondes"></a>
</p>

<p align="center">
  <a href="https://github.com/MarcoLancellotti/4MAT/releases/tag/v1.0.10"><strong>v1.0.10</strong></a> &nbsp;·&nbsp; Windows x64 &nbsp;·&nbsp; 7,03 Mio &nbsp;·&nbsp; <a href="https://github.com/MarcoLancellotti/4MAT/releases/download/v1.0.10/SHA256SUMS.txt">SHA&#8209;256</a> &nbsp;·&nbsp; <a href="README.md"><strong>English</strong></a><br>
  <sub>Gratuit et open source · Sans compte 4MAT · 6&nbsp;langues</sub>
</p>

<a href="visuels/4mat-fr.png">
  <picture>
    <source media="(max-width: 600px)" srcset="visuels/tasks-fr.png">
    <img src="visuels/4mat-fr.png" width="100%" alt="YouTube en MP4, vidéo verticale de Wikimedia Commons et son du lecteur W3Schools en MP3 dans la même file">
  </picture>
</a>

## Trois liens, deux vidéos et un MP3

Collez les trois liens d’un coup, un par ligne. Pour chaque lien, choisissez ce que vous voulez garder.

- **Une vidéo en MP4.** Choisissez une résolution disponible pour la vidéo YouTube.
- **Un clip vertical.** Conservez le cadrage d’origine de la vidéo Wikimedia Commons.
- **Le son seul.** Enregistrez en MP3 la piste d’un lecteur intégré à une page web.

Mettez un transfert en pause, reprenez-le ou relancez uniquement les échecs. La file affiche le débit et le temps restant dès qu’elle peut les estimer. Retrouvez vos fichiers dans la [bibliothèque locale](visuels/queue.png) et lancez la lecture dans 4MAT.

[Voir le parcours en 38 secondes](visuels/demo.mp4) · [Agrandir la file](visuels/4mat-fr.png) · [Voir la bibliothèque](visuels/queue.png)

## Installer 4MAT

**[Télécharger pour Windows x64](https://github.com/MarcoLancellotti/4MAT/releases/download/v1.0.10/4MAT_1.0.10_x64-setup.exe)** · [Notes de version](https://github.com/MarcoLancellotti/4MAT/releases/tag/v1.0.10) · [Empreintes SHA-256](https://github.com/MarcoLancellotti/4MAT/releases/download/v1.0.10/SHA256SUMS.txt)

L’installateur en français pèse **7,03 Mio**. Il est **non signé** et Windows peut afficher un avertissement. WebView2 Evergreen est requis. Nous avons testé l’application sous Windows 11 x64 avec WebView2 déjà installé. Conservez les protections de Windows activées.

1. Installez 4MAT. Collez un lien et cliquez sur **Analyser**.
2. Au premier usage, choisissez **Installer les outils** pour télécharger **178,78 Mio** supplémentaires après votre accord, ou **Utiliser des fichiers locaux**. L’analyse reprend après vérification.
3. Choisissez **MP4 compatible**, la résolution et le dossier, puis **Télécharger en MP4**. Pour garder uniquement le son, choisissez **Audio** et le format souhaité.

**Linux est prévu pour la prochaine mise à jour.** L’application propose le français, l’anglais, le néerlandais, l’allemand, l’espagnol et l’italien. Le thème peut suivre Windows ou rester clair ou sombre.

<details>
<summary><strong>Préparer les outils hors ligne</strong></summary>

Le premier téléchargement complet représente environ **185,80 Mio** avec l’installateur, hors WebView2, médias et reprises. Prévoyez aussi de l’espace pour l’extraction et les conversions.

| Fournisseur | Fichier original pour l’import hors ligne | Octets |
| --- | --- | ---: |
| [yt-dlp 2026.12.06](https://github.com/yt-dlp/yt-dlp/releases/tag/2026.12.06) | yt-dlp.exe | 23 634 477 |
| [Deno 2.9.9](https://github.com/denoland/deno/releases/tag/v2.9.9) | deno-x86_64-pc-windows-msvc.zip | 44 360 302 |
| [Gyan Essentials 9.1](https://github.com/GyanD/codexffmpeg/releases/tag/9.1) | ffmpeg-9.1-essentials_build.zip | 119 467 219 |

Réunissez les fichiers demandés dans un dossier, sans les renommer ni extraire les ZIP, puis sélectionnez ce dossier. 4MAT contrôle les empreintes et vérifie la signature du manifeste yt-dlp. FFmpeg et ffprobe partagent un ZIP. Si WebView2 manque, l’amorceur Microsoft a besoin d’Internet. [WebView2 Evergreen](https://developer.microsoft.com/microsoft-edge/webview2/)

</details>

## Sites et formats

4MAT accepte les liens de pages compatibles, certains lecteurs intégrés et les liens directs vers des médias. La prise en charge varie selon le site et le contenu. Respectez les conditions de chaque site et enregistrez uniquement les médias que vous avez le droit de télécharger.

| Sortie | Formats proposés |
| --- | --- |
| Vidéo | MP4 compatible (H.264 et AAC si une piste audio existe), MKV |
| Audio | MP3, M4A, WAV, FLAC |

La qualité dépend des pistes disponibles. Le profil MP4 compatible convertit les pistes si nécessaire.

<details>
<summary><strong>Exemples testés et limites connues</strong></summary>

Avant de remplacer une version privée, fermez 4MAT et sauvegardez votre profil, votre bibliothèque et vos médias. Nous avons testé l’exécutable extrait de l’installateur avec des profils isolés. La mise à niveau sur place, l’installation sans WebView2 et l’ouverture de la file depuis une notification restent à vérifier.

Essais de la version 1.0.10 RC1 du 12 décembre 2026 sous Windows 11 x64. Les résultats concernent chaque exemple testé.

- Des vidéos de YouTube, TikTok, Instagram, Snapchat et Dailymotion ont été téléchargées, décodées intégralement et ouvertes dans 4MAT.
- Deux pages Wikimedia Commons, une page Internet Archive et le lecteur de W3Schools ont fonctionné. Des liens MP4 directs de W3Schools, d’Internet Archive et de la NASA (SVS) ont également abouti.
- Les deux liens Vimeo ont échoué à l’analyse. Sur Commons, le lien direct WebM a échoué au choix du format alors que la page du clip a fonctionné. Si ce cas se présente, essayez le lien de la page.
- Le suivi d’un deuxième transfert Internet Archive s’est arrêté au bout de 230 secondes sans confirmation de fin. Les flux HLS et DASH ont été testés en local.

La [liste des extracteurs de yt-dlp](https://github.com/yt-dlp/yt-dlp/blob/2026.12.06/supportedsites.md) est indicative. Plusieurs entrées peuvent correspondre au même site.

</details>

<details>
<summary><strong>Confidentialité, données locales et mises à jour</strong></summary>

La file, les réglages et la bibliothèque restent sur votre PC. Lors de la préparation des outils, le lien reste en mémoire. Le téléchargement des outils contacte leurs fournisseurs. L’analyse et les transferts contactent les sites choisis et leurs hébergeurs. Windows et WebView2 peuvent établir leurs propres connexions. Relisez tout diagnostic avant de le partager.

Les mises à jour automatiques de 4MAT sont désactivées. Les nouvelles versions paraîtront dans [Releases](https://github.com/MarcoLancellotti/4MAT/releases).

</details>

<details>
<summary><strong>Pourquoi les estimations changent-elles ?</strong></summary>

La durée estimée dépend du débit et de la taille connue du média. Pendant une interruption, 4MAT conserve la progression et suspend l’estimation. Si le fournisseur d’un outil refuse la reprise, la jauge tient compte du téléchargement complet à refaire. La vérification et l’extraction ont leur propre état.

</details>

## Projet

Créé par Marco Lancellotti

[Sources ZIP](https://github.com/MarcoLancellotti/4MAT/releases/download/v1.0.10/4MAT_1.0.10_Sources.zip) · [Compilation](BUILD.md) · [Tests](TESTS.md) · [Contribuer](CONTRIBUTING.md) · [Sécurité](SECURITY.md) · [Évolutions](CHANGELOG.md)

Le code original que le projet est habilité à licencier est sous [GPL-3.0-only](LICENSE). [Droits](RIGHTS.md) · [Notices des tiers](NOTICES.md) · [Crédits des médias](CREDITS.md)

La démo est muette. Le MP3 apparaît dans la file et sa piste sonore est absente du film. Les transferts sont réels, le débit a été limité pour rendre la progression lisible et deux attentes ont été raccourcies.

Big Buck Bunny · (c) copyright 2008, Blender Foundation / www.bigbuckbunny.org  
Baby Chick Hatching · Two Drs Homestead · [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/)
