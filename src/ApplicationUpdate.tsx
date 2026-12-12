import { useEffect, useState } from "react";
import { t as tr } from "./i18n";
import { errorText, request } from "./ipc";
import { Problem } from "./components";

export function ApplicationUpdate({ active }: { active: boolean }) {
  const [enabled, setEnabled] = useState(false);
  const [busy, setBusy] = useState(false);
  const [checked, setChecked] = useState(false);
  const [error, setError] = useState("");
  const [update, setUpdate] = useState<{version: string; notes?: string} | null>(null);
  useEffect(() => {
    let current = true;
    request("appUpdateEnabled").then(value => {
      if (current) setEnabled(value);
    }).catch(() => {});
    return () => { current = false; };
  }, []);
  if (!enabled) return null;
  async function check() {
    setBusy(true);
    setChecked(false);
    setError("");
    setUpdate(null);
    try {
      setUpdate(await request("checkAppUpdate"));
      setChecked(true);
    } catch (e) { setError(errorText(e)); }
    finally { setBusy(false); }
  }
  async function install() {
    if (!update) return;
    setBusy(true);
    setError("");
    try { await request("installAppUpdate", {version: update.version}); }
    catch (e) { setError(errorText(e)); }
    finally { setBusy(false); }
  }
  return <section className="panel settings-block section">
    <h2>{tr("Mises à jour de 4MAT")}</h2>
    <button className="secondary" disabled={busy} onClick={check}>{tr("Rechercher une mise à jour")}</button>
    {checked && !update && <p role="status">{tr("4MAT est à jour.")}</p>}
    {update && <div>
      <h3>4MAT {update.version}</h3>
      {update.notes && <p style={{whiteSpace: "pre-wrap"}}>{update.notes}</p>}
      <button className="primary" disabled={active || busy} onClick={install}>{tr("Installer et redémarrer")}</button>
      {active && <small>{tr("Attendez la fin des opérations en cours.")}</small>}
    </div>}
    {error && <Problem>{tr(error)}</Problem>}
  </section>;
}
