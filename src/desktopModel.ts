import type { Task } from "./types";

export function taskbarProgress(tasks: Task[]): number | "busy" | "none" {
  const active = tasks.filter(t => ["analyzing", "downloading", "processing"].includes(t.state));
  if (!active.length) return "none";
  if (active.length === 1 && active[0].percent != null)
    return Math.max(0, Math.min(100, Math.floor(active[0].percent)));
  let bytes = 0, total = 0;
  for (const t of active) {
    if (t.state !== "downloading" || !t.total) return "busy";
    bytes += t.bytes;
    total += t.total;
  }
  return Math.max(0, Math.min(100, Math.floor(100 * bytes / total)));
}

export function finishedGroups(tasks: Task[], pending: Set<string>, adding: Set<string>) {
  const groups = new Map<string, Task[]>();
  for (const t of tasks) {
    const key = t.spec.groupId || t.spec.collection || t.id;
    const group = groups.get(key);
    if (group) group.push(t);
    else groups.set(key, [t]);
  }
  const finished: Task[][] = [];
  for (const key of pending) if (!groups.has(key)) pending.delete(key);
  for (const [key, group] of groups) {
    if (group.some(t => !["done", "cancelled", "error"].includes(t.state))) {
      pending.add(key);
    } else if (!adding.has(key) && pending.delete(key)) {
      if (group.some(t => t.state === "done" || t.state === "error")) finished.push(group);
    }
  }
  return finished;
}

// A fast first item can finish while the next playlist item is still being analysed.
export const openBatches = new Set<string>();
export function closeBatch(id: string) {
  openBatches.delete(id);
  window.dispatchEvent(new Event("fourmat-batch-closed"));
}
