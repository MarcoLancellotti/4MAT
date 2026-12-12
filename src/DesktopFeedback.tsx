import { useEffect, useRef } from "react";
import { listen } from "@tauri-apps/api/event";
import { errorText, request } from "./ipc";
import { finishedGroups, openBatches, taskbarProgress } from "./desktopModel";
import { t as tr } from "./i18n";
import type { Task } from "./types";

export function DesktopFeedback({ tasks, enabled, showResult, report }: {
  tasks: Task[];
  enabled: boolean;
  showResult: (id: string) => void;
  report: (error: string) => void;
}) {
  const progress = taskbarProgress(tasks);
  const pending = useRef(new Set<string>());
  const known = useRef<Set<string> | null>(null);
  const latest = useRef(tasks);
  latest.current = tasks;
  const states = tasks.map(t => t.id + "=" + t.state).join(",");
  useEffect(() => {
    void request("taskbar", { value: progress }).catch(() => {});
  }, [progress]);
  useEffect(() => {
    const subscription = listen<string>("notification-result", e => showResult(e.payload));
    return () => { void subscription.then(off => off()).catch(() => {}); };
  }, [showResult]);
  useEffect(() => {
    function check() {
      const current = latest.current;
      if (known.current) for (const task of current) {
        if (!known.current.has(task.id)) pending.current.add(task.spec.groupId || task.spec.collection || task.id);
      }
      known.current = new Set(current.map(t => t.id));
      for (const group of finishedGroups(current, pending.current, openBatches)) {
        if (!enabled) continue;
        const first = group.find(t => t.state === "error") || group[0];
        const counts = [
          [tr("Terminés"), group.filter(t => t.state === "done").length],
          [tr("Échecs"), group.filter(t => t.state === "error").length],
          [tr("Annulés"), group.filter(t => t.state === "cancelled").length],
        ].filter(([, count]) => count);
        const title = first.spec.groupTitle || first.spec.media.title;
        const body = counts.map(([label, count]) => label + " · " + count).join("   ");
        void request("completionNotice", { id: first.id, title, body }).catch(e => report(errorText(e)));
      }
    }
    check();
    window.addEventListener("fourmat-batch-closed", check);
    return () => window.removeEventListener("fourmat-batch-closed", check);
  }, [states, enabled, report]);
  return null;
}
