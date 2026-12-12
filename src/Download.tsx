import { ensureEngines } from "./EngineSetup";
import { sourceLabel } from "./model";
import { t as tr } from "./i18n";
import { useEffect, useRef, useState } from "react";
import {
  ArrowDownToLine,
  ArrowRight,
  ClipboardPaste,
  Link2,
  ListVideo,
  CornerDownLeft,
  AudioLines,
  Film,
  ChevronDown,
  FolderOpen,
  Search,
  X,
  Clock3,
  LoaderCircle,
  FileVideo2,
} from "lucide-react";
import { Busy, Empty, Problem, Thumb } from "./components";
import { errorText, request } from "./ipc";
import { parseLines, shortPath, stateLabels } from "./model";
import { MediaCard, type OutputOptions } from "./MediaCard";
import type { Media, Page, Snapshot } from "./types";

type AnalysisRow = {
  key: string;
  url: string;
  media?: Media;
  error?: string;
  busy?: boolean;
};
interface Props {
  data: Snapshot | null;
  unavailable: boolean;
  notify: (message: string) => void;
  navigate: (page: Page) => void;
  refresh: () => Promise<void>;
}
function Hero() {
  return (
    <header className="hero">
      <div className="hero-copy">
        <div className="kicker">
          <span />{tr("Télécharger")}</div>
        <h1>{tr("Du lien au")}{" "}<em>{tr("fichier.")}</em>
        </h1>
        <p>{tr("Téléchargez vos vidéos et vos pistes audio sur ce PC.")}</p>
      </div>
      <div className="poster" aria-hidden="true">
        <div className="poster-grid" />
        <div className="frame frame-back" />
        <div className="frame frame-mid" />
        <div className="frame frame-front">
          <i />
        </div>
        <div className="registration top" />
        <div className="registration bottom" />
      </div>
    </header>
  );
}
export function Download({
  data,
  unavailable,
  notify,
  navigate,
  refresh,
}: Props) {
  const [input, setInput] = useState("");
  const [rows, setRows] = useState<AnalysisRow[]>([]);
  const [analyzing, setAnalyzing] = useState(false);
  const [drag, setDrag] = useState(false);
  const [error, setError] = useState("");
  const [folder, setFolder] = useState("");
  const [editing, setEditing] = useState(false);
  const [kind, setKind] = useState<"video" | "audio">("video");
  const area = useRef<HTMLTextAreaElement>(null);
  const analysis = useRef<{ input: string; stopped: boolean; tokens: Set<string> } | null>(null);
  const destination =
    folder || data?.settings.destination || data?.defaultDir || "";
  const single = rows.length === 1 && rows[0].url === input.trim() && rows[0].media && !rows[0].media.entries;
  const compact = !!single && !analyzing && !editing;
  const resultTitle = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (compact && resultTitle.current?.getClientRects().length && document.activeElement === document.body) {
      resultTitle.current.focus({preventScroll:true});
      window.scrollTo(0, 0);
    }
  }, [compact]);
  function editLink(clear: boolean) {
    setEditing(true);
    if (clear) { setRows([]); setInput(""); setError(""); }
    requestAnimationFrame(() => area.current?.focus());
  }
  const options: OutputOptions = {
    kind,
    profile: data?.settings.videoProfile || "compatible",
    audio: data?.settings.audioFormat || "mp3",
    destination,
  };
  async function paste() {
    try {
      const text = await request("pasteText");
      if (text.trim()) {
        setInput((s) => [s.trim(), text.trim()].filter(Boolean).join("\n"));
        setError("");
      } else setError("Le presse-papiers ne contient aucun lien.");
    } catch {
      setError(
        "Cliquez dans le champ et utilisez Ctrl + V pour coller votre lien.",
      );
    }
    area.current?.focus();
  }
  async function analyze() {
    if (!data || (analysis.current && analysis.current.input === input)) return;
    const urls = parseLines(input);
    if (!urls.length) {
      setError("Saisissez au moins un lien à analyser.");
      area.current?.focus();
      return;
    }
    setError("");
    if (!await ensureEngines()) return;
    const previous = analysis.current;
    if (previous) {
      previous.stopped = true;
      for (const token of previous.tokens) void request("cancelAnalysis", { token }).catch(() => {});
    }
    const attempt = { input, stopped: false, tokens: new Set<string>() };
    setEditing(false);
    analysis.current = attempt;
    setAnalyzing(true);
    const batch = urls.map((url) => ({
      key: crypto.randomUUID(),
      url,
      busy: true,
    }));
    setRows(batch);
    let next = 0;
    const run = async () => {
      while (next < batch.length && !attempt.stopped) {
        const row = batch[next++];
        const token = row.key;
        attempt.tokens.add(token);
        const replace = (state: Partial<AnalysisRow>) =>
          setRows((prev) =>
            prev.map((item) =>
              item.key === row.key ? { ...item, ...state, busy: false } : item,
            ),
          );
        try {
          const media = await request("analyze", {
            url: row.url,
            page: 1,
            token,
          });
          if (!attempt.stopped) replace({ media });
        } catch (e) {
          if (!attempt.stopped) replace({ error: errorText(e) });
        } finally {
          attempt.tokens.delete(token);
        }
      }
    };
    try {
      await Promise.all([run(), run()]);
    } finally {
      if (analysis.current !== attempt) return;
      if (attempt.stopped)
        setRows((prev) =>
          prev.map((r) =>
            r.busy ? { ...r, busy: false, error: "Analyse annulée." } : r,
          ),
        );
      setAnalyzing(false);
      analysis.current = null;
    }
  }
  async function cancel() {
    const attempt = analysis.current;
    if (!attempt) return;
    attempt.stopped = true;
    const results = await Promise.allSettled(
      [...attempt.tokens].map((token) => request("cancelAnalysis", { token })),
    );
    const failed = results.find((r) => r.status === "rejected");
    if (failed?.status === "rejected" && analysis.current === attempt) setError(errorText(failed.reason));
  }
  const recent = [...(data?.tasks || [])]
    .sort((a, b) => b.position - a.position)
    .slice(0, 3);
  return (
    <>
      {compact ? <header className="result-link">
        <h1 ref={resultTitle} tabIndex={-1}>{tr("Résultats de l’analyse")}</h1>
        <div className="link-summary">
          <Link2 size={17} aria-hidden="true" />
          <span dir="auto">{shortLink(rows[0].url)}</span>
          <button className="text-button" onClick={() => editLink(false)}>{tr("Modifier")}</button>
          <button className="secondary" onClick={() => editLink(true)}>{tr("Nouveau lien")}</button>
        </div>
      </header> : <Hero />}
      <section
        hidden={compact}
        className={"panel source-panel" + (drag ? " dragging" : "")}
        onDragOver={(e) => {
          if (
            e.dataTransfer.types.some(
              (t) => t === "text/plain" || t === "text/uri-list",
            )
          ) {
            e.preventDefault();
            setDrag(true);
          }
        }}
        onDragLeave={(e) => {
          if (!e.currentTarget.contains(e.relatedTarget as Node | null))
            setDrag(false);
        }}
        onDrop={(e) => {
          e.preventDefault();
          setDrag(false);
          const text =
            e.dataTransfer
              .getData("text/uri-list")
              .split(/\r?\n/)
              .filter((s) => !s.startsWith("#"))
              .join("\n") || e.dataTransfer.getData("text/plain");
          if (text.trim()) {
            setInput((s) => [s.trim(), text.trim()].filter(Boolean).join("\n"));
            area.current?.focus();
          }
        }}
      >
        <div className="section-lead">
          <div className="lead-icon">
            <Link2 size={20} />
          </div>
          <div>
            <h2>{tr("Liens à analyser")}</h2>
            <p>{tr("Collez un ou plusieurs liens, un par ligne.")}</p>
          </div>
        </div>
        <div className="input-wrap">
          <textarea
            ref={area}
            aria-label={tr("Liens à analyser")}
            value={input}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={(e) => {
              if ((e.ctrlKey || e.metaKey) && e.key === "Enter") {
                e.preventDefault();
                void analyze();
              }
            }}
            placeholder="https://…"
            spellCheck={false}
            rows={2}
          />
          <button
            className="paste"
            onClick={paste}
            title={tr("Coller les liens du presse-papiers")}
          >
            <ClipboardPaste size={15} />{tr("Coller")}</button>
        </div>
        {error && <Problem>{error}</Problem>}
        <div className="source-bottom">
          <div className="presets">
            <div className="inline-select">
              {kind === "video" ? <Film size={15} /> : <AudioLines size={15} />}
              <select
                value={kind}
                aria-label={tr("Type de sortie par défaut")}
                onChange={(e) => setKind(e.target.value as typeof kind)}
              >
                <option value="video">{tr("Vidéo")}</option>
                <option value="audio">{tr("Audio")}</option>
              </select>
              <ChevronDown size={12} />
            </div>
            <button
              className="destination"
              title={destination || tr("Dossier de destination")}
              disabled={!data || analyzing}
              onClick={async () => {
                try {
                  const d = await request("chooseDir");
                  if (d) setFolder(d);
                } catch (e) {
                  setError(errorText(e));
                }
              }}
            >
              <FolderOpen size={16} />
              <span>{shortPath(destination) || tr("Destination")}</span>
            </button>
          </div>
          {analyzing && analysis.current?.input === input ? (
            <button className="secondary" onClick={cancel}>
              <X size={16} />{tr("Annuler l’analyse")}</button>
          ) : (
            <button
              className="primary analyze"
              onClick={analyze}
              disabled={!data}
              title={tr("Analyser (Ctrl + Entrée)")}
            >
              <Search size={17} />{tr("Analyser")}<kbd>
                Ctrl <CornerDownLeft size={10} />
              </kbd>
            </button>
          )}
        </div>
      </section>
      {rows.length > 0 && (
        <section className="section">
          {!compact && <div className="section-title">
            <h2>{tr("Résultats de l’analyse")}{" "}
              <span className="count">{rows.length}</span>
            </h2>
            {!analyzing && (
              <button className="text-button" onClick={() => setRows([])}>{tr("Effacer les résultats")}</button>
            )}
          </div>}
          <div className="stack">
            {rows.map((row, index) =>
              row.media ? (
                <MediaCard
                  key={row.key}
                  media={row.media}
                  options={options}
                  notify={notify}
                  refresh={refresh}
                />
              ) : (
                <div className="panel result-status" key={row.key}>
                  {row.busy ? (
                    <Busy>{tr("Analyse en cours…")}</Busy>
                  ) : (
                    <Problem>{row.error}</Problem>
                  )}
                  <small className="break-all">{shortLink(row.url) || tr("Lien {n}", {n: index + 1})}</small>
                </div>
              ),
            )}
          </div>
        </section>
      )}
      <section className="section">
        <div className="section-title">
          <h2>{tr("Activité récente")}</h2>
          <button className="text-button" onClick={() => navigate("queue")}>{tr("Voir la file")}{" "}<ArrowRight size={15} />
          </button>
        </div>
        <div className="panel">
          {!data ? (
            unavailable ? (
              <Empty
                title={tr("Activité indisponible")}
                body={tr("La file locale n’a pas pu être ouverte.")}
              />
            ) : (
              <Busy>{tr("Lecture de la file locale…")}</Busy>
            )
          ) : recent.length ? (
            recent.map((t) => (
              <div className="recent-row" key={t.id}>
                <Thumb url={t.spec.media.thumbnail} kind={t.spec.kind} itemId={t.state === "done" ? t.id : undefined} taskId={t.id} file={t.path} />
                <div className="grow clip">
                  <strong>{t.spec.media.title}</strong>
                  <small>
                    {sourceLabel(t.spec.media)} · {t.spec.format.toUpperCase()}
                  </small>
                </div>
                <span className={"state " + t.state}>
                  {t.state === "done" ? (
                    <FileVideo2 size={14} />
                  ) : t.state === "downloading" ? (
                    <ArrowDownToLine size={14} />
                  ) : t.state === "processing" || t.state === "analyzing" ? (
                    <LoaderCircle size={14} />
                  ) : (
                    <Clock3 size={14} />
                  )}{" "}
                  {tr(stateLabels[t.state])}
                </span>
              </div>
            ))
          ) : (
            <Empty
              icon={<ListVideo />}
              title={tr("Aucun téléchargement pour le moment")}
              body={tr("Vos téléchargements apparaîtront ici au fil de votre activité.")}
            />
          )}
        </div>
      </section>
    </>
  );
}
function shortLink(raw: string) {
  try {
    const url = new URL(raw);
    if (!["http:", "https:"].includes(url.protocol)) return "";
    if (["localhost", "127.0.0.1", "[::1]"].includes(url.hostname)) return tr("Source locale");
    return url.hostname + (url.pathname === "/" ? "" : url.pathname);
  } catch { return ""; }
}
