import { ensureEngines } from "./EngineSetup";
import { Brand } from "./Brand";
import { version as appVersion } from "../package.json";
import { useLayoutEffect, useState } from "react";
import { ApplicationUpdate } from "./ApplicationUpdate";
import { NamingField } from "./NamingField";
import {
  ArrowDownToLine,
  Check,
  ChevronDown,
  Cpu,
  DownloadCloud,
  FileText,
  Globe,
  FolderOpen,
  HardDrive,
  History,
  Monitor,
  Moon,
  Palette,
  RefreshCw,
  Save,
  Sun,
  TriangleAlert,
} from "lucide-react";
import { Busy, Field, Problem } from "./components";
import { errorText, request } from "./ipc";
import { t as tr, languages, type LanguageChoice } from "./i18n";
import { isActiveState } from "./model";
import type {
  AudioFormat,
  Diagnostics,
  Settings,
  Snapshot,
  Theme,
} from "./types";

const themes = [
  { id: "system", name: "Système", icon: Monitor },
  { id: "dark", name: "Sombre", icon: Moon },
  { id: "light", name: "Clair", icon: Sun },
] as const;
export function Preferences({
  data,
  notify,
  refresh,
  previewTheme,
}: {
  data: Snapshot;
  notify: (message: string) => void;
  refresh: () => Promise<void>;
  previewTheme: (theme: Theme | null) => void;
}) {
  const [values, setValues] = useState<Settings>(data.settings);
  const [log, setLog] = useState<string[] | null>(null);
  const [logError, setLogError] = useState(false);
  async function readLog() {
    setLogError(false);
    setLog(null);
    try { setLog(await request("readLog")); }
    catch { setLogError(true); }
  }
  const [diag, setDiag] = useState<Diagnostics | null>(null);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [savingLanguage, setSavingLanguage] = useState(false);
  const dirty = JSON.stringify(values) !== JSON.stringify(data.settings);
  useLayoutEffect(() => {
    previewTheme(values.theme);
    return () => previewTheme(null);
  }, [values.theme, previewTheme]);
  function change<K extends keyof Settings>(key: K, value: Settings[K]) {
    setValues((old) => ({ ...old, [key]: value }));
  }
  async function save(e: React.FormEvent) {
    e.preventDefault();
    setBusy("Enregistrement…");
    setError("");
    try {
      await request("settings", { settings: values });
      await refresh();
      notify("Réglages enregistrés.");
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy("");
    }
  }
  async function maintenance(
    op: "diagnostics" | "update" | "rollback" | "exportLog",
  ) {
    setBusy(
      {
        diagnostics: "Vérification des composants…",
        update: "Vérification et mise à jour du moteur…",
        rollback: "Restauration du moteur…",
        exportLog: "Exportation du journal…",
      }[op],
    );
    setError("");
    try {
      if (op !== "exportLog" && !await ensureEngines()) return;
      if (op === "diagnostics") setDiag(await request("diagnostics"));
      else if (op === "exportLog") {
        await request("exportLog");
      } else {
        const out = await request(op);
        notify(
          typeof out === "string"
            ? out
            : op === "update"
              ? "Vérification du moteur terminée."
              : "Version précédente restaurée.",
        );
        setDiag(await request("diagnostics"));
      }
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy("");
    }
  }
  const active = data.tasks.some(
    (t) => isActiveState(t.state),
  );
  return (
    <>
      <header className="page-head">
        <div className="kicker">
          <span />{tr("Préférences locales")}</div>
        <h1>{tr("Réglages")}</h1>
      </header>
      <form className="stack" onSubmit={save}>
        <section className="panel settings-block language-setting">
          <div className="section-lead">
            <div className="lead-icon"><Globe /></div>
            <h2><label htmlFor="interface-language">{tr("Langue de l’interface")}</label></h2>
          </div>
          <select id="interface-language" disabled={savingLanguage} value={values.interfaceLanguage || "fr"}
            onChange={async event => {
              const language = event.currentTarget.value as LanguageChoice;
              setSavingLanguage(true);
              try {
                await request("interfaceLanguage", { language });
                change("interfaceLanguage", language);
                await refresh();
              } catch (e) {
                setError(errorText(e));
              } finally {
                setSavingLanguage(false);
              }
            }}>
            <option value="system">{tr("Système")}</option>
            {Object.entries(languages).map(([code, name]) =>
              <option key={code} value={code} lang={code}>{name}</option>)}
          </select>
        </section>
        <section className="panel settings-block">
          <div className="section-lead">
            <div className="lead-icon">
              <Palette />
            </div>
            <h2>{tr("Apparence")}</h2>
          </div>
          <div className="theme-choices">
            {themes.map(({ id, name, icon: Icon }) => (
              <button
                key={id}
                type="button"
                className={"theme-choice " + id}
                aria-pressed={values.theme === id}
                onClick={() => change("theme", id as Theme)}
              >
                <div className="theme-preview">
                  <i />
                  <b />
                  <span />
                </div>
                <div>
                  <Icon size={15} />
                  {tr(name)}
                  {values.theme === id && <Check size={14} />}
                </div>
              </button>
            ))}
          </div>
        </section>
        <section className="panel settings-block">
          <div className="section-lead">
            <div className="lead-icon">
              <HardDrive />
            </div>
            <h2>{tr("Fichiers")}</h2>
          </div>
          <div className="field">
            <span>{tr("Dossier par défaut")}</span>
            <button
              type="button"
              className="folder-picker"
              onClick={async () => {
                try {
                  const d = await request("chooseDir");
                  if (d) change("destination", d);
                } catch (e) {
                  setError(errorText(e));
                }
              }}
            >
              <FolderOpen size={16} />
              <span>{values.destination || data.defaultDir}</span>
              <b>{tr("Modifier")}</b>
            </button>
          </div>
          <NamingField value={values.naming} change={model => change("naming", model)} />
        </section>
        <section className="panel settings-block">
          <div className="section-lead">
            <div className="lead-icon">
              <ArrowDownToLine />
            </div>
            <h2>{tr("Téléchargements")}</h2>
          </div>
          <div className="form-grid">
            <Field name={tr("Profil vidéo par défaut")}>
              <select
                value={values.videoProfile}
                onChange={(e) =>
                  change(
                    "videoProfile",
                    e.target.value as Settings["videoProfile"],
                  )
                }
              >
                <option value="compatible">{tr("MP4 compatible")}</option>
                <option value="source">{tr("Qualité source")}</option>
              </select>
            </Field>
            <Field name={tr("Format audio par défaut")}>
              <select
                value={values.audioFormat}
                onChange={(e) =>
                  change("audioFormat", e.target.value as AudioFormat)
                }
              >
                {["mp3", "m4a", "wav", "flac"].map((v) => (
                  <option value={v} key={v}>
                    {v.toUpperCase()}
                  </option>
                ))}
              </select>
            </Field>
            <Field name={tr("Téléchargements simultanés")}>
              <input
                type="number"
                min={1}
                max={8}
                required
                value={values.concurrency || ""}
                onChange={(e) => change("concurrency", Number(e.target.value))}
              />
            </Field>
            <Field name={tr("Traitements simultanés")}>
              <input
                type="number"
                min={1}
                max={4}
                required
                value={values.processing || ""}
                onChange={(e) => change("processing", Number(e.target.value))}
              />
            </Field>
            <Field
              name={tr("Limite de vitesse totale (Kio/s)")}
              hint={tr("0 autorise une vitesse illimitée.")}
            >
              <input
                type="number"
                min={0}
                max={1000000}
                required
                value={values.rateLimit}
                onChange={(e) => change("rateLimit", Number(e.target.value))}
              />
            </Field>
            <Field name={tr("Fermer pendant une tâche")}>
              <select
                value={values.closeBehavior}
                onChange={(e) =>
                  change(
                    "closeBehavior",
                    e.target.value as Settings["closeBehavior"],
                  )
                }
              >
                <option value="ask">{tr("Demander confirmation")}</option>
                <option value="interrupt">{tr("Interrompre et quitter")}</option>
                <option value="background">{tr("Réduire la fenêtre")}</option>
              </select>
            </Field>
            <label className="check">
              <input type="checkbox" checked={!!values.notifications}
                onChange={(e) => change("notifications", e.target.checked)} />
              {tr("Notifications de fin en arrière-plan")}
            </label>
          </div>
        </section>
        <div className="save-row">
          <button
            type="button"
            disabled={!dirty || !!busy}
            className="secondary"
            onClick={() => setValues(data.settings)}
          >{tr("Annuler les modifications")}</button>
          <button type="submit" className="primary" disabled={!dirty || !!busy}>
            <Save size={16} />{tr("Enregistrer")}</button>
        </div>
      </form>
      <section className="panel settings-block section">
        <div className="section-lead">
          <div className="lead-icon">
            <Cpu />
          </div>
          <div>
            <h2>{tr("Moteur et diagnostics")}</h2>
            <p>{tr("Vérifiez les outils installés sur ce PC.")}</p>
          </div>
        </div>
        {!!busy && <Busy>{tr(busy)}</Busy>}
        {error && <Problem>{error}</Problem>}
        <div className="action-group">
          <button
            className="secondary"
            disabled={!!busy}
            onClick={() => maintenance("diagnostics")}
          >
            <RefreshCw size={15} />{tr("Vérifier")}</button>
          <button
            className="secondary"
            disabled={!!busy || active}
            onClick={() => maintenance("update")}
          >
            <DownloadCloud size={15} />{tr("Mettre à jour le moteur")}</button>
          <button
            className="secondary"
            disabled={!!busy || active}
            onClick={() => maintenance("rollback")}
          >
            <History size={15} />{tr("Revenir à la version précédente")}</button>
        </div>
        {active && (
          <small>{tr("La maintenance sera disponible à la fin des tâches en cours.")}</small>
        )}
        {diag && (
          <div className="diagnostics">
            {diag.components.map((c) => (
              <div key={c.name}>
                {c.ok ? <Check size={16} /> : <TriangleAlert size={16} />}
                <strong>{c.name}</strong>
                <span>{c.version || tr("Indisponible")}</span>
              </div>
            ))}
          </div>
        )}
        <details className="details" onToggle={event => {
            if (event.currentTarget.open) void readLog();
          }}>
            <summary>{tr("Journal local")}<ChevronDown size={14} />
            </summary>
            <div>
              {logError ? <Problem>{tr("Impossible de lire le journal local.")}</Problem>
                : <pre>{log === null ? "…" : log.join("\n") || tr("Le journal est vide.")}</pre>}
              <button
                className="secondary"
                disabled={!!busy}
                onClick={() => maintenance("exportLog")}
              >
                <FileText size={15} />{tr("Exporter le journal")}</button>
            </div>
        </details>
      </section>
      <ApplicationUpdate active={active || data.tasks.some(t => t.state === "waiting")} />
      <details className="details about">
        <summary>{tr("À propos de 4MAT")}<ChevronDown size={14} />
        </summary>
        <div className="about-row">
          <Brand />
          <strong>{appVersion}</strong>
        </div>
        <div>
          <p className="creator">{tr("Créé par Marco Lancellotti")}</p>
          <p>{tr("Du lien au fichier. Application gratuite pour Windows. Les téléchargements, la file et la bibliothèque sont gérés sur ce PC.")}</p>
          <small>{tr("Code original sous GPL-3.0-only, sans garantie. Licence et notices dans le dossier resources/licenses de l’application.")}</small>
        </div>
      </details>
    </>
  );
}
