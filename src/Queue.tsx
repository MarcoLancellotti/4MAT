import { ensureEngines } from "./EngineSetup";
import { sourceLabel } from "./model";
import { useEffect, useState } from "react";
import {
  ArrowDown,
  ArrowDownToLine,
  ArrowUp,
  Check,
  ChevronDown,
  CircleStop,
  Clock3,
  FileX2,
  FolderOpen,
  ListVideo,
  Pause,
  Play,
  RotateCw,
  Trash2,
} from "lucide-react";
import { Empty, ErrorMessage, IconButton, Modal, Problem, Thumb } from "./components";
import { request, errorText } from "./ipc";
import { t as tr, locale } from "./i18n";
import { allowedActions, stateLabels, isActiveState } from "./model";
import { TransferStatus, TaskBar } from "./TransferStatus";
import type { Op, Page, Task } from "./types";

const ops = {
  pause: { label: "Mettre en pause", icon: Pause },
  resume: { label: "Reprendre", icon: Play },
  cancel: { label: "Annuler", icon: CircleStop },
  retry: { label: "Réessayer", icon: RotateCw },
  remove: { label: "Retirer", icon: Trash2 },
  up: { label: "Monter", icon: ArrowUp },
  down: { label: "Descendre", icon: ArrowDown },
};
const isActive = (t: Task) => isActiveState(t.state);
function queueGroup(task: Task) {
  if (isActive(task)) return 0;
  return task.state === "waiting" ? 1 : 2;
}
export function Queue({
  tasks,
  refresh,
  navigate,
  noticeTarget,
  onNoticeSeen,
}: {
  tasks: Task[];
  refresh: () => Promise<void>;
  navigate: (page: Page) => void;
  noticeTarget: string;
  onNoticeSeen: () => void;
}) {
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [confirm, setConfirm] = useState<{ ids: string[]; op: Op } | null>(
    null,
  );
  const [filter, setFilter] = useState("all");
  const [visible, setVisible] = useState(60);
  const [heldOrder, setHeldOrder] = useState<Map<string, number> | null>(null);
  const [missing, setMissing] = useState("");
  useEffect(() => {
    if (!noticeTarget) return;
    if (filter !== "all") { setFilter("all"); return; }
    const row = document.getElementById("task-" + noticeTarget);
    if (!row && visible < tasks.length) { setVisible(tasks.length); return; }
    row?.focus();
    row?.scrollIntoView({ block: "nearest" });
    onNoticeSeen();
  }, [noticeTarget, filter, onNoticeSeen, visible, tasks.length]);
  const ordered = [...tasks].sort((a, b) => a.position - b.position);
  const shown = filter === "all" ? [...ordered].sort((a, b) => heldOrder
    ? (heldOrder.get(a.id) ?? heldOrder.size) - (heldOrder.get(b.id) ?? heldOrder.size)
    : queueGroup(a) - queueGroup(b)) : ordered.filter(
    (t) =>
      (filter === "active"
        ? isActive(t)
        : filter === "other"
          ? ["error", "cancelled", "paused", "interrupted"].includes(t.state)
          : t.state === filter),
  );
  const selected = shown.filter((t) => picked.has(t.id));
  const percentFormat = new Intl.NumberFormat(locale(), {style: "percent", maximumFractionDigits: 0});
  const active = tasks.filter(isActive).length,
    waiting = tasks.filter((t) => t.state === "waiting").length;
  const waitingTasks = ordered.filter((t) => t.state === "waiting");
  const collections = [
    ...new Map(
      tasks
        .filter((t) => t.spec.groupId || t.spec.collection)
        .map((t) => [
          t.spec.groupId || t.spec.collection!,
          t.spec.groupTitle || t.spec.collection!,
        ]),
    ),
  ];
  async function act(ids: string[], op: Op, confirmed = false) {
    if (!ids.length || busy) return;
    if (
      !confirmed &&
      (op === "cancel" || (op === "remove" && ids.length > 1))
    ) {
      setConfirm({ ids, op });
      return;
    }
    setBusy(true);
    setError("");
    setConfirm(null);
    try {
      if ((op==="resume"||op==="retry") && !await ensureEngines()) return;
      await request("control", { ids, op });
      if (op === "up" || op === "down" || op === "remove") setHeldOrder(null);
      setPicked(new Set());
      await refresh();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <>
      <header className="page-head">
        <div className="kicker">
          <span />{tr("Téléchargements")}</div>
        <h1>{tr("File d’attente")}</h1>
        <p>
          {active}{" "}{tr("en cours")}{" "}<span className="sep">/</span> {waiting}{" "}{tr("en attente")}</p>
      </header>
      {error && <Problem>{error}</Problem>}
      {tasks.length === 0 ? (
        <div className="panel">
          <Empty
            icon={<ListVideo />}
            title={tr("La file est vide")}
            body={tr("Analysez un lien puis choisissez le fichier à télécharger.")}
          >
            <button className="secondary" onClick={() => navigate("download")}>
              <ArrowDownToLine size={15} />{tr("Télécharger")}</button>
          </Empty>
        </div>
      ) : (
        <>
          <div className="tools-row">
            <label className="inline-field">{tr("Afficher")}{" "}
              <select
                value={filter}
                onChange={(e) => { setHeldOrder(null); setFilter(e.target.value); }}
              >
                <option value="all">{tr("Toutes les tâches")}</option>
                <option value="active">{tr("En cours")}</option>
                <option value="waiting">{tr("En attente")}</option>
                <option value="done">{tr("Terminées")}</option>
                <option value="other">{tr("Arrêtées")}</option>
              </select>
            </label>
            <label className="check">
              <input
                type="checkbox"
                checked={!!shown.length && selected.length === shown.length}
                onChange={() =>
                  setPicked(
                    selected.length === shown.length
                      ? new Set()
                      : new Set(shown.map((t) => t.id)),
                  )
                }
                disabled={!shown.length}
              />{tr("Tout sélectionner")}</label>
          </div>
          {selected.length > 0 && (
            <div className="bulk">
              <strong>{selected.length}{" "}{tr("sélectionnée(s)")}</strong>
              {(["pause", "resume", "retry", "cancel", "remove"] as Op[]).map(
                (op) => {
                  const ids = selected
                    .filter((t) => allowedActions[t.state].includes(op))
                    .map((t) => t.id);
                  if (!ids.length) return null;
                  const Icon = ops[op].icon;
                  return (
                    <button
                      className="secondary"
                      disabled={busy}
                      key={op}
                      onClick={() => act(ids, op)}
                    >
                      <Icon size={14} />
                      {tr(ops[op].label)} ({ids.length})
                    </button>
                  );
                },
              )}
            </div>
          )}
          {collections.length > 0 && (
            <details className="details collection-summary">
              <summary>{tr("Progression des collections")}<ChevronDown size={14} />
              </summary>
              <div>
                {collections.map(([id, title]) => {
                  const group = tasks.filter(
                    (t) => (t.spec.groupId || t.spec.collection) === id,
                  );
                  const failures = group.filter((t) => t.state === "error");
                  return (
                    <p key={id}>
                      {title} · {group.filter((t) => t.state === "done").length}{" "}
                      / {group.length}{" "}{tr("terminées")}{!!failures.length && <> · {tr("Échecs")} · {failures.length}{" "}
                        <button className="text-button" disabled={busy}
                          onClick={() => act(failures.map(t => t.id), "retry")}>
                          {tr("Réessayer les échecs")}
                        </button></>}
                    </p>
                  );
                })}
              </div>
            </details>
          )}
          <div className="panel queue">
            {!shown.length && (
              <Empty
                icon={<FileX2 />}
                title={tr("Aucune tâche correspondante")}
                body={tr("Choisissez un autre filtre pour afficher votre file.")}
              />
            )}
            {shown.slice(0, visible).map((t) => {
              const percent = t.percent ?? (
                t.state === "downloading" && t.total && t.total > 0
                  ? Math.min(100, Math.max(0, (t.bytes * 100) / t.total))
                  : null
              );
              const percentage = percent == null ? undefined
                : (t.estimated ? "≈ " : "") + percentFormat.format(Math.floor(percent) / 100);
              return (
                <div key={t.id} className="task-row" id={"task-" + t.id} tabIndex={-1}>
                  <label className="checkonly">
                    <input
                      type="checkbox"
                      checked={picked.has(t.id)}
                      aria-label={(tr("Sélectionner") + " ") + t.spec.media.title}
                      onChange={() =>
                        setPicked((old) => {
                          const next = new Set(old);
                          if (next.has(t.id)) next.delete(t.id);
                          else next.add(t.id);
                          return next;
                        })
                      }
                    />
                  </label>
                  <Thumb url={t.spec.media.thumbnail} kind={t.spec.kind} itemId={t.state === "done" ? t.id : undefined} taskId={t.id} file={t.path} />
                  <div className="grow clip">
                    <h3>{t.spec.media.title}</h3>
                    <div className="meta">
                      {sourceLabel(t.spec.media)} · {t.spec.format.toUpperCase()}
                      {t.spec.height ? " · " + t.spec.height + "p" : ""}
                    </div>
                    <div className="task-status">
                      <span className={"state " + t.state}>
                        {t.state === "done" ? (
                          <Check size={13} />
                        ) : (
                          <Clock3 size={13} />
                        )}{" "}
                        {tr(stateLabels[t.state])}
                      </span>
                    </div>
                    {t.state === "downloading" || t.state === "paused"
                      ? <TransferStatus task={t} percent={percent} percentage={percentage}/>
                      : isActive(t) && <TaskBar state={t.state} percent={percent} percentage={percentage}/>}
                    {t.detail && <div className="task-detail"><ErrorMessage text={t.detail}/></div>}
                    {["paused", "interrupted"].includes(t.state) && (
                      <small>{tr("La reprise dépend de la source et des fichiers partiels disponibles.")}</small>
                    )}
                  </div>
                  <div className="row-actions"
                    onPointerEnter={() => { if (filter === "all") setHeldOrder(new Map(shown.map((task, i) => [task.id, i]))); }}
                    onPointerLeave={() => setHeldOrder(null)}>
                    {t.state === "done" && (
                      <IconButton icon={<FolderOpen />} label={tr("Afficher dans le dossier")}
                        onClick={async () => {
                          try {
                            if (await request("revealTask", { id: t.id }) === "missing") setMissing(t.id);
                          } catch (e) { setError(errorText(e)); }
                        }} />
                    )}
                    {t.state === "done" && (
                      <IconButton
                        label={tr("Ouvrir le fichier")}
                        icon={<Play />}
                        onClick={async () => {
                          try {
                            await request("openTask", { id: t.id });
                          } catch (e) {
                            setError(errorText(e));
                          }
                        }}
                      />
                    )}
                    {allowedActions[t.state].map((op) => {
                      const Icon = ops[op].icon;
                      return (
                        <IconButton
                          key={op}
                          label={tr(ops[op].label)}
                          icon={<Icon />}
                          disabled={
                            busy ||
                            (op === "up" && waitingTasks[0]?.id === t.id) ||
                            (op === "down" && waitingTasks.at(-1)?.id === t.id)
                          }
                          onClick={() => act([t.id], op)}
                        />
                      );
                    })}
                  </div>
                </div>
              );
            })}
          </div>
          {shown.length > visible && <button className="secondary more-results" onClick={() => setVisible(visible + 60)}>
            {tr("Charger la suite")} ({visible} / {shown.length})
          </button>}
        </>
      )}
      {missing && (
        <Modal title={tr("Fichier introuvable")} onClose={() => setMissing("")}>
          <p>{tr("Ce fichier a été déplacé ou supprimé.")}</p>
          <div className="dialog-actions">
            <button onClick={() => setMissing("")}>{tr("Annuler")}</button>
            <button className="primary" onClick={async () => {
              const id = missing;
              setMissing("");
              try {
                await request("library", { id, op: "relocate" });
                await refresh();
              } catch (e) { setError(errorText(e)); }
            }}>{tr("Relocaliser le fichier")}</button>
          </div>
        </Modal>
      )}
      {confirm && (
        <Modal
          title={
            confirm.op === "cancel"
              ? tr("Annuler la sélection ?")
              : tr("Retirer les tâches ?")
          }
          onClose={() => setConfirm(null)}
        >
          <p>
            {confirm.ids.length}{" "}{tr("tâche(s) concernée(s). Les fichiers déjà enregistrés sont conservés.")}</p>
          <div className="dialog-actions">
            <button className="secondary" onClick={() => setConfirm(null)}>{tr("Revenir")}</button>
            <button
              className="primary"
              onClick={() => act(confirm.ids, confirm.op, true)}
            >{tr("Confirmer")}</button>
          </div>
        </Modal>
      )}
    </>
  );
}
