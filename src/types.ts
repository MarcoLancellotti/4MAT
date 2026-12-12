export type Kind = "video" | "audio";
export type VideoProfile = "compatible" | "source";
export type VideoFormat = "mp4" | "mkv" | "webm";
export type AudioFormat = "mp3" | "m4a" | "wav" | "flac";
export type Theme = "system" | "dark" | "light";
export interface Stream {
  id: string;
  ext: string;
  vcodec: string | null;
  acodec: string | null;
  height?: number | null;
  fps?: number | null;
  language?: string | null;
  audioTrack?: string | null;
  audioLabel?: string | null;
  audioBitrate?: number | null;
  bitrate?: number | null;
  size?: number | null;
  estimated?: boolean;
}
export interface Entry {
  id: string;
  url: string;
  title: string;
  index: number;
  thumbnail?: string | null;
}
export interface Media {
  id: string;
  url: string;
  title: string;
  source: string;
  author?: string | null;
  duration?: number | null;
  thumbnail?: string | null;
  formats: Stream[];
  entries?: Entry[];
  page?: number;
  count?: number | null;
  hasMore?: boolean;
}
export interface Spec {
  media: Media;
  url: string;
  kind: Kind;
  format: VideoFormat | AudioFormat;
  height: number | null;
  language: string | null;
  audioTrack?: string;
  bitDepth?: 16 | 24;
  compression?: number;
  profile: VideoProfile;
  bitrate: number;
  destination: string;
  index?: number;
  collection?: string;
  groupId?: string;
  groupTitle?: string;
  numbered?: boolean;
}
export type State =
  | "waiting"
  | "downloading"
  | "analyzing"
  | "processing"
  | "paused"
  | "interrupted"
  | "cancelled"
  | "error"
  | "done";
export interface Task {
  id: string;
  spec: Spec;
  state: State;
  bytes: number;
  total?: number | null;
  percent?: number | null;
  attempt?: string;
  revision?: number;
  waitingForData?: boolean;
  track?: number | null;
  estimated?: boolean;
  speed?: number | null;
  eta?: number | null;
  detail?: string;
  path?: string;
  position: number;
}
export interface Item {
  id: string;
  title: string;
  source: string;
  url: string;
  path: string;
  format: string;
  kind: Kind;
  height?: number | null;
  size: number;
  duration?: number | null;
  thumbnail?: string | null;
  date: string;
  missing: boolean;
}
export interface Settings {
  interfaceLanguage?: import("./i18n").LanguageChoice;
  destination: string;
  naming: string;
  concurrency: number;
  processing: number;
  rateLimit: number;
  theme: Theme;
  videoProfile: VideoProfile;
  audioFormat: AudioFormat;
  closeBehavior: "ask" | "interrupt" | "background";
  notifications?: boolean;
}
export interface Snapshot {
  tasks: Task[];
  library: Item[];
  settings: Settings;
  defaultDir: string;
}
export interface Diagnostics {
  components: { name: string; version: string; ok: boolean }[];
  log: string[];
}
export type Op =
  | "pause"
  | "resume"
  | "cancel"
  | "retry"
  | "remove"
  | "up"
  | "down";
export type LibraryOp =
  | "open"
  | "folder"
  | "source"
  | "remove"
  | "delete"
  | "relocate"
  | "preview";
export type Page = "download" | "queue" | "library" | "settings";
