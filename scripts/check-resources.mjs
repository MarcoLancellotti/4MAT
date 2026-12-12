import { createHash } from "node:crypto";
import { createReadStream } from "node:fs";
import { readFile, stat } from "node:fs/promises";
import { fileURLToPath } from "node:url";

const resource = name => fileURLToPath(new URL("../src-tauri/resources/" + name, import.meta.url));
const versions = JSON.parse(await readFile(resource("versions.json"), "utf8"));
if(!process.argv.includes("--light")) for (const name of ["yt-dlp.exe", "deno.exe", "ffmpeg.exe", "ffprobe.exe"]) {
  const hash = createHash("sha256");
  for await (const chunk of createReadStream(resource("../full-bin/" + name))) hash.update(chunk);
  if (hash.digest("hex") !== versions.sha256[name]) {
    throw new Error("Composant manquant ou différent de la distribution verrouillée : " + name);
  }
}
const signingInputs = {
  "yt-dlp-public.asc": "45d6b415928b5f3e228b461fa9e6d7eb56a824931c785ece00279a06c7a6d6e5",
  "licenses/SHA2-256SUMS": "5c1fd3cea8ab22020eda0e5abc37167c7fe9a9c5c671be4eec066febf72bdb0f",
  "licenses/SHA2-256SUMS.sig": "28bb7b006735fead022ce8176ff255d6f76c994ab2e7b2d66dc87eb96faa45a3",
};
for (const [name, expected] of Object.entries(signingInputs)) {
  if (createHash("sha256").update(await readFile(resource(name))).digest("hex") !== expected) {
    throw new Error("Élément de vérification yt-dlp différent de la publication authentifiée : " + name);
  }
}
for (const name of ["licenses/Deno-MIT.md","licenses/FFmpeg-GPL.txt",
  "licenses/yt-dlp-third-party.txt","licenses/Dependencies.txt","licenses/Inter-OFL.txt"]) {
  if (!(await stat(resource(name))).size) throw new Error("Notice ou certificat manquant : " + name);
}
// These hashes cover the full texts reproduced from the pinned source archives.
const verifiedNotices = {
  "4MAT-GPL-3.0.txt": "3972dc9744f6499f0f9b2dbf76696f2ae7ad8af9b23dde66d6af86c9dfb36986",
  "Tailwind-MIT.txt": "60e0b68c0f35c078eef3a5d29419d0b03ff84ec1df9c3f9d6e39a519a5ae7985",
  "THIRD-PARTY-NOTICES.txt": "0326b8fe1e2b662ce169475d435762a518b3174991fd0063efee2ac898bc7361",
  "FFmpeg-Complement.txt": "084c98a54311b8f27558385fd16733c98f2bd7cf07a7d2726aef7b9b48d6a850",
};
for (const [name, expected] of Object.entries(verifiedNotices)) {
  const contents = await readFile(resource("licenses/" + name));
  if (createHash("sha256").update(contents).digest("hex") !== expected) {
    throw new Error("Texte de notice incomplet ou différent : " + name);
  }
}
console.log("4MAT • empreintes et notices présentes.");
