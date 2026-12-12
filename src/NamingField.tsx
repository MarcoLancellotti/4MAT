import { useEffect, useRef, useState } from "react";
import { Field } from "./components";
import { t } from "./i18n";
import { request } from "./ipc";
import { alias, displayModel, editModel, nameFields } from "./naming";

export function NamingField({ value, change }: {value: string; change: (value: string) => void}) {
  const input = useRef<HTMLInputElement>(null);
  const [preview, setPreview] = useState("");
  const displayed = displayModel(value);
  const title = t("Lumière du matin");
  useEffect(() => {
    let active = true;
    request("namingPreview", {naming: value, media:{title, author:"Studio Alba", source:"Vimeo"}, index:1})
      .then(result => { if (active) setPreview(result); })
      .catch(() => { if (active) setPreview(""); });
    return () => { active = false; };
  }, [value, title]);
  function insert(label: string) {
    if (!input.current) return;
    const field = input.current;
    const start = field.selectionStart ?? displayed.length;
    const end = field.selectionEnd ?? start;
    const token = alias(label);
    const next = displayed.slice(0, start) + token + displayed.slice(end);
    if (next.length > field.maxLength) return;
    change(editModel(value, next));
    requestAnimationFrame(() => { field.focus(); field.setSelectionRange(start + token.length, start + token.length); });
  }
  return <div className="naming-field">
    <Field name={t("Modèle de nommage")}>
      <input ref={input} value={displayed} required maxLength={160} onChange={e => change(editModel(value, e.target.value))} />
    </Field>
    <div className="name-tokens" role="group" aria-label={t("Insérer un champ")}>
      {nameFields.map(([key,label]) => <button key={key} type="button" className="secondary"
        onMouseDown={e => e.preventDefault()} onClick={() => insert(label)}>{t(label)}</button>)}
    </div>
    {preview && <small className="name-preview">{t("Aperçu du nom")} <b>{preview}</b></small>}
  </div>;
}
