import { bytes, stateLabels } from "./model";
import { t, remainingTime } from "./i18n";
import type { Task } from "./types";

type Measurement = {percent: number | null; percentage?: string};

export function TaskBar({state, percent, percentage}: Measurement & {state: Task["state"]}) {
  return <div className="task-progress" role="progressbar" aria-label={t(stateLabels[state])}
    aria-valuenow={percent ?? undefined} aria-valuetext={percentage}>
    <div key={percent == null ? "unknown" : "known"} style={percent == null ? undefined : {width: percent + "%"}}/>
  </div>;
}

export function TransferStatus({task, percent, percentage}: Measurement & {task: Task}) {
  const stalled = task.waitingForData;
  const paused = task.state === "paused";
  const eta = stalled ? t("En attente de données…") : task.eta == null
    ? t("Calcul en cours…") : t("Encore {temps} environ", {temps: remainingTime(task.eta)});
  return <div className={"transfer-status" + (stalled && !paused ? " stalled" : "")}>
    <div className="transfer-primary">
      {task.track != null && <span>{task.track === 0 ? t("Piste vidéo") : t("Piste audio")}</span>}
      {percentage && <strong>{percentage}</strong>}
      {!paused && <span>{eta}</span>}
    </div>
    {(!paused || percent != null) && <TaskBar state={task.state} percent={percent} percentage={percentage}/>}
    <div className="meta transfer-volume">{bytes(task.bytes)}
      {task.total != null && <> {t("sur")} {task.estimated ? "≈ " : ""}{bytes(task.total)}</>}
      {!paused && !stalled && !!task.speed && <> · {bytes(task.speed)}/s</>}
    </div>
  </div>;
}
