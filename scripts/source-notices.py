"""Verify pinned sources and assemble their original redistribution notices offline."""
import argparse
from contextlib import contextmanager
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import shutil
import tarfile
import tempfile
import zipfile


ROOT = Path(__file__).resolve().parents[1]
SOURCES = ROOT / ".build/notice-sources"
LICENSES = ROOT / "src-tauri/resources/licenses"
RULES = Path(__file__).with_name("distribution-sources.json")
INSTALLED = "THIRD-PARTY-NOTICES.txt"
FFMPEG_NOTICES = "FFmpeg-Complement.txt"
INDEXES = ("origines.json", "components/origines.json", "rust-1.0.5/index.json",
           "curl-impersonate-1.0.5/index.json", "outils-1.0.5/index.json")
MIB = 1024**2


def load(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def write_json(path, obj):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(obj, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


def sha256(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def checked_rel(name):
    p = PurePosixPath(name)
    if not name or p.is_absolute() or ".." in p.parts or "\\" in name or ":" in name or "\0" in name:
        raise ValueError(f"Chemin d'archive non admis : {name!r}")
    return p


@contextmanager
def members(path):
    # Never extract using a path provided by an archive. Never follow its links.
    if path.suffix == ".zip":
        with zipfile.ZipFile(path) as archive:
            yield ((e.filename, "dir" if e.is_dir() else "link" if e.external_attr >> 28 == 10 else "file",
                    e.file_size, lambda e=e: archive.open(e)) for e in archive.infolist())
    else:
        with tarfile.open(path, "r|*") as archive:
            yield ((e.name, "file" if e.isfile() else "dir" if e.isdir() else "link" if e.issym() or e.islnk() else "special",
                    e.size, lambda e=e: archive.extractfile(e)) for e in archive)


def notice_text(data, name):
    try:
        text = data.decode("utf-8-sig")
    except UnicodeDecodeError:
        text = data.decode("latin-1")
    text = text.replace("\r\n", "\n").replace("\r", "\n")
    if name.endswith((".h", ".cpp")):
        # Preserve *all* the opening copyright and grant comments, without installing code.
        comments = re.match(r"(?:\s+|//[^\n]*\n|/\*[\s\S]*?\*/)+", text)
        if not comments or "copyright" not in comments.group().lower():
            raise ValueError(f"En-tête de licence absent : {name}")
        text = comments.group()
    if not text.strip() or "\0" in text:
        raise ValueError(f"Notice illisible : {name}")
    return text.strip()


def build_notices(rules, directory=SOURCES, output_name=INSTALLED):
    originals = {p.name: p.read_text(encoding="utf-8-sig") for p in LICENSES.iterdir()
                 if p.suffix.lower() in (".md", ".txt") and p.name not in
                 ({FFMPEG_NOTICES, INSTALLED} if output_name == INSTALLED else {FFMPEG_NOTICES})}
    mapping, blocks, source_texts = [], {}, {}
    for row in rules:
        wanted = set(row["notices"])
        seen = set()
        if not wanted:
            continue
        with members(directory / row["archive"]) as entries:
            for name, kind, size, read in entries:
                rel = "/".join(PurePosixPath(name).parts[1:])
                if rel not in wanted or kind != "file":
                    continue
                if rel in seen or size > 2 * MIB:
                    raise ValueError(f"Notice répétée ou trop grande : {name}")
                seen.add(rel)
                with read() as stream:
                    text = notice_text(stream.read(size + 1), rel)
                key = hashlib.sha256(text.encode("utf-8")).hexdigest()
                source_texts[key] = text
                existing = next((f for f, content in originals.items() if text in content), None)
                if not existing:
                    blocks[key] = text
                mapping.append({"archive": row["archive"], "component": row["component"], "revision": row["revision"],
                                "binary": row["binary"], "origin": row["origin"], "member": rel, "sha256Text": key,
                                "destination": existing or output_name})
                if "match" in row:
                    mapping[-1]["match"] = row["match"]
        if seen != wanted:
            raise ValueError(f"Notice absente : {row['archive']} {sorted(wanted - seen)}")
    lines = ["4MAT — Third-party notices / Notices tierces", "",
             "Les références ci-dessous indiquent le composant, la révision, le programme concerné,",
             "l’origine, le fichier d’origine et la destination de son texte. Les autres notices",
             "installées dans ce dossier complètent cet index (voir LIRE-MOI.txt).",
             "References give the component, revision, program, source and destination of each notice.",
             "Text identifiers are SHA-256 digests of the UTF-8 notice with LF line endings.", ""]
    if output_name == FFMPEG_NOTICES:
        lines += ["FFmpeg / ffprobe — sources candidates de huit bibliothèques.",
                  "La version de quatre bibliothèques ressort des programmes. Les autres restent à confirmer.",
                  "La recette, les modifications et les options réellement appliquées restent à rapprocher.",
                  "Four library versions have binary evidence. The remaining versions and build patches require confirmation.", ""]
    for m in mapping:
        lines += [f"{m['component']} {m['revision']} | {m['binary']}", m["origin"],
                  f"{m['archive']} / {m['member']} -> {m['destination']} [{m['sha256Text']}]", ""]
        if "match" in m:
            lines += [m["match"], ""]
    for key, block in blocks.items():
        lines.extend([f"[{key}]", block, ""])
    merged = ("\n".join(lines) + "\n").encode("utf-8")
    outputs = {name: text.encode("utf-8") for name, text in originals.items()}
    outputs[output_name] = merged
    for m in mapping:
        body = source_texts[m["sha256Text"]].encode("utf-8")
        m["byteOffsetLF"] = outputs[m["destination"]].index(body)
        m["byteLengthLF"] = len(body)
    return merged, mapping


if __name__ == "__main__":
    import subprocess
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archives", type=Path, default=SOURCES)
    parser.add_argument("--ffmpeg-archives", type=Path, help="Optional separate location for the additional FFmpeg inputs")
    parser.add_argument("--fetch", action="store_true", help="Download missing archives from the pinned HTTPS origins")
    parser.add_argument("--write", action="store_true", help="Replace the two generated notice supplements")
    args = parser.parse_args()
    for specification, output in [(RULES, INSTALLED), (RULES.with_name("ffmpeg-sources.json"), FFMPEG_NOTICES)]:
        rows = load(specification)
        directory = (args.ffmpeg_archives or args.archives) if output == FFMPEG_NOTICES else args.archives
        for row in rows:
            if not row["notices"]:
                continue
            path = directory / checked_rel(row["archive"])
            if not path.resolve().is_relative_to(directory.resolve()):
                raise ValueError("Unexpected archive path")
            if args.fetch and not path.exists():
                path.parent.mkdir(parents=True, exist_ok=True)
                with tempfile.TemporaryDirectory(dir=path.parent) as tmp:
                    stage = Path(tmp) / "download"
                    subprocess.run(["curl.exe", "--fail", "--location", "--proto", "=https",
                                    "--proto-redir", "=https", "--max-filesize", str(2**31-1),
                                    "--max-time", "600", "--output", str(stage), row["origin"]], check=True)
                    if sha256(stage) != row["sha256"]:
                        raise ValueError("Archive digest mismatch: " + row["component"])
                    stage.replace(path)
            if not path.is_file() or sha256(path) != row["sha256"]:
                raise ValueError("Missing or different archive: " + row["archive"])
        merged, matches = build_notices(rows, directory, output)
        destination = LICENSES / output
        if args.write:
            destination.write_bytes(merged)
        if destination.read_bytes() != merged:
            raise ValueError("Different full notice: " + output)
        print(output, len(matches), "original notice mappings checked")
