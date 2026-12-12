import { useEffect, useRef, useState } from "react";
import { CheckCircle2, Download, ExternalLink, FolderOpen, ShieldCheck } from "lucide-react";
import { request } from "./ipc";
import { Modal } from "./components";
import { t as tr } from "./i18n";
import { kitMeter, packageVolume, type KitProgress } from "./kitProgress";
import { bytes } from "./model";

export type Kit = {
  ready: boolean;
  remaining: number;
  missing: number[];
  packages: {name: string; version:string; origin:string; bytes:number; filename:string}[];
  repair: boolean;
  progress: KitProgress;
};
const stateError = "Impossible de lire l’état des outils. Réessayez ou relancez 4MAT.";
type Intent = {kit?:Kit; finish:(ok:boolean)=>void};
let ask: ((intent:Intent)=>void) | undefined;
let pending=false;

// Keep only the continuation in memory. The acquisition IPC never receives a media URL.
export async function ensureEngines() {
  if (pending) return false;
  pending=true;
  try {
    const kit=await request("engineSetupStatus");
    if (kit.ready) return true;
    return await new Promise<boolean>(finish=>ask ? ask({kit,finish}) : finish(false));
  } catch {
    return await new Promise<boolean>(finish=>ask ? ask({finish}) : finish(false));
  }
  finally {pending=false}
}

export function EngineSetup(){
  const [intent,setIntent]=useState<Intent>();
  useEffect(()=>{ask=setIntent;return ()=>{ask=undefined}},[]);
  if (!intent) return null;
  const finish=(ok:boolean)=>{setIntent(undefined);intent.finish(ok)};
  if (!intent.kit) return <Modal title={tr("Vérification")} onClose={()=>finish(false)}>
    <section className="kit">
      <p role="alert">{tr(stateError)}</p>
      <div className="kit-actions"><button className="secondary" onClick={()=>finish(false)}>{tr("Plus tard")}</button></div>
    </section>
  </Modal>;
  return <Panel initial={intent.kit} done={finish}/>;
}

function Panel({initial,done}:{initial:Kit;done:(ok:boolean)=>void}){
  const [kit,setKit]=useState(initial);
  const [busy,setBusy]=useState(false);
  const [local,setLocal]=useState(false);
  const [message,setMessage]=useState("");
  const active=useRef(false);
  const attempt=useRef(0);
  const success=useRef(false);
  const {packages,progress}=kit;
  const [missing,setMissing]=useState(initial.missing);
  const remaining=missing.reduce((n,size)=>n+size,0);
  const resumable=missing.some((n,i)=>n>0&&n<packages[i].bytes);
  const meter=kitMeter(progress,packages.map(p=>p.bytes),missing);
  const repair=initial.repair;
  const phase=progress.phase==="download"?"Téléchargement":progress.phase==="import"?"Import local":
    progress.phase==="extract"?"Extraction":progress.phase==="activate"?"Activation":
    progress.phase==="connect"?"Connexion…":"Vérification";
  const close=()=> {
    if(success.current) return;
    if(active.current){void request("engineSetupCancel").catch(()=>setMessage(stateError)); return}
    done(false);
  };
  async function begin(){
    if(active.current) return;
    active.current=true;
    const run=++attempt.current;
    setKit(k=>({...k,progress:{...k.progress,phase:"prepare"}}));
    setBusy(true);setMessage("");
    let polling=false;
    const id=setInterval(async()=>{
      if(polling)return;
      polling=true;
      try{
        const update=await request("engineSetupStatus");
        if (run===attempt.current && active.current && !success.current) {
          setKit(update);
          setMessage("");
        }
      } catch {
        if (run===attempt.current && active.current && !success.current) setMessage(stateError);
      }
      finally {polling=false}
    },160);
    try{
      await request(local?"engineSetupImport":"engineSetupInstall");
      const result=await request("engineSetupStatus").catch(()=>{throw "status"});
      if(!result.ready)throw "integrity";
      success.current=true;setMessage("");
      setKit(result);
      setTimeout(()=>done(true),950);
    }catch(error){
      active.current=false;
      try{
        const updated=await request("engineSetupStatus");
        if (updated.ready) {
          success.current=true;setMessage("");setKit(updated);
          setTimeout(()=>done(true),950);
          return;
        }
        setKit(updated);
        if(updated.missing.length===updated.packages.length)setMissing(updated.missing);
        if(updated.remaining===0)setLocal(false);
      }catch{error="status"}
      setMessage(error==="status"?stateError:error==="cancel"?"Installation annulée. Les fichiers vérifiés sont conservés.":
        error==="network"?"Connexion interrompue ou fournisseur indisponible. Réessayez ou utilisez les fichiers locaux.":
        error==="integrity"?"Vérification impossible. Aucun nouvel outil activé.":
        "Vérifiez les fichiers, les droits d’accès et l’espace disponible.");
      setBusy(false);
    }finally{clearInterval(id)}
  }
  return <Modal title={tr(repair?"Réparer les outils":"Préparer le premier téléchargement")} onClose={close}>
    <section className="kit">
      <p>{tr(repair?"4MAT réutilise les outils vérifiés et récupère uniquement les fichiers manquants ou endommagés.":"Pour analyser les liens et convertir les fichiers, 4MAT télécharge quatre outils gratuits auprès de leurs fournisseurs sur GitHub et les vérifie sur ce PC.")}</p>
      <div className="kit-list">
        {packages.map((p,i)=>{
          const volume=packageVolume(i,p.bytes,missing,progress,busy,kit.ready,!!meter);
          return <div className="kit-row" key={p.name}>
          <div><strong>{p.name}</strong> <small>{p.version}</small><small>{p.origin}</small></div>
          <span>{volume===null?"—":volume===0?tr("Vérifié"):bytes(volume)}</span>
          <button type="button" className="kit-link" aria-label={tr("Licence")+" · "+p.name}
            onClick={()=>void request("engineSetupLicense",{index:i}).catch(()=>setMessage("Connexion interrompue ou fournisseur indisponible. Réessayez ou utilisez les fichiers locaux."))}>
            {tr("Licence")} <ExternalLink size={12}/></button>
        </div>})}
      </div>
      {busy ? <div role="status" className="kit-status">
        {kit.ready?<strong><CheckCircle2 size={17}/>{tr("Outils vérifiés et prêts à utiliser.")}</strong>:
          <><div>{!["idle","prepare","activate"].includes(progress.phase)&&<><b>{packages[progress.index]?.name}</b> · </>}{tr(phase)}</div>
            {meter ? <><progress aria-label={tr(phase)} value={meter.value} max={meter.max}/>
              <small>{bytes(meter.value)} / {bytes(meter.max)}</small></> : <progress aria-label={tr(phase)}/>}</>}
      </div>:local?<div className="kit-local"><p>{tr("Choisissez le dossier contenant ces fichiers d’origine.")}</p>
        {packages.filter((_,i)=>missing[i]>0).map(p=><code key={p.filename}>{p.filename}</code>)}</div>:
        <div className="kit-note"><ShieldCheck size={18}/><div><b>{remaining===0?tr("Aucun téléchargement nécessaire."):tr("{size} à télécharger",{size:bytes(remaining)})}</b>{resumable&&<small>{tr("Volume estimé si la reprise est acceptée.")}</small>}<small>{tr("Votre lien reste sur ce PC pendant l’installation.")}</small></div></div>}
      {message&&<p role="alert">{tr(message)}</p>}
      {!kit.ready&&<div className="kit-actions">
        {!busy&&remaining>0&&<button className="kit-link" onClick={()=>{setLocal(!local);setMessage("")}}>
          {!local&&<FolderOpen size={15}/>}{local?tr("Retour"):tr("Utiliser des fichiers locaux")}</button>}
        <button className="secondary kit-later" onClick={close}>{busy?tr("Annuler"):tr("Plus tard")}</button>
        {!busy&&<button className="primary kit-confirm" onClick={begin}>
          {local?<FolderOpen size={16}/>:remaining===0?<ShieldCheck size={16}/>:<Download size={16}/>}{local?tr("Choisir le dossier"):message?tr("Réessayer"):remaining===0?tr("Vérifier"):repair?tr("Réparer les outils"):tr("Installer les outils")}</button>}
      </div>}
    </section>
  </Modal>;
}
