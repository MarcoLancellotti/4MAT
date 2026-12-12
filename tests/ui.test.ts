import test from "node:test";
import assert from "node:assert/strict";
import { messages } from "../src/messages.ts";
import { displayModel, editModel } from "../src/naming.ts";

test("les champs de nommage traduits conservent les anciens modèles et les littéraux", () => {
  const model = "Prise {titre} {auteur} {date} {index}";
  for (const [lang, expected] of [["en","{title}"], ["de","{titel}"], ["nl","{titel}"], ["it","{titolo}"], ["es","{título}"], ["fr","{titre}"]] as const) {
    setLanguage(lang);
    const shown = displayModel(model);
    assert.ok(shown.startsWith("Prise " + expected));
    assert.equal(editModel(model, shown), model);
    assert.equal(editModel("", expected), "{titre}");
  }
  setLanguage("en");
  assert.equal(editModel("{title}_{titre}", "1-{title}_{title}"), "1-{title}_{titre}");
  assert.equal(editModel("{title}_{titre}", "{title}_{title} fin"), "{title}_{titre} fin");
  setLanguage("fr");
});
import { resolveLanguage, setLanguage, t, translateNotice, remainingTime, savedFiles } from "../src/i18n.ts";
import { finishedGroups, taskbarProgress } from "../src/desktopModel.ts";
import type { State, Task } from "../src/types.ts";
import {
  parseLines,
  allowedActions,
  bytes,
  duration,
  heights,
  safeImage,
  sourceKey,
  trackKey,
  trackTitle,
} from "../src/model.ts";

test("les catalogues conservent les paramètres et la préférence régionale", () => {
  const parameters = (message: string) => [...message.matchAll(/\{\w+\}/g)].map(match => match[0]).sort();
  for (const [source, translations] of Object.entries(messages)) {
    assert.equal(translations.length, 5, source);
    for (const text of translations) {
      assert.ok(text.trim().length, source);
      assert.deepEqual(parameters(text), parameters(source), source);
    }
  }
  assert.equal(resolveLanguage("system", ["nl-BE"]), "nl");
  assert.equal(resolveLanguage("system", ["fr-BE"]), "fr");
  assert.equal(resolveLanguage("system", ["ja-JP"]), "fr");
  assert.equal(resolveLanguage("de", ["nl-BE"]), "de");
  try {
    setLanguage("en", ["en-GB"]);
    assert.equal(t("Télécharger en {format}", {format:"MP4"}), "Download as MP4");
    assert.equal(savedFiles(1), "1 saved file");
    assert.equal(savedFiles(2), "2 saved files");
    assert.equal(translateNotice("Ce contenu est privé."), "This content is private.");
    assert.match(remainingTime(180), /^3\s*min/);
    assert.equal(bytes(1536), "1.5 KiB");
    setLanguage("de", ["de-DE"]);
    assert.equal(bytes(1536), "1,5 KiB");
  } finally { setLanguage("fr", ["fr-FR"]); }
});

test("les choix audio distinguent deux pistes de même langue dans un conteneur", () => {
  const first = {id:"direct",ext:"mkv",vcodec:"h264",acodec:"aac",language:"fr",bitrate:2500,audioTrack:"direct:1"};
  const second = {...first,audioTrack:"direct:2",audioBitrate:128,audioLabel:"Commentaire"};
  assert.equal(trackKey(first),"direct:1");
  assert.equal(trackTitle(first),"fr · aac · ID direct:1");
  assert.equal(trackTitle(second),"Commentaire · fr · aac · 128 kbit/s · ID direct:2");
  assert.equal(trackKey({...first,audioTrack:undefined}),"direct");
});

test("les paramètres signés, fragments et identités du lot restent intacts", () => {
  const signed = "https://exemple.test/media?x=3%2B2&sig=aa%2F44#t=18";
  assert.deepEqual(
    parseLines("  " + signed + "\r\n" + signed + "\nincorrect\n"),
    [signed, "incorrect"],
  );
});
test("une conversion n’affiche pas de pause et un transfert actif ne peut pas être retiré", () => {
  assert.equal(allowedActions.processing.includes("pause"), false);
  assert.equal(allowedActions.downloading.includes("remove"), false);
  assert.ok(allowedActions.interrupted.includes("resume"));
});
test("les résolutions sont distinctes et correspondent à des pistes vidéo", () => {
  const stream = { id: "x", ext: "mp4", vcodec: "h264", acodec: "aac" };
  const media = {
    id: "x",
    url: "https://exemple.test",
    source: "Test",
    title: "Test",
    formats: [
      { ...stream, height: 480 },
      { ...stream, height: 720 },
      { ...stream, height: 480 },
      { ...stream, vcodec: "none", height: 1080 },
    ],
  };
  assert.deepEqual(heights(media), [720, 480]);
});
test("les mesures connues, inconnues et nulles restent distinctes", () => {
  assert.equal(bytes(null), "Taille inconnue");
  assert.equal(bytes(0), "0 o");
  assert.equal(bytes(1024), "1 Kio");
  assert.equal(duration(3600), "1:00:00");
  assert.equal(duration(undefined), "Durée inconnue");
});
test("une miniature ne peut pas utiliser de schéma local ou actif", () => {
  assert.equal(safeImage("file:///C:/Media/test.jpg"), undefined);
  assert.equal(safeImage("javascript:alert(1)"), undefined);
  assert.equal(safeImage("https://nom:cle@example.test/test.jpg"), undefined);
  assert.equal(
    safeImage("https://example.test/test.jpg"),
    "https://example.test/test.jpg",
  );
});

test("les identités de source masquent les paramètres et distinguent la boucle locale", () => {
  for (const [url, label] of [
    ["https://www.youtube.com/watch?v=clip&sig=prive", "YouTube"],
    ["https://clip.example.test/film?jeton=prive", "clip.example.test"],
    ["http://127.0.5.8:8080/etude", "Source locale"],
    ["http://[::1]/etude", "Source locale"],
    ["https://127.example.test/etude", "127.example.test"],
  ]) {
    assert.equal(sourceKey({url, source:"Generic"}), label);
  }
});

test("la notification de collection attend la fin de la sélection et des transferts", () => {
  const task = (id: string, state: State) => ({id, state, spec: {groupId: "lot"}} as Task);
  const pending = new Set<string>();
  const adding = new Set(["lot"]);
  finishedGroups([task("1","downloading")], pending, adding);
  assert.deepEqual(finishedGroups([task("1","done")], pending, adding), []);
  adding.clear();
  assert.deepEqual(finishedGroups([task("1","done"), task("2","waiting")], pending, adding), []);
  const done = [task("1","done"), task("2","error")];
  assert.equal(finishedGroups(done, pending, adding).length, 1);
  assert.deepEqual(finishedGroups(done, pending, adding), []);
  assert.deepEqual(finishedGroups(done, new Set(), adding), []);
});

test("la barre Windows reprend les octets pondérés, signale l’inconnu et s’efface", () => {
  const small = { state:"downloading", bytes:5, total:10 } as Task;
  const big = { state:"downloading", bytes:0, total:90 } as Task;
  assert.equal(taskbarProgress([small,big]), 5);
  assert.equal(taskbarProgress([small,{...big,total:null}]), "busy");
  assert.equal(taskbarProgress([{...small,state:"paused"}]), "none");
});

import { kitMeter } from "../src/kitProgress.ts";
const sizes=[23634477,44360302,119467219];
const partial=[0,43742830,0];
const down={index:1,phase:"download",received:1000000,transferred:1000000,offset:0};
test("une réparation ne compte aucun outil réutilisé",()=>{
  assert.deepEqual(kitMeter(down,sizes,[0,sizes[1],0]),{value:1000000,max:44360302});
  assert.deepEqual(kitMeter({...down,transferred:24634477},sizes,sizes),{value:24634477,max:187461998});
});
test("206 décompte le préfixe et 200 rétablit le volume réel",()=>{
  assert.deepEqual(kitMeter({...down,offset:617472,transferred:382528},sizes,partial),{value:382528,max:43742830});
  assert.deepEqual(kitMeter(down,sizes,partial),{value:1000000,max:44360302});
});
test("le cache et les étapes sans compteur restent indéterminés",()=>{
  for (const phase of ["verify","connect","prepare","activate","extract"])
    assert.equal(kitMeter({...down,phase},sizes,[0,0,0]),null);
  assert.deepEqual(kitMeter({...down,phase:"import"},sizes,partial),{value:1000000,max:44360302});
});

import { readFileSync } from "node:fs";
test("la notice Tailwind installée est celle du paquet verrouillé",()=>{
  const read=(name:string)=>readFileSync(new URL("../"+name,import.meta.url));
  const pkg=JSON.parse(read("node_modules/tailwindcss/package.json").toString());
  assert.equal(pkg.version,JSON.parse(read("package-lock.json").toString()).packages["node_modules/tailwindcss"].version);
  const target="resources/licenses/Tailwind-MIT.txt";
  assert.equal(JSON.parse(read("src-tauri/tauri.conf.json").toString()).bundle.resources[target],target);
  assert.deepEqual(read("src-tauri/"+target),read("node_modules/tailwindcss/LICENSE"));
});

import { packageVolume } from "../src/kitProgress.ts";
test("la ligne suit la plage acceptée et le retour au plan après annulation",()=>{
  const resumed={...down,offset:617472};
  assert.equal(packageVolume(1,sizes[1],partial,resumed,true,false,true),43742830);
  assert.equal(packageVolume(1,sizes[1],partial,down,true,false,true),44360302);
  assert.equal(packageVolume(1,sizes[1],partial,down,false,false,true),43742830);
  assert.equal(packageVolume(1,sizes[1],partial,{...resumed,phase:"import"},true,false,true),44360302);
  assert.equal(packageVolume(1,sizes[1],partial,resumed,true,true,false),0);
});
test("le volume d’un paquet ne reprend jamais le cumul de plusieurs transferts",()=>{
  assert.equal(packageVolume(1,sizes[1],sizes,down,true,false,true),44360302);
  assert.equal(packageVolume(2,sizes[2],sizes,down,true,false,true),null);
  assert.equal(packageVolume(0,sizes[0],sizes,down,true,false,true),0);
});
