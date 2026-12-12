import { locale, t } from "./i18n.ts";

export const nameFields = [
  ["{titre}", "Titre"], ["{auteur}", "Auteur"], ["{source}", "Source"],
  ["{date}", "Date"], ["{index}", "Index"],
] as const;
export function alias(label: string) {
  return "{" + t(label).toLocaleLowerCase(locale()) + "}";
}
function parts(model: string) {
  return model.split(/(\{titre\}|\{auteur\}|\{source\}|\{date\}|\{index\}|\{[^{}]*\})/g).map(raw => {
    const field = nameFields.find(([key]) => key === raw);
    return { raw, shown: field ? alias(field[1]) : raw };
  });
}
export function displayModel(model: string) {
  return parts(model).map(part => part.shown).join("");
}
export function editModel(old: string, value: string) {
  const chunks = parts(old);
  const before = chunks.map(c => c.shown).join("");
  let start = 0, end = 0;
  while (start < before.length && start < value.length && before[start] === value[start]) start++;
  while (end < before.length - start && end < value.length - start &&
    before[before.length - 1 - end] === value[value.length - 1 - end]) end++;
  // An old literal such as "{title}" must stay literal when text around it changes.
  const untouched = new Map<number, string>();
  let pos = 0;
  for (const {raw, shown} of chunks) {
    if (shown.startsWith("{")) {
      if (pos + shown.length <= start) untouched.set(pos, raw);
      else if (pos >= before.length - end) untouched.set(value.length - before.length + pos, raw);
    }
    pos += shown.length;
  }
  return value.replace(/\{[^{}]*\}/g, (token, at: number) =>
    untouched.get(at) ?? nameFields.find(([,label]) => alias(label) === token)?.[0] ?? token);
}
