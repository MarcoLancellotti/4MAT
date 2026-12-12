<p align="center">
  <img src="visuels/banner-en.png" width="100%" alt="4MAT — From link to file.">
</p>

<p align="center">
  <strong>Universal video &amp; audio downloader for Windows</strong><br>
  One queue for YouTube, TikTok, Instagram, Snapchat, embedded players and direct links.
</p>

<p align="center">
  <a href="https://github.com/MarcoLancellotti/4MAT/releases/download/v1.0.10/4MAT_1.0.10_x64-setup.exe"><img src="visuels/download-en.png" width="260" alt="Download 4MAT for Windows x64"></a>
  <a href="visuels/demo.mp4"><img src="visuels/demo-en.png" width="200" alt="Watch the 38-second demo"></a>
</p>

<p align="center">
  <a href="https://github.com/MarcoLancellotti/4MAT/releases/tag/v1.0.10"><strong>v1.0.10</strong></a> &nbsp;·&nbsp; Windows x64 &nbsp;·&nbsp; 7.03 MiB &nbsp;·&nbsp; <a href="https://github.com/MarcoLancellotti/4MAT/releases/download/v1.0.10/SHA256SUMS.txt">SHA&#8209;256</a> &nbsp;·&nbsp; <a href="README.fr.md"><strong>Français</strong></a><br>
  <sub>Free and open source · No 4MAT account · 6&nbsp;languages</sub>
</p>

<a href="visuels/4mat-en.png">
  <picture>
    <source media="(max-width: 600px)" srcset="visuels/tasks-en.png">
    <img src="visuels/4mat-en.png" width="100%" alt="One queue with a YouTube MP4, a vertical Wikimedia Commons clip and an MP3 from a W3Schools player">
  </picture>
</a>

## Three links, two videos and an MP3

Paste all three links at once, one per line. Choose what to save for each one.

- **An MP4 video.** Pick an available resolution for the YouTube video.
- **A vertical clip.** Keep the Wikimedia Commons video in its original portrait orientation.
- **Just the audio.** Save the soundtrack from an embedded player as an MP3.

Pause a transfer, resume it later or retry only the failed items. The queue shows download speed and time remaining when estimates are available. Find your files in the [local library](visuels/library.png) and play them in 4MAT.

[Watch the 38-second demo](visuels/demo.mp4) · [View the queue](visuels/4mat-en.png) · [Open the library screenshot](visuels/library.png)

## Install 4MAT

**[Download for Windows x64](https://github.com/MarcoLancellotti/4MAT/releases/download/v1.0.10/4MAT_1.0.10_x64-setup.exe)** · [Release notes](https://github.com/MarcoLancellotti/4MAT/releases/tag/v1.0.10) · [SHA-256 checksums](https://github.com/MarcoLancellotti/4MAT/releases/download/v1.0.10/SHA256SUMS.txt)

The **7.03 MiB** installer is in French. It is **unsigned**, so Windows may display a warning. WebView2 Evergreen is required. We tested the app on Windows 11 x64 with WebView2 already installed. Keep Windows security protections enabled.

1. Install 4MAT. Paste a link and select **Analyze**.
2. On first use, choose **Install tools** to download another **178.78 MiB** with your approval, or choose **Use local files**. Analysis resumes after verification.
3. Select **Compatible MP4**, pick a resolution and destination, then choose **Download as MP4**. To save just the soundtrack, select **Audio** and choose a format.

**Linux is planned for the next update.** The app supports English, French, Dutch, German, Spanish and Italian. Choose a light or dark theme or follow Windows.

<details>
<summary><strong>Prepare the tools for offline use</strong></summary>

A fresh download including the installer totals about **185.80 MiB**, excluding WebView2, media and retries. Allow additional space for extraction and conversion.

| Supplier | Original file for offline import | Bytes |
| --- | --- | ---: |
| [yt-dlp 2026.12.06](https://github.com/yt-dlp/yt-dlp/releases/tag/2026.12.06) | yt-dlp.exe | 23,634,477 |
| [Deno 2.9.9](https://github.com/denoland/deno/releases/tag/v2.9.9) | deno-x86_64-pc-windows-msvc.zip | 44,360,302 |
| [Gyan Essentials 9.1](https://github.com/GyanD/codexffmpeg/releases/tag/9.1) | ffmpeg-9.1-essentials_build.zip | 119,467,219 |

Keep the files named as shown, in one folder, without unpacking either ZIP. Select that folder when prompted. 4MAT checks the files against pinned hashes and verifies the signed yt-dlp manifest. FFmpeg and ffprobe share a single ZIP. If WebView2 is missing, the Microsoft bootstrapper needs network access. [WebView2 Evergreen](https://developer.microsoft.com/microsoft-edge/webview2/)

</details>

## Sites and formats

4MAT works with supported web pages, embedded players and direct media links. Availability varies by site and content. Follow each site’s terms and only download media you have permission to save.

| Output | Available formats |
| --- | --- |
| Video | Compatible MP4 (H.264 and AAC when audio is present), MKV |
| Audio | MP3, M4A, WAV, FLAC |

Quality depends on the available tracks. The compatible MP4 profile converts tracks when needed.

<details>
<summary><strong>Tested examples and known limitations</strong></summary>

Before replacing a private build, close 4MAT and back up your profile, library and media. We tested the executable extracted from the installer with isolated profiles. In-place upgrades, installation without WebView2 and opening the queue from a Windows notification remain unverified.

These results cover individual examples tested on 12 December 2026 with 4MAT 1.0.10 RC1 on Windows 11 x64.

- We downloaded, fully decoded and opened videos from YouTube, TikTok, Instagram, Snapchat and Dailymotion.
- Two Wikimedia Commons pages, one Internet Archive page and the W3Schools player worked. So did direct MP4 links from W3Schools, Internet Archive and NASA (SVS).
- Both Vimeo links failed during analysis. A direct WebM link from Commons failed during format selection, but the clip’s page worked. If this happens, try the page URL.
- We stopped monitoring a second Internet Archive transfer after 230 seconds without confirming completion. HLS and DASH tests used local streams.

[The yt-dlp extractor list](https://github.com/yt-dlp/yt-dlp/blob/2026.12.06/supportedsites.md) suggests other sources to try. Several entries can refer to a single site.

</details>

<details>
<summary><strong>Privacy, local data and updates</strong></summary>

Your queue, settings and library stay on your PC. The link stays in memory during tool setup. Downloading tools contacts their suppliers. Analysis and downloads contact the sites you choose and their media hosts. Windows and WebView2 may make their own connections. Review any diagnostics before sharing them.

Automatic 4MAT updates are off. Look for new versions in [Releases](https://github.com/MarcoLancellotti/4MAT/releases).

</details>

<details>
<summary><strong>Why do the size and time estimates change?</strong></summary>

The estimate depends on speed and the known size of the media. If a transfer stalls, 4MAT keeps the progress bar in place and pauses the estimate. If a tool supplier declines a partial download, the meter shows the full amount to download again. Verification and extraction have separate stages.

</details>

## Project

Created by Marco Lancellotti

[Source ZIP](https://github.com/MarcoLancellotti/4MAT/releases/download/v1.0.10/4MAT_1.0.10_Sources.zip) · [Build](BUILD.md) · [Tests](TESTS.md) · [Contribute](CONTRIBUTING.md) · [Security](SECURITY.md) · [Changelog](CHANGELOG.md)

[GPL-3.0-only](LICENSE) applies to the original code the project is authorised to license. [Rights](RIGHTS.md) · [Third-party notices](NOTICES.md) · [Media credits](CREDITS.md)

The silent demo shows real transfers. The MP3 appears in the queue, with no audio in the film. We limited download speed to make progress easy to follow and shortened two waiting periods.

Big Buck Bunny · (c) copyright 2008, Blender Foundation / www.bigbuckbunny.org  
Baby Chick Hatching · Two Drs Homestead · [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/)
