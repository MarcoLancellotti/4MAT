// Interface uniquement. Les données de cette recette sont injectées par Playwright, hors du logiciel.
import { chromium } from "playwright-core";
import { createServer } from "node:http";
import { mkdir, readFile } from "node:fs/promises";
import path from "node:path";
import assert from "node:assert/strict";

const dist = path.resolve(process.env.FOURMAT_UI_DIST || "dist");
const version = JSON.parse(await readFile(new URL("../package.json", import.meta.url), "utf8")).version;
const screenshots = path.resolve(process.env.FOURMAT_UI_CAPTURES || `test-output/${version}/ui`);
await mkdir(screenshots, { recursive: true });
const mime = {
  ".html": "text/html",
  ".js": "text/javascript",
  ".css": "text/css",
  ".svg": "image/svg+xml",
  ".woff2": "font/woff2",
};
const server = createServer(async (req, res) => {
  const uri = new URL(req.url, "http://127.0.0.1").pathname;
  const file = path.resolve(
    dist,
    "." + (uri === "/" ? "/index.html" : decodeURIComponent(uri)),
  );
  if (!file.startsWith(dist + path.sep)) {
    res.writeHead(403).end();
    return;
  }
  try {
    const body = await readFile(file);
    res
      .writeHead(200, {
        "Content-Type": mime[path.extname(file)] || "application/octet-stream",
      })
      .end(body);
  } catch {
    res.writeHead(404).end();
  }
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const address = "http://127.0.0.1:" + server.address().port;
let browser;
try {
  browser = await chromium.launch({ channel: "msedge", headless: true });
  const context = await browser.newContext({
    viewport: { width: 1180, height: 780 },
    colorScheme: "dark",
    reducedMotion: "reduce",
  });
  context.setDefaultTimeout(6500);
  let page = await context.newPage();
  const failures = [];
  page.on("pageerror", (e) => {failures.push(e.message); console.error(e.message);});
  const installBridge = () => {
    const snapshot = {
      tasks: [],
      library: [],
      defaultDir: "C:\\Tests\\4MAT",
      settings: {
        destination: "C:\\Tests\\4MAT",
        theme: "system",
        naming: "{titre}",
        concurrency: 2,
        processing: 1,
        rateLimit: 0,
        closeBehavior: "ask",
        audioFormat: "mp3",
        videoProfile: "compatible",
      },
    };
    const media = {
      id: "test-1",
      url: "https://example.test/clip.mp4",
      source: "Fixture locale",
      title: "Vidéo de recette",
      duration: 17,
      formats: [
        {
          id: "direct",
          audioTrack:"direct:1",
          audioLabel:"Version principale",
          audioBitrate:192,
          language:"fr",
          height: 480,
          fps: 24,
          vcodec: "h264",
          acodec: "aac",
          ext: "mp4",
          size: 2059008,
        },
        {id:"direct",audioTrack:"direct:2",audioLabel:"Commentaire",height:480,fps:24,vcodec:"h264",acodec:"aac",ext:"mp4",language:"fr",audioBitrate:96},
      ],
    };
    window.isTauri = true;
    window.addLibraryFixture = () => {
      snapshot.library.push({
        ...media, path:"C:\\Tests\\4MAT\\Vidéo de recette.mp4",size:2059008,height:480,
        format:"mp4",kind:"video",missing:true,date:"2026-12-06T09:00:00Z",
      });
      window.dispatchEvent(new Event("focus"));
    };
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      invoke: async (method, args) => {
        if (method.startsWith("plugin:event|")) return 1;
        const { action, payload } = args;
        switch (action) {
          case "outputPreview": {
            const video = payload.spec.kind === "video";
            return {width:video ? 854 : null,height:video ? 480 : null,size:2059008,estimated:false,conversion:!video};
          }
          case "namingPreview": return payload.naming.replaceAll("{titre}", payload.media.title) + ".mp4";
          case "thumbnail": return null;
          case "engineSetupStatus":
            if(window.failRead) throw "status";
            return structuredClone(window.kit || {ready:true});
          case "engineSetupInstall":
          case "engineSetupImport":
            window.acquisition=action;
            return new Promise((ok,fail)=>{window.cancelKit=()=>fail("cancel");window.finishKit=()=>{window.kit.ready=true;ok()}});
          case "engineSetupCancel": window.cancelKit();return;
          case "readLog": return ["Journal de test local"];
          case "exportLog": window.exported=true;return;
          case "appUpdateEnabled": return false;
          case "taskbar":
          case "cancelAnalysis":
            return null;
          case "pasteText": return "https://example.test/clip.mp4";
          case "snapshot":
            return structuredClone(snapshot);
          case "analyze":
            if (!payload.url.startsWith("https:"))
              throw Error("Lien HTTP ou HTTPS attendu.");
            if (payload.url.endsWith("/attente")) await new Promise(resolve => {window.releaseAnalysis = resolve;});
            if (payload.url.endsWith("/remplacement")) return {...media,title:"Nouvelle analyse"};
            if (payload.url.endsWith("/playlist")) return {
              ...media,id:"collection",url:payload.url,title:"Collection de recette",formats:[],
              count:3,page:payload.page,hasMore:payload.page === 1,
              entries: (payload.page === 1 ? [1,2] : [3]).map(index => ({
                id:String(index),index,title:"Entrée " + index,url:"https://example.test/entree/" + index,
              })),
            };
            if (payload.url.endsWith("/entree/2") && !window.recoveredPlaylist) throw Error("Contenu privé.");
            if (payload.url.includes("/entree/")) return {...media, url:payload.url,id:payload.url,title:"Élément " + payload.url.at(-1)};
            return media;
          case "enqueue":
            window.lastSpec = structuredClone(payload.spec);
            (window.enqueues ??= []).push(payload.spec.media.id);
            snapshot.tasks.push({
              id: "test-task-" + snapshot.tasks.length,
              state: "waiting",
              spec: payload.spec,
              position: snapshot.tasks.length + 1,
              bytes: 0,
            });
            return { skipped: false };
          case "control":
            snapshot.tasks[0].state =
              payload.op === "pause" ? "paused" : "waiting";
            return null;
          case "settings":
            snapshot.settings = structuredClone(payload.settings);
            return null;
          case "interfaceLanguage":
            snapshot.settings.interfaceLanguage = payload.language;
            return null;
          case "diagnostics":
            if(window.failDiag)throw "Diagnostic indisponible";
            return {
              components: [
                {
                  name: "yt-dlp (fixture)",
                  version: "Recette visuelle",
                  ok: true,
                },
              ],
              log: ["Données de test Playwright."],
            };
          default:
            (window.unexpectedActions ??= []).push(action);
            throw Error("Action non définie dans le test UI : " + action);
        }
      },
    };
  };
  await context.addInitScript(installBridge);
  const setup=await context.newPage();
  setup.on("pageerror", e=>failures.push(e.message));
  await setup.setViewportSize({width:540,height:620});
  await setup.goto(address);
  await setup.locator("textarea").first().fill("https://example.test/clip.mp4");
  const openKit=()=>setup.locator(".analyze").first().click();
  await setup.evaluate(()=>{window.failRead=true});
  await openKit();
  await setup.getByText(/Impossible de lire l’état/).waitFor();
  await setup.locator(".kit-actions button").click();
  await setup.evaluate(()=>{
    window.failRead=false;
    const sizes=[23634477,44360302,119467219];
    window.kit={ready:false,repair:false,missing:sizes,remaining:187461998,
      packages:sizes.map((bytes,i)=>({name:["yt-dlp","Deno","FFmpeg + ffprobe"][i],version:"1",origin:"Supplier",filename:"f"+i,bytes})),
      progress:{phase:"prepare",index:1,received:0,offset:0,transferred:0}};
  });
  await openKit();
  await setup.getByText(/178,8/).waitFor();
  await setup.locator(".kit-later").click();
  await setup.evaluate(()=>Object.assign(window.kit,{repair:true,missing:[0,43742830,0],remaining:43742830}));
  await openKit();
  await setup.getByRole("dialog",{name:"Réparer les outils"}).waitFor();
  await setup.locator(".kit-confirm").click();
  const progress=setup.locator(".kit-status progress");
  await progress.waitFor();
  const row=async(i,text)=>assert.equal((await setup.locator(".kit-row > span").nth(i).innerText()).replace(/\s/g," "),text);
  const step=async(phase,offset,received,transferred,max)=>{
    await setup.evaluate(p=>{window.kit.progress={index:1,...p}},{phase,offset,received,transferred});
    await setup.waitForFunction(({max,value})=>{
      const bar=document.querySelector(".kit-status progress");
      return bar && (max ? bar.max===max && bar.value===value : !bar.hasAttribute("value"));
    },{max,value:phase==="import"?received:transferred});
  };
  await step("download",617472,1000000,382528,43742830);
  await row(1,"41,7 Mio");
  await setup.evaluate(()=>{window.kit.missing=[]});
  await step("download",0,2000000,2000000,44360302);
  await row(1,"42,3 Mio");
  await step("verify",0,44360302,44360302,null);
  await row(1,"—");
  await setup.evaluate(()=>{window.kit.missing=[0,43742830,0];window.failRead=true});
  await setup.getByText(/Impossible de lire l’état/).waitFor();
  await setup.evaluate(()=>{window.failRead=false});
  await setup.locator(".kit-later").click();
  await setup.getByText(/Installation annulée/).waitFor();
  await row(1,"41,7 Mio");
  assert.equal(await progress.count(),0);
  await setup.locator(".kit-actions .kit-link").click();
  await setup.locator(".kit-confirm").click();
  await setup.waitForFunction(()=>window.acquisition==="engineSetupImport");
  await step("import",0,3000000,0,44360302);
  await row(1,"42,3 Mio");
  await setup.locator(".kit-later").click();
  await setup.getByText(/Installation annulée/).waitFor();
  await row(1,"41,7 Mio");
  await setup.locator(".kit-later").click();
  await setup.evaluate(()=>Object.assign(window.kit,{missing:[0,0,0],remaining:0}));
  await openKit();
  await setup.getByText(/Aucun téléchargement nécessaire/).waitFor();
  await setup.locator(".kit-later").click();
  await setup.evaluate(()=>Object.assign(window.kit,{missing:[23634477,43742830,119467219],remaining:186844526}));
  await openKit();
  await setup.locator(".kit-confirm").click();
  await step("download",617472,1000000,24017005,186844526);
  await row(0,"Vérifié");await row(1,"41,7 Mio");await row(2,"—");
  await setup.evaluate(()=>window.finishKit());
  await setup.locator(".kit-status strong").waitFor();
  for(let i=0;i<3;i++)await row(i,"Vérifié");
  assert.equal(await progress.count(),0);
  await setup.locator(".kit").waitFor({state:"detached"});
  await setup.getByRole("navigation").getByTitle("Réglages").click();
  await setup.getByText("Journal local",{exact:true}).click();
  await setup.getByText("Journal de test local").waitFor();
  await setup.evaluate(()=>{window.kit.ready=true;window.failDiag=true;window.acquisition=null});
  await setup.getByRole("button",{name:"Vérifier",exact:true}).first().click();
  await setup.getByText("Diagnostic indisponible").waitFor();
  await setup.getByText("Exporter le journal",{exact:true}).click();
  await setup.waitForFunction(()=>window.exported);
  assert.equal(await setup.evaluate(()=>window.acquisition),null);
  assert.deepEqual(await setup.evaluate(()=>window.unexpectedActions??[]),[]);
  await setup.close();
  console.log("Préparation, réparation, 206, 200, import, erreur, annulation et journal vérifiés.");
  await page.goto(address);
  const nav = page.getByRole("navigation");
  const waitInitial = () =>
    page.getByText("Aucun téléchargement pour le moment").waitFor();
  await waitInitial();
  await page.evaluate(() => document.fonts.ready);
  const shot = (name) =>
    page.screenshot({ path: path.join(screenshots, name + ".png") });
  const checkWidth = async (name) =>
    assert.ok(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= window.innerWidth + 1,
      ),
      name + " déborde horizontalement",
    );
  const contrast = async (theme) => {
    const scores = await page.evaluate(() => {
      function light(css) {
        const [r,g,b] = css.match(/[\d.]+/g).slice(0,3).map(v => {
          const unit = Number(v)/255;
          return unit <= .04045 ? unit/12.92 : ((unit+.055)/1.055)**2.4;
        });
        return r*.2126 + g*.7152 + b*.0722;
      }
      const pairs = [
        ["Texte principal", ".section-lead h2", ".source-panel"],
        ["Texte secondaire", ".section-lead p", ".source-panel"],
        ["Lien actif", ".nav-link.current", ".nav-link.current"],
        ["Action principale", ".analyze", ".analyze"],
      ];
      return Object.fromEntries(pairs.map(([name,fg,bg]) => {
        const a = light(getComputedStyle(document.querySelector(fg)).color);
        const b = light(getComputedStyle(document.querySelector(bg)).backgroundColor);
        return [name,Number(((Math.max(a,b)+.05)/(Math.min(a,b)+.05)).toFixed(2))];
      }));
    });
    console.log("Contrastes mesurés · " + theme, JSON.stringify(scores));
    for (const [label,ratio] of Object.entries(scores)) assert.ok(ratio >= 4.5,label);
  };
  await contrast("sombre");
  await shot("telecharger-sombre");
  await page.getByRole("button",{name:"Coller",exact:true}).click();
  assert.equal(await page.getByRole("textbox",{name:"Liens à analyser"}).inputValue(),"https://example.test/clip.mp4");
  await page
    .getByRole("textbox", { name: "Liens à analyser" })
    .fill("invalide\nhttps://example.test/clip.mp4");
  await page.keyboard.press("Control+Enter");
  await page.getByRole("heading", { name: "Vidéo de recette" }).waitFor();
  await page
    .getByRole("alert")
    .getByText("Lien HTTP ou HTTPS attendu.")
    .waitFor();
  await page
    .getByRole("article")
    .getByRole("button", { name: "Télécharger en MP4", exact: true })
    .click();
  await nav.getByTitle("File d’attente").click();
  await page.getByRole("heading",{name:"File d’attente",exact:true}).waitFor();
  assert.equal(await page.locator(".task-row").count(),1,await page.locator("body").innerText());
  await page
    .getByRole("button", { name: "Mettre en pause", exact: true })
    .click();
  await page.locator(".queue").getByText("En pause", { exact: true }).waitFor();
  await page.getByRole("button", {name:"Fermer le message"}).click();
  await shot("file-sombre-fixture");
  await nav.getByTitle("Bibliothèque").click();
  await page.getByText("Votre bibliothèque est vide").waitFor();
  await shot("bibliotheque-sombre");
  await page.evaluate(() => window.addLibraryFixture());
  await page.getByRole("button",{name:"Relocaliser le fichier"}).waitFor();
  const more = page.getByRole("button", {name:"Autres actions"});
  await more.focus(); await page.keyboard.press("Enter");
  await page.getByRole("button",{name:"Retirer de la bibliothèque"}).waitFor();
  await page.keyboard.press("Escape");
  assert.ok(!(await page.getByRole("button",{name:"Retirer de la bibliothèque"}).isVisible()));
  await page.getByRole("button",{name:"Vue grille"}).click();
  await shot("bibliotheque-grille-fixture");
  await page.getByRole("textbox",{name:"Rechercher par titre ou source"}).fill("autre titre");
  await page.getByRole("heading",{name:"Aucun résultat"}).waitFor();
  await nav.getByTitle("Réglages").click();
  await page.getByRole("button", { name: "Clair", exact: true }).click();
  await page.getByRole("button", { name: "Enregistrer", exact: true }).click();
  await page.getByRole("button", { name: "Vérifier", exact: true }).click();
  await page.getByText("Recette visuelle", { exact: true }).waitFor();
  await page.getByRole("button",{name:"Fermer le message"}).click();
  await page.evaluate(() => window.scrollTo(0, 0));
  await shot("reglages-clair");
  await nav.getByTitle("Télécharger").click();
  await page.getByRole("button", { name: "Effacer les résultats" }).click();
  await page.getByRole("textbox", { name: "Liens à analyser" }).fill("");
  await shot("telecharger-clair-fixture");
  await contrast("clair");
  await page.getByRole("textbox",{name:"Liens à analyser"}).fill("https://example.test/attente");
  await page.keyboard.press("Control+Enter");
  await page.getByRole("button",{name:"Annuler l’analyse"}).waitFor();
  await nav.getByTitle("Réglages").click();
  await page.getByLabel("Modèle de nommage").fill("{source}-{titre}");
  await page.evaluate(() => {window.dispatchEvent(new Event("focus"));window.releaseAnalysis();});
  assert.equal(await page.getByLabel("Modèle de nommage").inputValue(),"{source}-{titre}");
  await nav.getByTitle("Télécharger").click();
  await page.getByRole("heading",{name:"Vidéo de recette"}).waitFor();
  const result = page.getByRole("article");
  await page.getByRole("button",{name:"Modifier",exact:true}).waitFor();
  const quality = page.locator(".output-summary");
  await quality.getByText("854 × 480").waitFor();
  const frame = await page.evaluate(() => ({
    top: document.querySelector(".link-summary").getBoundingClientRect().top,
    bottom: document.querySelector(".media-foot .primary").getBoundingClientRect().bottom,
    viewport: window.innerHeight
  }));
  assert.ok(frame.top >= 0 && frame.bottom <= frame.viewport, JSON.stringify(frame));
  await page.getByRole("button",{name:"Modifier",exact:true}).click();
  assert.equal(await page.getByRole("textbox",{name:"Liens à analyser"}).inputValue(),"https://example.test/attente");
  await page.getByRole("textbox",{name:"Liens à analyser"}).fill("https://example.test/clip.mp4");
  await page.keyboard.press("Control+Enter");
  await page.getByRole("button", { name:"Nouveau lien" }).waitFor();
  await result.getByText("Options et détails des pistes").click();
  await result.getByLabel("Piste audio",{exact:true}).selectOption("direct:2");
  assert.match(await result.getByLabel("Piste audio",{exact:true}).inputValue(),/direct:2/);
  const commentary = await result.getByRole("option",{name:/Commentaire/}).textContent();
  assert.ok(commentary.includes("fr") && commentary.includes("aac") && commentary.includes("96 kbit/s") && commentary.includes("direct:2"));
  await result.getByRole("button",{name:"Audio",exact:true}).click();
  await result.getByLabel("Format audio",{exact:true}).selectOption("wav");
  assert.equal(await result.getByLabel("Profondeur PCM").inputValue(),"16");
  await result.getByLabel("Profondeur PCM").selectOption("24");
  await result.getByRole("button",{name:"Télécharger en WAV",exact:true}).click();
  const wav = await page.evaluate(() => window.lastSpec);
  assert.equal(wav.bitDepth,24);assert.equal(wav.audioTrack,"direct:2");assert.equal(wav.compression,undefined);
  await result.getByLabel("Format audio",{exact:true}).selectOption("flac");
  assert.equal(await result.getByLabel("Compression FLAC").inputValue(),"5");
  await result.getByLabel("Compression FLAC").selectOption("12");
  await result.screenshot({path:path.join(screenshots,"options-audio-commentaire-fixture.png")});
  await result.getByRole("button",{name:"Télécharger en FLAC",exact:true}).click();
  const flac = await page.evaluate(() => window.lastSpec);
  assert.equal(flac.compression,12);assert.equal(flac.audioTrack,"direct:2");assert.equal(flac.bitDepth,undefined);
  await page.getByRole("button", { name:"Nouveau lien" }).click();
  await page.getByRole("textbox", { name:"Liens à analyser" }).fill("https://example.test/playlist");
  await page.keyboard.press("Control+Enter");
  await page.getByRole("heading",{name:"Collection de recette"}).waitFor();
  assert.equal(await page.getByLabel("Piste audio",{exact:true}).count(),0);
  assert.ok(await page.getByRole("button",{name:"Télécharger la sélection (0)"}).isDisabled());
  await page.getByRole("button",{name:"Charger la suite"}).click();
  await page.getByLabel("3. Entrée 3").waitFor();
  await page.getByRole("button",{name:"Tout sélectionner",exact:true}).click();
  await page.getByRole("button",{name:"Télécharger la sélection (3)"}).click();
  await page.getByText("Ajouts : 2 · Doublons ignorés : 0").waitFor();
  await page.getByText("Entrée 2 — Contenu privé.").waitFor();
  const beforeRetry = await page.evaluate(() => {
    window.recoveredPlaylist = true;
    return window.enqueues.length;
  });
  await page.getByRole("button",{name:"Réessayer les échecs",exact:true}).click();
  await page.waitForFunction(count => window.enqueues.length === count + 1, beforeRetry);
  assert.equal(await page.evaluate(() => window.enqueues.at(-1)), "https://example.test/entree/2");
  await nav.getByTitle("File d’attente").click();
  await page.getByRole("heading",{name:"Élément 3"}).waitFor();
  const screens = [
    ["en", "Download", "Queue", "Library", "Settings"],
    ["nl", "Downloaden", "Wachtrij", "Bibliotheek", "Instellingen"],
    ["de", "Herunterladen", "Warteschlange", "Mediathek", "Einstellungen"],
    ["es", "Descargar", "Cola", "Biblioteca", "Ajustes"],
    ["it", "Scarica", "Coda", "Raccolta", "Impostazioni"],
    ["fr", "Télécharger", "File d’attente", "Bibliothèque", "Réglages"],
  ];
  await nav.getByTitle("Réglages").click();
  for (const [language, ...titles] of screens) {
    await page.locator("#interface-language").selectOption(language);
    await page.waitForFunction(lang => document.documentElement.lang === lang, language);
    for (const title of titles) {
      await nav.getByTitle(title, {exact:true}).click();
      await checkWidth(language + " · " + title);
    }
    if (language === "de" || language === "nl") await shot("reglages-" + language + "-fixture");
  }
  console.log("Langues vérifiées sur les quatre écrans", screens.map(row => row[0]).join(", "));
  await nav.getByTitle("Télécharger").click();
  const source = page.getByRole("textbox",{name:"Liens à analyser"});
  await source.fill("https://example.test/attente"); await source.press("Control+Enter");
  await page.getByRole("button",{name:"Annuler l’analyse"}).waitFor();
  await source.fill("https://example.test/remplacement"); await source.press("Control+Enter");
  await page.getByRole("heading",{name:"Nouvelle analyse"}).waitFor();
  await page.evaluate(() => window.releaseAnalysis());
  await page.waitForTimeout(100);
  assert.equal(await page.locator("article.media-card h3").allTextContents().then(x=>x.join(" ")), "Nouvelle analyse");
  assert.deepEqual(await page.evaluate(() => window.unexpectedActions ?? []), []);
  for (const scale of [1.25, 1.5, 2]) {
    const viewport = {
      width: Math.floor(1180 / scale),
      height: Math.floor(780 / scale),
    };
    const scaled = await browser.newContext({
      viewport,
      deviceScaleFactor: scale,
      colorScheme: "light",
      reducedMotion: "reduce",
    });
    await scaled.addInitScript(installBridge);
    page = await scaled.newPage();
    page.on("pageerror", (e) => failures.push(e.message));
    await page.goto(address);
    await waitInitial();
    await page.evaluate(() => document.fonts.ready);
    assert.deepEqual(
      await page.evaluate(() => [
        window.innerWidth,
        window.innerHeight,
        window.devicePixelRatio,
      ]),
      [viewport.width, viewport.height, scale],
    );
    console.log(
      "Échelle vérifiée",
      scale,
      "largeur logique",
      viewport.width,
      "px",
    );
    for (const name of [
      "File d’attente",
      "Bibliothèque",
      "Réglages",
      "Télécharger",
    ]) {
      await page.getByRole("navigation").getByTitle(name).click();
      await checkWidth(name + " à " + scale);
    }
    await shot("telecharger-clair-" + Math.round(100 * scale));
    const analyzeButton = await page.getByRole("button",{name:/^Analyser/}).boundingBox();
    assert.ok(analyzeButton.y + analyzeButton.height <= viewport.height, "Analyser doit rester visible au premier écran.");
    assert.deepEqual(await page.evaluate(() => window.unexpectedActions ?? []), []);
    if (scale !== 2) await scaled.close();
  }
  await page.setViewportSize({ width: 450, height: 360 });
  await checkWidth("fenêtre minimale");
  await page.getByRole("textbox", { name: "Liens à analyser" }).focus();
  await page.keyboard.press("Tab");
  assert.equal(
    await page.evaluate(() => document.activeElement?.textContent),
    "Coller",
  );
  assert.deepEqual(failures, []);
  console.log(
    "Recette visuelle réussie : thèmes, quatre écrans, échelles 125/150/200 %, lot mixte, sélection de collection, fichier manquant, file et clavier.",
    "Captures dans " + path.relative(process.cwd(), screenshots) + ".",
  );
} finally {
  await browser?.close();
  await new Promise((resolve) => server.close(resolve));
}
