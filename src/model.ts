import { locale, t } from "./i18n.ts";
import type { Media, Op, State, Stream } from "./types";

export const stateLabels: Record<State, string> = {
  analyzing: "Analyse",
  waiting: "En attente",
  downloading: "Téléchargement",
  processing: "Traitement",
  paused: "En pause",
  interrupted: "Interrompu",
  cancelled: "Annulé",
  error: "Erreur",
  done: "Terminé",
};
export const allowedActions: Record<State, Op[]> = {
  analyzing: ["cancel"],
  waiting: ["pause", "cancel", "up", "down"],
  downloading: ["pause", "cancel"],
  processing: ["cancel"],
  paused: ["resume", "cancel", "remove"],
  interrupted: ["resume", "cancel", "remove"],
  cancelled: ["retry", "remove"],
  error: ["retry", "remove"],
  done: ["remove"],
};
export const isActiveState = (state: State) =>
  state === "analyzing" || state === "downloading" || state === "processing";
export const hasVideo = (f: Stream) => Boolean(f.vcodec && f.vcodec !== "none");
export const hasAudio = (f: Stream) => Boolean(f.acodec && f.acodec !== "none");
export function trackKey(stream: Stream): string {
  return stream.audioTrack || stream.id;
}
export function trackTitle(stream: Stream): string {
  const rate = stream.audioBitrate || (!hasVideo(stream) && stream.bitrate);
  return [
    stream.audioLabel,
    stream.language,
    stream.acodec === "unknown" ? undefined : stream.acodec,
    rate && Math.round(rate) + " kbit/s",
    "ID " + trackKey(stream),
  ].filter(Boolean).join(" · ");
}
export function heights(media: Media): number[] {
  return [
    ...new Set(
      media.formats
        .filter(hasVideo)
        .map((f) => f.height)
        .filter((n): n is number => typeof n === "number" && n > 0),
    ),
  ].sort((a, b) => b - a);
}
export function bytes(value?: number | null): string {
  if (value == null || !Number.isFinite(value) || value < 0)
    return t("Taille inconnue");
  const units = locale().startsWith("fr") ? ["o", "Kio", "Mio", "Gio", "Tio"] : ["B", "KiB", "MiB", "GiB", "TiB"];
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    unit++;
    value /= 1024;
  }
  return (
    value.toLocaleString(locale(), {
      maximumFractionDigits: unit === 0 ? 0 : 1,
    }) +
    " " +
    units[unit]
  );
}
export function duration(seconds?: number | null): string {
  if (seconds == null || !Number.isFinite(seconds)) return t("Durée inconnue");
  const total = Math.max(0, Math.floor(seconds));
  const h = Math.floor(total / 3600);
  const m = Math.floor(total / 60) % 60;
  return (
    (h > 0 ? h + ":" + String(m).padStart(2, "0") : String(m)) +
    ":" +
    String(total % 60).padStart(2, "0")
  );
}
export function parseLines(input: string): string[] {
  return [
    ...new Set(
      input
        .split(/\r?\n/)
        .map((s) => s.trim())
        .filter(Boolean),
    ),
  ];
}
export function safeImage(url?: string | null): string | undefined {
  if (!url) return;
  try {
    const u = new URL(url);
    if (["https:", "http:"].includes(u.protocol) && !u.username && !u.password) return u.href;
  } catch {
    /* Missing thumbnail. */
  }
}
export function sourceKey(media: {url: string; source: string}): string {
  try {
    const host = new URL(media.url).hostname.toLowerCase().replace(/^www\./, "");
    if (host === "localhost" || host.endsWith(".localhost") || /^127(?:\.\d{1,3}){3}$/.test(host) || host === "[::1]")
      return "Source locale";
    const platforms = [
      ["youtube.com", "YouTube"], ["youtu.be", "YouTube"], ["tiktok.com", "TikTok"],
      ["instagram.com", "Instagram"], ["snapchat.com", "Snapchat"], ["vimeo.com", "Vimeo"],
    ];
    for (const [domain, name] of platforms)
      if (host === domain || host.endsWith("." + domain)) return name;
    if (host) return host;
  } catch { /* Older records may lack a parseable source URL. */ }
  return /^[\p{L}\p{N} ._-]{1,60}$/u.test(media.source) ? media.source : "Source";
}
export function sourceLabel(media: {url: string; source: string}): string {
  const key = sourceKey(media);
  return key === "Source locale" || key === "Source" ? t(key) : key;
}
export function shortPath(path: string): string {
  return (
    path
      .replace(/[\\/]+$/, "")
      .split(/[\\/]/)
      .at(-1) || path
  );
}
