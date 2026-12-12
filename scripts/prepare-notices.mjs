import {execFileSync} from "node:child_process";
import {createHash} from "node:crypto";
import {readFileSync, readdirSync, writeFileSync} from "node:fs";
import path from "node:path";
import {fileURLToPath} from "node:url";

const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const meta = JSON.parse(execFileSync("cargo", [
  "metadata", "--features", "light-engines", "--locked", "--offline", "--format-version", "1",
  "--filter-platform", "x86_64-pc-windows-msvc", "--manifest-path", "src-tauri/Cargo.toml",
], {cwd:root, encoding:"utf8", maxBuffer:64 * 1024 * 1024}));
const lock = JSON.parse(readFileSync(path.join(root,"package-lock.json"),"utf8"));
const index = [];
const texts = new Map();
const licenseFile = /^(licen[cs]es?|copying|copyright|notice|unlicense|authors)(?:[.\-_ ].*)?$/i;

function licensePaths(dir) {
  const found = [];
  for (const entry of readdirSync(dir,{withFileTypes:true})) {
    if (!licenseFile.test(entry.name)) continue;
    const file = path.join(dir,entry.name);
    if (entry.isFile()) found.push(file);
    if (entry.isDirectory()) {
      for (const child of readdirSync(file,{withFileTypes:true})) {
        if (child.isFile()) found.push(path.join(file,child.name));
      }
    }
  }
  return found.sort();
}

function add(name, version, expression, repository, files) {
  const id = name + " " + version;
  const references = [];
  for (const file of new Set(files)) {
    const content = readFileSync(file,"utf8").replaceAll("\r\n","\n").trim();
    if (!content || content.includes("\u0000")) continue;
    const key = createHash("sha256").update(content).digest("hex").slice(0,20);
    if (!texts.has(key)) texts.set(key,content);
    references.push(path.basename(file) + " [" + key + "]");
  }
  index.push([id, expression || "Voir le projet d’origine", repository, ...references].filter(Boolean).join("  |  "));
}

for (const pkg of meta.packages.filter(p=>p.source)) {
  const dir = path.dirname(pkg.manifest_path);
  const files = licensePaths(dir);
  if (pkg.license_file) files.push(path.resolve(dir,pkg.license_file));
  add(pkg.name,pkg.version,pkg.license,pkg.repository || pkg.homepage,files);
}
for (const [location,entry] of Object.entries(lock.packages)) {
  // The stylesheet ships even though its generator is a dev dependency.
  if (location === "node_modules/tailwindcss") {
    const css = path.resolve(root,location);
    if (JSON.parse(readFileSync(path.join(css,"package.json"),"utf8")).version !== entry.version)
      throw new Error("Tailwind version differs from lock");
    writeFileSync(path.join(root,"src-tauri/resources/licenses/Tailwind-MIT.txt"),
      readFileSync(path.join(css,"LICENSE")));
    continue;
  }
  if (!location || entry.dev) continue;
  const dir = path.resolve(root,location);
  const pkg = JSON.parse(readFileSync(path.join(dir,"package.json"),"utf8"));
  const repo = typeof pkg.repository === "object" ? pkg.repository.url : pkg.repository;
  add(pkg.name,pkg.version,pkg.license,repo,licensePaths(dir));
}

const header = "4MAT • Dépendances JavaScript et Rust\n\n" +
  "Inventaire des paquets résolus pour la cible Windows x64, y compris les outils de compilation de Rust. " +
  "Les références entre crochets renvoient aux textes originaux regroupés dans la suite de ce fichier.\n\n";
const body = [...texts.entries()].map(([key,text])=>"["+key+"]\n"+text);
writeFileSync(path.join(root,"src-tauri/resources/licenses/Dependencies.txt"),
  header + index.sort().join("\n") + "\n\n" + body.join("\n\n") + "\n","utf8");
console.log(index.length + " paquets inventoriés, " + texts.size + " textes distincts.");
