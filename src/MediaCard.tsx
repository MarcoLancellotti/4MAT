import { sourceLabel } from "./model";
import { useEffect, useState } from "react";
import {
  ArrowDownToLine,
  AudioLines,
  ChevronDown,
  Film,
  FolderOpen,
  Layers3,
} from "lucide-react";
import { Field, Problem, Thumb } from "./components";
import { Playlist } from "./Playlist";
import { bytes, duration, hasAudio, hasVideo, heights, trackKey, trackTitle } from "./model";
import { errorText, request, type OutputPreview } from "./ipc";
import { t as tr } from "./i18n";
import type {
  AudioFormat,
  Kind,
  Media,
  Spec,
  VideoFormat,
  VideoProfile,
} from "./types";

export interface OutputOptions {
  kind: Kind;
  profile: VideoProfile;
  audio: AudioFormat;
  destination: string;
}
type Props = {
  media: Media;
  options: OutputOptions;
  notify: (message: string) => void;
  refresh: () => Promise<void>;
};
const audioFormats: AudioFormat[] = ["mp3", "m4a", "wav", "flac"];
function allowedContainers(
  media: Media,
  height: number | null,
  language: string | null,
  audioTrack: string,
): VideoFormat[] {
  if (media.entries) return ["mp4", "mkv", "webm"];
  const video = media.formats.filter(
    (f) => hasVideo(f) && (!height || f.height === height),
  );
  const audio = media.formats.filter(
    (f) => hasAudio(f) && (!language || f.language === language) && (!audioTrack || trackKey(f) === audioTrack),
  );
  const allowsAudio = (pattern: RegExp) =>
    !media.formats.some(hasAudio) ||
    audio.some((f) => pattern.test(f.acodec || ""));
  return [
    ...(video.some((f) =>
      /^(?:avc|h264|hevc|hev1|hvc1|h265|av01|av1|vp0?9|mpeg4|mp4v)/i.test(
        f.vcodec || "",
      ),
    ) && allowsAudio(/^(aac|mp4a|mp3|ac-?3|e-?ac-?3|ec-3|alac|opus|flac)/i)
      ? ["mp4" as const]
      : []),
    "mkv",
    ...(video.some((f) => /^(vp0?[89]|av0?1)/i.test(f.vcodec || "")) &&
    allowsAudio(/^(opus|vorbis)/i)
      ? ["webm" as const]
      : []),
  ];
}
export function MediaCard({ media, options, notify, refresh }: Props) {
  const isList = !!media.entries;
  const video = isList || media.formats.some(hasVideo);
  const audio = isList || media.formats.some(hasAudio);
  const [kind, setKind] = useState<Kind>(
    (options.kind === "video" && video) || !audio ? "video" : "audio",
  );
  const [profile, setProfile] = useState(options.profile);
  const [container, setContainer] = useState<VideoFormat>("mkv");
  const [audioFormat, setAudioFormat] = useState(options.audio);
  const [height, setHeight] = useState<number | null>(null);
  const [language, setLanguage] = useState<string | null>(null);
  const [audioTrack, setAudioTrack] = useState("");
  const [bitrate, setBitrate] = useState(192);
  const [bitDepth, setBitDepth] = useState<16 | 24>(16);
  const [compression, setCompression] = useState(5);
  const [dest, setDest] = useState("");
  const [duplicate, setDuplicate] = useState<"skip" | "copy">("skip");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const languages = [
    ...new Set(
      media.formats
        .filter(hasAudio)
        .map((f) => f.language)
        .filter((s): s is string => !!s),
    ),
  ];
  const tracks = new Map(
    media.formats.filter(f => hasAudio(f) && (!language || f.language === language))
      .map(f => [trackKey(f), f]),
  );
  const usable = allowedContainers(media, height, language, audioTrack);
  const unavailable = kind === "video" && profile === "source" && !usable.includes(container);
  const format =
    kind === "audio"
      ? audioFormat
      : profile === "compatible"
        ? "mp4"
        : container;
  const actualDir = dest || options.destination;
  const [preview, setPreview] = useState<OutputPreview | null>(null);
  useEffect(() => {
    let active = true;
    setPreview(null);
    if (!isList && !unavailable) {
      request("outputPreview", { media, spec: {kind, format, profile, height, language, audioTrack} })
        .then(value => { if (active) setPreview(value); })
        .catch(() => {});
    }
    return () => { active = false; };
  }, [media, kind, format, profile, height, language, audioTrack, isList, unavailable]);
  async function enqueue(
    item: Media,
    index?: number,
    collection?: string,
    numbered?: boolean,
    batchId?: string,
  ) {
    const spec: Spec = {
      media: item,
      url: item.url,
      kind,
      format,
      height: kind === "video" ? height : null,
      language,
      profile,
      bitrate,
      destination: actualDir,
      index,
      collection,
      numbered,
      ...(!isList && audioTrack ? { audioTrack } : {}),
      ...(format === "wav" ? { bitDepth } : {}),
      ...(format === "flac" ? { compression } : {}),
      ...(isList
        ? { groupId: batchId, groupTitle: media.title }
        : {}),
    };
    const result = await request("enqueue", { spec, duplicate });
    await refresh();
    return !result.skipped;
  }
  async function add() {
    setBusy(true);
    setError("");
    try {
      const added = await enqueue(media);
      notify(
        added
          ? "Téléchargement ajouté à la file."
          : "Ce média figure déjà dans la file ou la bibliothèque avec cette sortie. Doublon ignoré.",
      );
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <article className="panel media-card">
      <header className="media-head">
        <Thumb url={media.thumbnail} kind={kind} />
        <div className="grow clip">
          <div className="meta">
            {sourceLabel(media)}
            {media.author ? " · " + media.author : ""}
          </div>
          <h3>{media.title}</h3>
          <div className="meta">
            {isList ? (
              <>
                <Layers3 size={13} />{tr("Collection")}</>
            ) : (
              <>
                {duration(media.duration)}
                {video && !audio && (" " + tr("· Aucune piste audio"))}
              </>
            )}
          </div>
        </div>
      </header>
      <div className="media-body">
        <div className="option-line">
          <div className="segmented" aria-label={tr("Type de fichier")}>
            <button
              aria-pressed={kind === "video"}
              disabled={!video}
              onClick={() => setKind("video")}
            >
              <Film />{tr("Vidéo")}</button>
            <button
              aria-pressed={kind === "audio"}
              disabled={!audio}
              onClick={() => setKind("audio")}
            >
              <AudioLines />{tr("Audio")}</button>
          </div>
        </div>
        <div className="form-grid">
          {kind === "video" ? (
            <>
              <Field name={tr("Profil")}>
                <select
                  value={profile}
                  onChange={(e) => setProfile(e.target.value as VideoProfile)}
                >
                  <option value="compatible">{tr("MP4 compatible")}</option>
                  <option value="source">{tr("Qualité source")}</option>
                </select>
              </Field>
              {profile === "source" && (
                <Field name={tr("Conteneur")}>
                  <select
                    value={container}
                    onChange={(e) =>
                      setContainer(e.target.value as VideoFormat)
                    }
                  >
                    {unavailable && <option disabled value={container}>{container.toUpperCase()}{" "}{tr("indisponible")}</option>}
                    {usable.map((v) => (
                      <option key={v} value={v}>
                        {v.toUpperCase()}
                      </option>
                    ))}
                  </select>
                </Field>
              )}
              <Field name={tr("Résolution")}>
                <select
                  value={height || ""}
                  onChange={(e) =>
                    setHeight(e.target.value ? Number(e.target.value) : null)
                  }
                >
                  <option value="">{tr("Meilleure qualité disponible")}</option>
                  {heights(media).map((h) => (
                    <option key={h} value={h}>
                      {h}p
                    </option>
                  ))}
                </select>
              </Field>
            </>
          ) : (
            <>
              <Field name={tr("Format audio")}>
                <select
                  value={audioFormat}
                  onChange={(e) =>
                    setAudioFormat(e.target.value as AudioFormat)
                  }
                >
                  {audioFormats.map((f) => (
                    <option value={f} key={f}>
                      {f.toUpperCase()}
                    </option>
                  ))}
                </select>
              </Field>
              {["mp3", "m4a"].includes(audioFormat) && (
                <Field name={tr("Débit cible")}>
                  <select
                    value={bitrate}
                    onChange={(e) => setBitrate(Number(e.target.value))}
                  >
                    {[96, 128, 192, 256, 320].map((v) => (
                      <option key={v} value={v}>
                        {v} kbit/s
                      </option>
                    ))}
                  </select>
                </Field>
              )}
              {audioFormat === "wav" && (
                <Field name={tr("Profondeur PCM")}>
                  <select value={bitDepth} onChange={(e) => setBitDepth(Number(e.target.value) as 16 | 24)}>
                    <option value={16}>16 bits</option><option value={24}>24 bits</option>
                  </select>
                </Field>
              )}
              {audioFormat === "flac" && (
                <Field name={tr("Compression FLAC")} hint={tr("Un niveau élevé privilégie la taille du fichier au prix d’un traitement plus long.")}>
                  <select value={compression} onChange={(e) => setCompression(Number(e.target.value))}>
                    {Array.from({ length: 13 }, (_, level) => <option key={level} value={level}>{level}{level === 5 ? (" " + tr("(par défaut)")) : ""}</option>)}
                  </select>
                </Field>
              )}
            </>
          )}
          {languages.length > 0 && (
            <Field name={tr("Langue audio")}>
              <select
                value={language || ""}
                onChange={(e) => {
                  const lang = e.target.value || null;
                  if (lang && tracks.get(audioTrack)?.language !== lang) setAudioTrack("");
                  setLanguage(lang);
                }}
              >
                <option value="">{tr("Automatique")}</option>
                {languages.map((l) => (
                  <option key={l}>{l}</option>
                ))}
              </select>
            </Field>
          )}
        </div>
        {!isList && !unavailable && <div className="output-summary" aria-live="polite">
          <strong>{format.toUpperCase()}</strong>
          {preview?.height && <span>{preview.width ? preview.width + " × " + preview.height : preview.height + "p"}</span>}
          {preview && <span>{preview.size ? tr("{size} à télécharger", {size:(preview.estimated ? "≈ " : "") + bytes(preview.size)}) : tr("Taille inconnue")}</span>}
          {preview?.conversion && <span>{tr("Conversion nécessaire")}</span>}
        </div>}
        <details className="details">
          <summary>{tr("Options et détails des pistes")}<ChevronDown size={14} /></summary>
          <div>
        <p className="help">
          {kind === "video"
            ? profile === "compatible"
              ? tr("Sortie H.264 et AAC. Les pistes qui le nécessitent seront converties.")
              : tr("Les pistes compatibles sont conservées dans le conteneur choisi.")
            : format === "wav" || format === "flac"
              ? tr("La qualité audio reste limitée à celle de la source.")
              : tr("L’audio sera préparé au format et au débit choisis.")}
        </p>
            {!isList && tracks.size > 0 && (
              <Field name={tr("Piste audio")}>
                <select value={audioTrack} onChange={(e) => setAudioTrack(e.target.value)}>
                  <option value="">{tr("Automatique")}</option>
                  {[...tracks].map(([key, stream]) => <option key={key} value={key}>{trackTitle(stream)}</option>)}
                </select>
              </Field>
            )}
            <Field name={tr("Si le fichier existe déjà")}>
              <select
                value={duplicate}
                onChange={(e) =>
                  setDuplicate(e.target.value as typeof duplicate)
                }
              >
                <option value="skip">{tr("Ignorer le doublon")}</option>
                <option value="copy">{tr("Télécharger une nouvelle copie")}</option>
              </select>
            </Field>
            {!isList && (
              <div className="stream-table">
                <table>
                  <caption>{tr("Pistes proposées par la source")}</caption>
                  <thead>
                    <tr>
                      <th>{tr("Piste")}</th>
                      <th>{tr("Codecs")}</th>
                      <th>{tr("Qualité")}</th>
                      <th>{tr("Taille")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {media.formats.map((f, i) => (
                      <tr key={f.id + i}>
                        <td>
                          {hasVideo(f)
                            ? hasAudio(f)
                              ? tr("Combinée")
                              : tr("Vidéo")
                            : tr("Audio")}
                        </td>
                        <td>
                          {[hasVideo(f) && f.vcodec, hasAudio(f) && f.acodec]
                            .filter(Boolean)
                            .join(" / ")}
                        </td>
                        <td>
                          {[
                            f.height && f.height + "p",
                            f.fps && f.fps + " i/s",
                            f.language,
                          ]
                            .filter(Boolean)
                            .join(" · ") || "—"}
                        </td>
                        <td>
                          {f.estimated && f.size ? "≈ " : ""}
                          {bytes(f.size)}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </div>
        </details>
        {unavailable && <Problem>{tr("Le conteneur demandé est indisponible pour ces pistes. Choisissez un autre conteneur ou une autre résolution.")}</Problem>}
        {error && <Problem>{error}</Problem>}
        <div className="media-foot">
          <button
            className="destination"
            title={actualDir}
            onClick={async () => {
              try {
                const d = await request("chooseDir");
                if (d) setDest(d);
              } catch (e) {
                setError(errorText(e));
              }
            }}
          >
            <FolderOpen size={16} />
            <span>{actualDir || tr("Choisir un dossier")}</span>
          </button>
          {!isList && (
            <button
              className="primary"
              disabled={busy || unavailable || (!video && !audio)}
              onClick={add}
            >
              <ArrowDownToLine size={16} />
              {busy ? tr("Ajout…") : tr("Télécharger en {format}", {format: format.toUpperCase()})}
            </button>
          )}
        </div>
        {isList && <Playlist media={media} enqueue={enqueue} disabled={busy} />}
      </div>
    </article>
  );
}
