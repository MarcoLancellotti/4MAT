#Requires -Version 5.1
[CmdletBinding()]
param([switch]$Full,[string]$Cache = (Join-Path $PSScriptRoot '../.build/Full/downloads'))
if (!$Full) {throw 'Préparation réservée au mode -Full.'}
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$resources = Join-Path $root 'src-tauri/resources'
$bin = Join-Path $root 'src-tauri/full-bin'
$licenses = Join-Path $resources 'licenses'
$null = New-Item -ItemType Directory -Force $Cache,$bin,$licenses
$ProgressPreference = 'SilentlyContinue'

function Fetch([string]$Url, [string]$Path, [string]$Digest = '') {
    if ($Digest -and (Test-Path -LiteralPath $Path) -and (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash -eq $Digest) {return}
    $staged = "$Path.partial"
    & curl.exe -fLsS --proto '=https' --proto-redir '=https' --retry 4 --connect-timeout 20 --max-time 600 -o $staged $Url
    if ($LASTEXITCODE) {throw "Téléchargement impossible : $Url"}
    if ($Digest -and (Get-FileHash -LiteralPath $staged -Algorithm SHA256).Hash -ne $Digest) {
        throw "Empreinte SHA-256 incorrecte : $Url"
    }
    Move-Item -LiteralPath $staged -Destination $Path -Force
}

$ytTag = '2026.12.06'
$denoTag = 'v2.9.9'
$ffTag = '9.1'
$ytBase = "https://github.com/yt-dlp/yt-dlp/releases/download/$ytTag"
$ytRaw = "https://raw.githubusercontent.com/yt-dlp/yt-dlp/$ytTag"
$ytDigest = 'ac8abef21e2c2a6a341cff7969b05497aad40390b22beb5ab1bd1cdcf8792df5'
$denoDigest = 'efdeb5d780faba02b4af2dddaaae6b360c188f97f0e43774df56e0240b7aeade'
$ffDigest = 'b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd'
$sumFile = Join-Path $Cache 'SHA2-256SUMS'
$sigFile = Join-Path $Cache 'SHA2-256SUMS.sig'
$keyFile = Join-Path $resources 'yt-dlp-public.asc'
Fetch "$ytRaw/public.key" $keyFile '45d6b415928b5f3e228b461fa9e6d7eb56a824931c785ece00279a06c7a6d6e5'
Fetch "$ytBase/SHA2-256SUMS" $sumFile '5c1fd3cea8ab22020eda0e5abc37167c7fe9a9c5c671be4eec066febf72bdb0f'
Fetch "$ytBase/SHA2-256SUMS.sig" $sigFile '28bb7b006735fead022ce8176ff255d6f76c994ab2e7b2d66dc87eb96faa45a3'
$gpg = (Get-Command gpg.exe -ErrorAction SilentlyContinue).Source
if (-not $gpg) {$gpg = Join-Path $env:ProgramFiles 'Git/usr/bin/gpg.exe'}
if (-not (Test-Path -LiteralPath $gpg)) {throw 'Installez Git pour Windows ou GnuPG sur le poste de développement.'}
$ring = (New-Item -ItemType Directory -Force (Join-Path $Cache 'gnupg')).FullName
$cygpath = Join-Path (Split-Path $gpg -Parent) 'cygpath.exe'
function Gpg-Path([string]$Path) {
    if (Test-Path -LiteralPath $cygpath) {return (& $cygpath -u $Path)}
    return $Path
}
$ringArgs = @('--batch','--no-options','--no-autostart','--homedir',(Gpg-Path $ring))
# Decode only the pinned public key. An import can try to open an agent
# socket whose path exceeds the Windows limit in deep checkouts.
$publicRing = Gpg-Path (Join-Path $ring 'yt-dlp.gpg')
& $gpg @ringArgs --yes --output $publicRing --dearmor (Gpg-Path $keyFile)
if ($LASTEXITCODE) {throw 'Clé publique yt-dlp illisible.'}
$verification = & $gpg @ringArgs --no-default-keyring --keyring $publicRing --no-auto-key-retrieve --status-fd 1 --verify (Gpg-Path $sigFile) (Gpg-Path $sumFile)
if ($LASTEXITCODE -or -not ($verification -match '^\[GNUPG:\] VALIDSIG AC0CBBE6848D6A873464AF4E57CF65933B5A7581 ')) {
    throw 'Signature de la liste des empreintes yt-dlp non vérifiée.'
}
if (-not ((Get-Content -LiteralPath $sumFile) -match "^$ytDigest\s+\*?yt-dlp\.exe$")) {
    throw 'Le manifeste signé ne contient pas la version attendue de yt-dlp.exe.'
}
Copy-Item -LiteralPath $sumFile,$sigFile -Destination $licenses -Force
Fetch "$ytBase/yt-dlp.exe" (Join-Path $bin 'yt-dlp.exe') $ytDigest
$denoArchive = Join-Path $Cache "deno-$denoTag-win64.zip"
$ffArchive = Join-Path $Cache "ffmpeg-$ffTag-essentials.zip"
Fetch "https://github.com/denoland/deno/releases/download/$denoTag/deno-x86_64-pc-windows-msvc.zip" $denoArchive $denoDigest
Fetch "https://github.com/GyanD/codexffmpeg/releases/download/$ffTag/ffmpeg-$ffTag-essentials_build.zip" $ffArchive $ffDigest

Add-Type -AssemblyName System.IO.Compression.FileSystem
function Extract-File([string]$Archive, [string]$Entry, [string]$Path, [string]$Digest = '') {
    if ($Digest -and (Test-Path -LiteralPath $Path) -and (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash -eq $Digest) {return}
    $zip = [IO.Compression.ZipFile]::OpenRead($Archive)
    try {
        $file = $zip.GetEntry($Entry)
        if (-not $file) {throw "Entrée manquante : $Entry"}
        $staged = "$Path.partial"
        [IO.Compression.ZipFileExtensions]::ExtractToFile($file, $staged, $true)
        if ($Digest -and (Get-FileHash -LiteralPath $staged -Algorithm SHA256).Hash -ne $Digest) {
            throw "Empreinte de l’exécutable extrait incorrecte : $Entry"
        }
        Move-Item -LiteralPath $staged -Destination $Path -Force
    } finally {$zip.Dispose()}
}
Extract-File $denoArchive 'deno.exe' (Join-Path $bin 'deno.exe') '0c4af03c7512cd49fb3133539a75d4df13359ea4dc60fbf0029c8303ec061b88'
$ffDir = "ffmpeg-$ffTag-essentials_build"
Extract-File $ffArchive "$ffDir/bin/ffmpeg.exe" (Join-Path $bin 'ffmpeg.exe') 'ed8f66cb877087a96f5bbb40a2944f0e764f2ad8870d5cb647360d912e62bc07'
Extract-File $ffArchive "$ffDir/bin/ffprobe.exe" (Join-Path $bin 'ffprobe.exe') 'df0199f606faa88e9ad192732a7c3987acfb647663534c297772e17730611a08'

Push-Location $root
try {
    & node scripts/check-resources.mjs
    if ($LASTEXITCODE) {throw 'Resource verification failed.'}
} finally {Pop-Location}
