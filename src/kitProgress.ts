export interface KitProgress {
  phase: string;
  received: number;
  index: number;
  offset: number;
  transferred: number;
}

// The native counters belong to one invocation. A resumed file can start at a
// nonzero offset, even though no bytes have crossed the network in this run.
export function kitMeter(progress: KitProgress, sizes: number[], missing: number[]) {
  const { phase, index, received, transferred, offset } = progress;
  const size = sizes[index];
  if (!size || received < 0 || received > size) return null;
  if (phase === "import") return { value: received, max: size };
  if (phase !== "download" || offset < 0 || offset > received ||
      transferred < received - offset || missing.length !== sizes.length) return null;
  const later = missing.slice(index + 1).reduce((a, b) => a + b, 0);
  const max = transferred + size - received + later;
  return Number.isSafeInteger(max) && max > 0 && transferred <= max
    ? { value: transferred, max } : null;
}

// null hides a stale estimate. Zero denotes a verified package.
export function packageVolume(i: number, size: number, plan: number[], progress: KitProgress,
  busy: boolean, ready: boolean, measured: boolean): number | null {
  if (ready) return 0;
  if (!busy) return plan[i] ?? null;
  if (measured && progress.index === i) {
    if (progress.phase === "download") return size - progress.offset;
    if (progress.phase === "import") return size;
  }
  return plan[i] === 0 || (i < progress.index && progress.phase !== "prepare") ? 0 : null;
}
