import { t as tr, translateNotice } from "./i18n";
import { cloneElement, useEffect, useId, useRef, useState, type HTMLAttributes, type ReactElement, type ReactNode } from "react";
import {
  Film,
  Music2,
  X,
  Inbox,
  TriangleAlert,
  LoaderCircle,
} from "lucide-react";
import { safeImage } from "./model";
import { convertFileSrc } from "@tauri-apps/api/core";
import { request } from "./ipc";
import type { Kind } from "./types";

export function Thumb({
  url,
  kind = "video",
  itemId,
  taskId,
  file,
}: {
  url?: string | null;
  kind?: Kind;
  itemId?: string;
  taskId?: string;
  file?: string | null;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [image, setImage] = useState<{key: string; src: string} | null>(null);
  const remote = safeImage(url);
  const key = JSON.stringify([itemId, taskId, remote, file]);
  const src = image?.key === key ? image.src : undefined;
  useEffect(() => {
    const element = ref.current;
    if (!element || (!remote && (!itemId || kind === "audio"))) return;
    let active = true;
    // On large catalogues only the rows entering the viewport request a thumbnail.
    const observer = new IntersectionObserver(entries => {
      if (!entries.some(entry => entry.isIntersecting)) return;
      observer.disconnect();
      void request("thumbnail", {url:remote, itemId, taskId}).then(path => {
        if (active && path) setImage({key, src:convertFileSrc(path)});
      }).catch(() => {});
    }, {rootMargin:"80px"});
    observer.observe(element);
    return () => {active = false; observer.disconnect();};
  }, [key, remote, itemId, taskId, kind]);
  return (
    <div ref={ref} className={"thumb " + kind}>
      {src ? (
        <img
          src={src}
          alt=""
          loading="lazy"
          decoding="async"
          onError={() => setImage(null)}
          referrerPolicy="no-referrer"
        />
      ) : kind === "video" ? (
        <Film aria-hidden="true" />
      ) : (
        <div className="audio-art" aria-hidden="true"><Music2 /></div>
      )}
    </div>
  );
}
export function IconButton({
  icon,
  label,
  onClick,
  disabled,
  active,
}: {
  icon: ReactNode;
  label: string;
  onClick: () => void;
  disabled?: boolean;
  active?: boolean;
}) {
  return (
    <button
      type="button"
      className={"icon-button" + (active ? " selected" : "")}
      title={label}
      aria-label={label}
      aria-pressed={active}
      onClick={onClick}
      disabled={disabled}
    >
      {icon}
    </button>
  );
}
export function Empty({
  icon = <Inbox />,
  title,
  body,
  children,
}: {
  icon?: ReactNode;
  title: string;
  body: string;
  children?: ReactNode;
}) {
  return (
    <div className="empty">
      <div className="empty-icon">{icon}</div>
      <h3>{title}</h3>
      <p>{body}</p>
      {children}
    </div>
  );
}
export function ErrorMessage({ text }: { text: string }) {
  const parts = text.match(/^([\s\S]+?)\s+\(([^()]+, code -?\d+)\)\.?$/);
  if (!parts) return <>{translateNotice(text)}</>;
  return <>{translateNotice(parts[1])}.<details className="error-details"><summary>{tr("Détails techniques")}</summary><code>{parts[2]}</code></details></>;
}
export function Problem({ children }: { children: ReactNode }) {
  return (
    <div className="problem" role="alert">
      <TriangleAlert size={17} />
      <div>{typeof children === "string" ? <ErrorMessage text={children}/> : children}</div>
    </div>
  );
}
export function Busy({ children }: { children: ReactNode }) {
  return (
    <div className="busy" role="status">
      <LoaderCircle className="spin" size={17} />
      {children}
    </div>
  );
}
export function Modal({
  title,
  children,
  onClose,
}: {
  title: string;
  children: ReactNode;
  onClose: () => void;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current!;
    dialog.showModal();
    return () => dialog.close();
  }, []);
  return (
    <dialog
      className="dialog"
      ref={ref}
      aria-label={title}
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
    >
      <header>
        <h2>{title}</h2>
        <IconButton icon={<X />} label={tr("Fermer")} onClick={onClose} />
      </header>
      {children}
    </dialog>
  );
}
export function Field({
  name,
  children,
  hint,
}: {
  name: string;
  children: ReactElement<HTMLAttributes<HTMLElement>>;
  hint?: string;
}) {
  const id = useId();
  const descriptionId = hint ? id + "-hint" : undefined;
  return (
    <div className="field">
      <label htmlFor={id}>{name}</label>
      {cloneElement(children, { id, "aria-describedby": descriptionId })}
      {hint && <small id={descriptionId}>{hint}</small>}
    </div>
  );
}
