import { useEffect, useRef, useState } from "react";
import { ArrowDownToLine, Plus } from "lucide-react";
import { Problem, ErrorMessage } from "./components";
import { request, errorText } from "./ipc";
import { openBatches, closeBatch } from "./desktopModel";
import { t as tr } from "./i18n";
import type { Media } from "./types";

export function Playlist({
  media,
  enqueue,
  disabled,
}: {
  media: Media;
  enqueue: (
    media: Media,
    index?: number,
    collection?: string,
    numbered?: boolean,
    batchId?: string,
  ) => Promise<boolean>;
  disabled: boolean;
}) {
  const [entries, setEntries] = useState(media.entries || []);
  const [selected, setSelected] = useState<Set<number>>(new Set());
  const [page, setPage] = useState(media.page || 1);
  const [more, setMore] = useState(!!media.hasMore);
  const [numbered, setNumbered] = useState(true);
  const [subfolder, setSubfolder] = useState(true);
  const [working, setWorking] = useState(false);
  const [status, setStatus] = useState<{ key: string; values: Record<string, number> } | null>(null);
  const [errors, setErrors] = useState<{ title?: string; text: string }[]>([]);
  const [failedEntries, setFailedEntries] = useState<number[]>([]);
  const activeToken = useRef("");
  const stopped = useRef(false);
  useEffect(
    () => () => {
      stopped.current = true;
      if (activeToken.current)
        void request("cancelAnalysis", { token: activeToken.current }).catch(
          () => {},
        );
    },
    [],
  );
  const valid = entries.filter((e) => !!e.url);
  async function loadMore() {
    setWorking(true);
    setErrors([]);
    stopped.current = false;
    const token = crypto.randomUUID();
    activeToken.current = token;
    try {
      const next = await request("analyze", {
        url: media.url,
        page: page + 1,
        token,
      });
      setEntries((old) => {
        const seen = new Set(old.map((e) => e.index));
        return [
          ...old,
          ...(next.entries || []).filter((e) => !seen.has(e.index)),
        ];
      });
      setPage(page + 1);
      setMore(!!next.hasMore);
    } catch (e) {
      setErrors([{ text: errorText(e) }]);
    } finally {
      setWorking(false);
      activeToken.current = "";
    }
  }
  async function add(selection = selected) {
    setWorking(true);
    setErrors([]);
    stopped.current = false;
    const chosen = entries.filter((e) => selection.has(e.index) && e.url);
    const groupId = crypto.randomUUID();
    openBatches.add(groupId);
    const failed: number[] = [];
    const consumed = new Set<number>();
    let added = 0,
      skipped = 0,
      checked = 0;
    try {
      for (const entry of chosen) {
        if (stopped.current) break;
        setStatus(
          { key: "Analyse de la sélection · {checked} / {total}", values: { checked: ++checked, total: chosen.length } },
        );
        const token = crypto.randomUUID();
        activeToken.current = token;
        try {
          const item = await request("analyze", {
            url: entry.url,
            page: 1,
            token,
          });
          if (stopped.current) break;
          if (item.entries)
            throw new Error("Cette entrée est une autre collection.");
          if (
            await enqueue(
              item,
              entry.index,
              subfolder ? media.title : undefined,
              numbered,
              groupId,
            )
          )
            added++;
          else skipped++;
          consumed.add(entry.index);
        } catch (e) {
          if (stopped.current) break;
          failed.push(entry.index);
          setErrors((old) => [...old, { title: entry.title, text: errorText(e) }]);
        }
      }
    } finally {
      activeToken.current = "";
      closeBatch(groupId);
      setFailedEntries(failed);
      setWorking(false);
      setSelected((s) => new Set([...s].filter((id) => !consumed.has(id))));
      setStatus(
        { key: "Ajouts : {added} · Doublons ignorés : {skipped}", values: { added, skipped } },
      );
    }
  }
  return (
    <div className="playlist">
      <div className="playlist-head">
        <strong>
          {entries.length}
          {media.count && media.count > entries.length
            ? " / " + media.count
            : ""}{" "}{tr("entrées chargées")}</strong>
        <button
          className="text-button"
          disabled={working || !valid.length}
          onClick={() =>
            setSelected(
              selected.size === valid.length
                ? new Set()
                : new Set(valid.map((e) => e.index)),
            )
          }
        >
          {selected.size === valid.length && valid.length > 0
            ? tr("Tout désélectionner")
            : tr("Tout sélectionner")}
        </button>
      </div>
      <div className="playlist-entries">
        {entries.map((e) => (
          <label key={e.index}>
            <input
              type="checkbox"
              checked={selected.has(e.index)}
              disabled={working || !e.url}
              onChange={() =>
                setSelected((s) => {
                  const next = new Set(s);
                  if (next.has(e.index)) next.delete(e.index);
                  else next.add(e.index);
                  return next;
                })
              }
            />
            <span>{e.index}.</span> {e.title}
            {!e.url && <small>{tr("Indisponible")}</small>}
          </label>
        ))}
      </div>
      {more && (
        <button className="secondary" disabled={working} onClick={loadMore}>
          <Plus size={15} />{tr("Charger la suite")}</button>
      )}
      <div className="check-list">
        <label>
          <input
            type="checkbox"
            disabled={working}
            checked={numbered}
            onChange={(e) => setNumbered(e.target.checked)}
          />{tr("Numéroter les fichiers")}</label>
        <label>
          <input
            type="checkbox"
            disabled={working}
            checked={subfolder}
            onChange={(e) => setSubfolder(e.target.checked)}
          />{tr("Créer un dossier pour la collection")}</label>
      </div>
      {status && <small role="status">{tr(status.key, status.values)}</small>}
      {errors.length > 0 && (
        <Problem>
          {errors.map((e, i) => (
            <div key={i}>{e.title && e.title + " — "}<ErrorMessage text={e.text}/></div>
          ))}
          {!!failedEntries.length && !working && <button className="text-button"
            onClick={() => add(new Set(failedEntries))}>{tr("Réessayer les échecs")}</button>}
        </Problem>
      )}
      {working ? (
        <button
          className="secondary"
          onClick={async () => {
            stopped.current = true;
            if (activeToken.current) {
              try {
                await request("cancelAnalysis", { token: activeToken.current });
              } catch (e) {
                setErrors([{ text: errorText(e) }]);
              }
            }
          }}
        >{tr("Arrêter la sélection")}</button>
      ) : (
        <button
          className="primary"
          disabled={!selected.size || disabled}
          onClick={() => add()}
        >
          <ArrowDownToLine size={16} />{tr("Télécharger la sélection (")}{selected.size})
        </button>
      )}
    </div>
  );
}
