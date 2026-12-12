import { EngineSetup } from "./EngineSetup";
import { Brand } from "./Brand";
import { t as tr, setLanguage } from "./i18n";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { isTauri } from "@tauri-apps/api/core";
import {
  ArrowDownToLine,
  ListVideo,
  LibraryBig,
  SlidersHorizontal,
  HardDrive,
  X,
  Info,
} from "lucide-react";
import { Busy, ErrorMessage, IconButton, Modal, Problem } from "./components";
import { Download } from "./Download";
import { Queue } from "./Queue";
import { Library } from "./Library";
import { Preferences } from "./Preferences";
import { DesktopFeedback } from "./DesktopFeedback";
import { errorText, request } from "./ipc";
import { isActiveState } from "./model";
import type { Page, Snapshot, Task, Theme } from "./types";

const navigation = [
  { id: "download", text: "Télécharger", icon: ArrowDownToLine },
  { id: "queue", text: "File d’attente", icon: ListVideo },
  { id: "library", text: "Bibliothèque", icon: LibraryBig },
  { id: "settings", text: "Réglages", icon: SlidersHorizontal },
] as const;
export function App() {
  const [page, setPage] = useState<Page>("download");
  const [previewTheme, setPreviewTheme] = useState<Theme | null>(null);
  const [data, setData] = useState<Snapshot | null>(null);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [closing, setClosing] = useState(false);
  const [noticeTarget, setNoticeTarget] = useState("");
  const showResult = useCallback((id: string) => {
    setPage("queue");
    setNoticeTarget(id);
  }, []);
  const sequence = useRef(0);
  useEffect(() => { window.scrollTo(0, 0); }, [page]);
  const refresh = useCallback(async () => {
    const ticket = ++sequence.current;
    try {
      if (!isTauri())
        throw new Error(
          "Ouvrez l’application de bureau 4MAT pour accéder au moteur local.",
        );
      const snap = await request("snapshot");
      if (sequence.current === ticket) {
        setLanguage(snap.settings.interfaceLanguage || "fr");
        setData(previous => {
          if (!previous) return snap;
          const current = new Map(previous.tasks.map(t => [t.id, t]));
          return {...snap, tasks: snap.tasks.map(t => {
            const newer = current.get(t.id);
            return newer && isActiveState(t.state) && newer.attempt === t.attempt
              && (newer.revision ?? 0) > (t.revision ?? 0) ? newer : t;
          })};
        });
        setError("");
      }
    } catch (e) {
      if (sequence.current === ticket) setError(errorText(e));
    }
  }, []);
  useEffect(() => {
    if (!isTauri()) {
      void refresh();
      return;
    }
    let timer: ReturnType<typeof setTimeout> | undefined;
    const updates = listen("changed", () => {
      if (!timer)
        timer = setTimeout(() => {
          timer = undefined;
          void refresh();
        }, 180);
    });
    const close = listen("closing", () => setClosing(true));
    const progress = listen<Pick<Task, "id" | "state"> & Partial<Task>>("transfer-progress", ({payload}) => {
      setData(previous => {
        if (!previous) return previous;
        const index = previous.tasks.findIndex(t => t.id === payload.id);
        const task = previous.tasks[index];
        if (!task || !isActiveState(task.state) || task.attempt !== payload.attempt
          || (task.revision ?? 0) >= (payload.revision ?? 0)) return previous;
        const tasks = previous.tasks.slice();
        tasks[index] = {...task, bytes: 0, percent: null, track: null, total: null, speed: null, eta: null,
          waitingForData: false, detail: undefined, ...payload};
        return {...previous, tasks};
      });
    });
    const report = (e: unknown) => setError(errorText(e));
    updates.catch(report);
    progress.catch(report);
    close.catch(report);
    void refresh();
    window.addEventListener("focus", refresh);
    return () => {
      window.removeEventListener("focus", refresh);
      clearTimeout(timer);
      void updates.then((off) => off()).catch(() => {});
      void progress.then((off) => off()).catch(() => {});
      void close.then((off) => off()).catch(() => {});
    };
  }, [refresh]);
  const theme = (page === "settings" ? previewTheme : null) ?? data?.settings.theme ?? "system";
  useLayoutEffect(() => {
    const root = document.documentElement;
    root.dataset.theme = theme;
    if (theme !== "system") {
      root.dataset.palette = theme;
      return;
    }
    const preference = window.matchMedia("(prefers-color-scheme: light)");
    const applySystemTheme = () => { root.dataset.palette = preference.matches ? "light" : "dark"; };
    applySystemTheme();
    preference.addEventListener("change", applySystemTheme);
    return () => preference.removeEventListener("change", applySystemTheme);
  }, [theme]);
  useEffect(() => {
    if (message) {
      const t = setTimeout(() => setMessage(""), 6000);
      return () => clearTimeout(t);
    }
  }, [message]);
  const queued =
    data?.tasks.filter((t) =>
      t.state === "waiting" || isActiveState(t.state),
    ).length || 0;
  return (
    <div className="shell">
      <EngineSetup/>
      {data && <DesktopFeedback tasks={data.tasks} enabled={!!data.settings.notifications}
        showResult={showResult} report={setMessage} />}
      <aside className="sidebar">
        <a
          className="brand"
          href="#telecharger"
          aria-label={tr("4MAT, télécharger")}
          onClick={(e) => {
            e.preventDefault();
            setPage("download");
          }}
        >
          <Brand />
          <Brand symbol />
        </a>
        <nav aria-label={tr("Navigation principale")}>
          {navigation.map(({ id, text, icon: Icon }) => (
            <button
              key={id}
              type="button"
              className={"nav-link" + (page === id ? " current" : "")}
              aria-current={page === id ? "page" : undefined}
              title={tr(text)}
              onClick={() => setPage(id)}
            >
              <Icon size={20} />
              <span>{tr(text)}</span>
              {id === "queue" && queued > 0 && <b>{queued}</b>}
            </button>
          ))}
        </nav>
        <div className="side-foot">
          <HardDrive size={19} />
          <span>{tr("Stockage local")}</span>
        </div>
      </aside>
      <main>
        {error && (
          <Problem>
            <ErrorMessage text={error}/>{" "}
            <button className="text-button" onClick={refresh}>{tr("Réessayer")}</button>
          </Problem>
        )}
        {!data && !error && <Busy>{tr("Ouverture de l’espace local…")}</Busy>}
        <div hidden={page !== "download"}>
          <Download
            data={data}
            unavailable={!!error}
            notify={setMessage}
            navigate={setPage}
            refresh={refresh}
          />
        </div>
        {data && page === "queue" && (
          <Queue tasks={data.tasks} refresh={refresh} navigate={setPage}
            noticeTarget={noticeTarget} onNoticeSeen={() => setNoticeTarget("")} />
        )}
        {data && page === "library" && (
          <Library items={data.library} refresh={refresh} navigate={setPage} />
        )}
        {data && page === "settings" && (
          <Preferences data={data} notify={setMessage} refresh={refresh} previewTheme={setPreviewTheme} />
        )}
      </main>
      {message && (
        <div className="toast" role="status">
          <Info size={17} />
          <span><ErrorMessage text={message}/></span>
          <IconButton
            icon={<X size={15} />}
            label={tr("Fermer le message")}
            onClick={() => setMessage("")}
          />
        </div>
      )}
      {closing && (
        <Modal title={tr("Quitter 4MAT ?")} onClose={() => setClosing(false)}>
          <p>{tr("Un traitement est en cours. Vous pouvez le poursuivre en arrière-plan ou l’interrompre et retrouver la tâche à la prochaine ouverture.")}</p>
          <div className="dialog-actions">
            <button onClick={() => setClosing(false)}>{tr("Rester ici")}</button>
            {(["hide", "exit"] as const).map((op) => (
              <button
                key={op}
                className={op === "hide" ? "primary" : "secondary"}
                onClick={async () => {
                  try {
                    await request("close", { op });
                    setClosing(false);
                  } catch (e) {
                    setMessage(errorText(e));
                  }
                }}
              >
                {op === "hide"
                  ? tr("Réduire la fenêtre")
                  : tr("Interrompre et quitter")}
              </button>
            ))}
          </div>
        </Modal>
      )}
    </div>
  );
}
