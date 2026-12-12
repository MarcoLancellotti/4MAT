import { sourceKey, sourceLabel } from "./model";
import { useEffect, useId, useMemo, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import {
  ArrowDownToLine,
  ArrowUpRight,
  FolderOpen,
  Grid2X2,
  LibraryBig,
  List,
  Play,
  Search,
  Trash2,
  FileSearch,
  FolderMinus,
  AppWindow,
  FileVideo2,
  Ellipsis,
} from "lucide-react";
import { Empty, IconButton, Modal, Problem, Thumb } from "./components";
import { errorText, request } from "./ipc";
import { t as tr, locale, savedFiles } from "./i18n";
import { bytes, duration } from "./model";
import type { Item, LibraryOp, Page } from "./types";

function MoreActions({ item, busy, act }: {
  item: Item; busy: boolean; act: (item: Item, op: LibraryOp) => void;
}) {
  const id = useId();
  const panel = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  function choose(op: LibraryOp) {
    panel.current?.hidePopover();
    button.current?.focus();
    act(item, op);
  }
  return <>
    <button className="icon-button" type="button" ref={button} disabled={busy}
      popoverTarget={id} aria-controls={id} aria-expanded={open} aria-label={tr("Autres actions")} title={tr("Autres actions")}>
      <Ellipsis size={18} />
    </button>
    <div className="library-popover" popover="auto" id={id} ref={panel} role="group" aria-label={tr("Autres actions")}
      onToggle={event => {
        const shown = event.nativeEvent.newState === "open";
        setOpen(shown);
        const menu = panel.current;
        if (!menu || !shown || !button.current) return;
        const target = button.current.getBoundingClientRect();
        menu.style.left = Math.max(8, Math.min(window.innerWidth - menu.offsetWidth - 8, target.right - menu.offsetWidth)) + "px";
        menu.style.top = (target.bottom + menu.offsetHeight + 8 < window.innerHeight
          ? target.bottom + 5 : Math.max(8, target.top - menu.offsetHeight - 5)) + "px";
        menu.querySelector("button")?.focus();
      }}>
      {!item.missing && <button onClick={() => choose("open")}><AppWindow />{tr("Ouvrir avec le lecteur système")}</button>}
      {!item.missing && <button onClick={() => choose("relocate")}><FileSearch />{tr("Relocaliser le fichier")}</button>}
      <button onClick={() => choose("source")}><ArrowUpRight />{tr("Voir la source")}</button>
      <small dir="auto">{item.path}</small>
      <button onClick={() => choose("remove")}><FolderMinus />{tr("Retirer de la bibliothèque")}</button>
      {!item.missing && <button className="delete-media" onClick={() => choose("delete")}><Trash2 />{tr("Supprimer le fichier du disque")}</button>}
    </div>
  </>;
}

export function Library({
  items,
  refresh,
  navigate,
}: {
  items: Item[];
  refresh: () => Promise<void>;
  navigate: (p: Page) => void;
}) {
  const [query, setQuery] = useState("");
  const [kind, setKind] = useState("");
  const [format, setFormat] = useState("");
  const [source, setSource] = useState("");
  const [sort, setSort] = useState("date");
  const [grid, setGrid] = useState(false);
  const [visible, setVisible] = useState(60);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState<{
    item: Item;
    op: "remove" | "delete";
  } | null>(null);
  const [preview, setPreview] = useState<{ item: Item; src: string; token: string } | null>(
    null,
  );
  const [playError, setPlayError] = useState(false);
  useEffect(() => {
    if (preview) return () => { void request("closePreview", { token: preview.token }).catch(() => {}); };
  }, [preview]);
  const language = locale();
  const rows = useMemo(() => {
    const needle = query.trim().toLocaleLowerCase(language);
    const filtered = items.filter(
      (i) =>
        (!kind || i.kind === kind) &&
        (!source || sourceKey(i) === source) &&
        (!format || i.format === format) &&
        (i.title + " " + sourceLabel(i)).toLocaleLowerCase(language).includes(needle),
    );
    return filtered.sort((a, b) =>
      sort === "title"
        ? a.title.localeCompare(b.title, language)
        : sort === "size"
          ? b.size - a.size
          : sort === "duration"
            ? (b.duration || 0) - (a.duration || 0)
            : b.date.localeCompare(a.date),
    );
  }, [items, query, kind, source, format, sort, language]);
  async function act(item: Item, op: LibraryOp, confirmed = false) {
    if ((op === "remove" || op === "delete") && !confirmed) {
      setConfirm({ item, op });
      return;
    }
    setBusy(true);
    setConfirm(null);
    setError("");
    try {
      const result = await request("library", {
        id: item.id,
        op,
        confirmed: op === "delete" && confirmed,
      });
      if (op === "preview" && result) {
        setPreview({ item, src: convertFileSrc(result, "fourmat-media"), token: result });
        setPlayError(false);
      }
      await refresh();
    } catch (e) {
      setError(errorText(e));
      await refresh();
    } finally {
      setBusy(false);
    }
  }
  return (
    <>
      <header className="page-head">
        <div className="kicker">
          <span />{tr("Fichiers locaux")}</div>
        <h1>{tr("Bibliothèque")}</h1>
        <p>
          {savedFiles(items.length)}
        </p>
      </header>
      {error && <Problem>{error}</Problem>}
      {items.length > 0 ? (
        <>
          <div className="library-tools">
            <div className="searchbox">
              <Search size={17} />
              <input
                aria-label={tr("Rechercher par titre ou source")}
                placeholder={tr("Rechercher un titre, une source…")}
                value={query}
                onChange={(e) => setQuery(e.target.value)}
              />
            </div>
            <div className="view-switch">
              <IconButton
                icon={<List />}
                label={tr("Vue liste")}
                active={!grid}
                onClick={() => setGrid(false)}
              />
              <IconButton
                icon={<Grid2X2 />}
                label={tr("Vue grille")}
                active={grid}
                onClick={() => setGrid(true)}
              />
            </div>
          </div>
          <div className="filters">
            <select
              aria-label={tr("Type de média")}
              value={kind}
              onChange={(e) => setKind(e.target.value)}
            >
              <option value="">{tr("Tous les types")}</option>
              <option value="video">{tr("Vidéo")}</option>
              <option value="audio">{tr("Audio")}</option>
            </select>
            <select
              aria-label={tr("Format")}
              value={format}
              onChange={(e) => setFormat(e.target.value)}
            >
              <option value="">{tr("Tous les formats")}</option>
              {[...new Set(items.map((i) => i.format))].sort().map((f) => (
                <option key={f} value={f}>
                  {f.toUpperCase()}
                </option>
              ))}
            </select>
            <select
              aria-label={tr("Source")}
              value={source}
              onChange={(e) => setSource(e.target.value)}
            >
              <option value="">{tr("Toutes les sources")}</option>
              {[...new Map(items.map(item => [sourceKey(item),sourceLabel(item)]))].sort((a,b)=>a[1].localeCompare(b[1], language)).map(([key,label]) => (
                <option key={key} value={key}>{label}</option>
              ))}
            </select>
            <select
              aria-label={tr("Trier par")}
              value={sort}
              onChange={(e) => setSort(e.target.value)}
            >
              <option value="date">{tr("Plus récents")}</option>
              <option value="title">{tr("Titre (A–Z)")}</option>
              <option value="duration">{tr("Durée décroissante")}</option>
              <option value="size">{tr("Taille décroissante")}</option>
            </select>
          </div>
          {!rows.length ? (
            <div className="panel">
              <Empty
                icon={<FileSearch />}
                title={tr("Aucun résultat")}
                body={tr("Essayez un autre titre ou ajustez les filtres.")}
              />
            </div>
          ) : (
            <div className={grid ? "library-grid" : "panel library-list"}>
              {rows.slice(0, visible).map((item) => (
                <article
                  className={grid ? "panel lib-item" : "lib-item"}
                  key={item.id}
                >
                  <Thumb url={item.thumbnail} kind={item.kind} itemId={item.id} file={item.path} />
                  <div className="lib-info clip">
                    <h3>{item.title}</h3>
                    <div className="meta">
                      {sourceLabel(item)} · {item.format.toUpperCase()} ·{" "}
                      {bytes(item.size)}
                      {item.height ? " · " + item.height + "p" : ""}
                      {item.duration != null
                        ? " · " + duration(item.duration)
                        : ""}
                    </div>
                    <small>
                      {new Date(item.date).toLocaleDateString(language)}
                    </small>
                    {item.missing && (
                      <span className="missing">{" "}{tr("· Fichier introuvable")}</span>
                    )}
                  </div>
                  <div className="row-actions">
                    {item.missing ? (
                      <IconButton
                        icon={<FileSearch />}
                        label={tr("Relocaliser le fichier")}
                        disabled={busy}
                        onClick={() => act(item, "relocate")}
                      />
                    ) : (
                      <>
                        <button className="secondary library-play" aria-label={tr("Lire un aperçu")} disabled={busy}
                          onClick={() => act(item, "preview")}><Play size={15} />{tr("Lire")}</button>
                        <IconButton
                          icon={<FolderOpen />}
                          label={tr("Afficher dans le dossier")}
                          disabled={busy}
                          onClick={() => act(item, "folder")}
                        />
                      </>
                    )}
                    <MoreActions item={item} busy={busy} act={act} />
                  </div>
                </article>
              ))}
            </div>
          )}
          {rows.length > visible && <button className="secondary more-results" onClick={() => setVisible(visible + 60)}>
            {tr("Charger la suite")} ({visible} / {rows.length})
          </button>}
        </>
      ) : (
        <div className="panel">
          <Empty
            icon={<LibraryBig />}
            title={tr("Votre bibliothèque est vide")}
            body={tr("Vous retrouverez ici les fichiers vérifiés après chaque téléchargement.")}
          >
            <button className="secondary" onClick={() => navigate("download")}>
              <ArrowDownToLine size={15} />{tr("Télécharger")}</button>
          </Empty>
        </div>
      )}
      {confirm && (
        <Modal
          title={
            confirm.op === "remove"
              ? tr("Retirer cette entrée ?")
              : tr("Supprimer le fichier du disque ?")
          }
          onClose={() => setConfirm(null)}
        >
          <h3>{confirm.item.title}</h3>
          <p>
            {confirm.op === "remove"
              ? tr("Le fichier restera sur votre PC.")
              : tr("Cette action supprime également le média de votre bibliothèque.")}
          </p>
          <small className="break-all">{confirm.item.path}</small>
          {confirm.op === "delete" && <small>{tr("Une restauration depuis la corbeille replace le média dans ce dossier avec un suffixe 4MAT.")}</small>}
          <div className="dialog-actions">
            <button className="secondary" onClick={() => setConfirm(null)}>{tr("Annuler")}</button>
            <button
              className={confirm.op === "delete" ? "danger" : "primary"}
              onClick={() => act(confirm.item, confirm.op, true)}
            >
              {confirm.op === "delete"
                ? tr("Supprimer le fichier")
                : tr("Retirer l’entrée")}
            </button>
          </div>
        </Modal>
      )}
      {preview && (
        <Modal title={preview.item.title} onClose={() => setPreview(null)}>
          {playError ? (
            <Problem>{tr("Le lecteur intégré ne peut pas lire ce format.")}</Problem>
          ) : preview.item.kind === "audio" ? (
            <audio
              controls
              autoPlay
              src={preview.src}
              onError={() => setPlayError(true)}
            />
          ) : (
            <video
              controls
              autoPlay
              src={preview.src}
              onError={() => setPlayError(true)}
            />
          )}
          <div className="dialog-actions">
            <button
              className="secondary"
              onClick={() => act(preview.item, "open")}
            >
              <FileVideo2 size={16} />{tr("Ouvrir avec le lecteur système")}</button>
          </div>
        </Modal>
      )}
    </>
  );
}
