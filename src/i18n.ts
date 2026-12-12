import { messages } from "./messages.ts";

export const languages = {
  fr: "Français", en: "English", nl: "Nederlands", de: "Deutsch", es: "Español", it: "Italiano",
} as const;
export type Language = keyof typeof languages;
export type LanguageChoice = Language | "system";
const column = { en: 0, nl: 1, de: 2, es: 3, it: 4 } as const;
let current: Language = "fr";
let regional = "fr";

export function resolveLanguage(choice: LanguageChoice, preferred: readonly string[]): Language {
  if (choice !== "system") return Object.hasOwn(languages, choice) ? choice : "fr";
  for (const tag of preferred) {
    const base = tag.toLowerCase().split("-")[0];
    if (Object.hasOwn(languages, base)) return base as Language;
  }
  return "fr";
}

export function setLanguage(choice: LanguageChoice, preferred = globalThis.navigator?.languages ?? []) {
  current = resolveLanguage(choice, preferred);
  regional = preferred.find(tag => tag.toLowerCase().split("-")[0] === current) ?? current;
  if (typeof document !== "undefined") document.documentElement.lang = current;
}

export function locale() { return regional; }

export function t(source: string, values?: Record<string, string | number>) {
  const row = Object.hasOwn(messages, source) ? messages[source] : undefined;
  const text = current === "fr" || !row ? source : row[column[current]];
  return values ? text.replace(/\{(\w+)\}/g, (original, key: string) => {
    const value = values[key];
    return typeof value === "number" ? value.toLocaleString(regional) : value ?? original;
  }) : text;
}

export function remainingTime(seconds: number) {
  const unit = seconds >= 3600 ? "hour" : seconds >= 60 ? "minute" : "second";
  const divisor = unit === "hour" ? 3600 : unit === "minute" ? 60 : 1;
  return new Intl.NumberFormat(regional, { style: "unit", unit, unitDisplay: "short" })
    .format(Math.max(1, Math.ceil(seconds / divisor)));
}

export function savedFiles(n: number) {
  const singular = new Intl.PluralRules(regional).select(n) === "one";
  return t(singular ? "{n} fichier enregistré" : "{n} fichiers enregistrés", { n });
}

// Keep native error codes, paths and source metadata verbatim.
export function translateNotice(raw: string): string {
  const text = raw.replace(/^TEMPORAIRE:\s*/, "");
  if (Object.hasOwn(messages, text)) return t(text);
  if (text.endsWith(".") && Object.hasOwn(messages, text.slice(0, -1))) {
    return t(text.slice(0, -1)) + ".";
  }
  const retry = /^Source temporairement indisponible\. Nouvel essai dans (\d+) s\.$/.exec(text);
  if (retry) return t("Source temporairement indisponible. Nouvel essai dans {n} s.", { n: Number(retry[1]) });
  const end = text.indexOf(". ");
  if (end > 0) {
    const prefix = text.slice(0, end + 1);
    if (Object.hasOwn(messages, prefix)) return t(prefix) + " " + translateNotice(text.slice(end + 2));
  }
  const detail = text.lastIndexOf(" (");
  if (detail > 0 && Object.hasOwn(messages, text.slice(0, detail))) {
    return t(text.slice(0, detail)) + text.slice(detail);
  }
  return text;
}
