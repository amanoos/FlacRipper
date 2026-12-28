// The page's side of the protocol in docs/ipc-protocol.md. Requests are JSON with a version and an
// id; the engine answers each with exactly one reply carrying the same id. Nothing here decides
// anything about the disc or the rip: it only carries messages.

export const PROTOCOL_VERSION = 1;

export interface DriveView {
  letter: string;
  vendor: string;
  product: string;
  revision: string;
}

export interface TrackView {
  number: number;
  is_audio: boolean;
  start_lba: number;
  length_sectors: number | null;
}

export interface DiscView {
  state: "audio" | "mixed" | "data";
  tracks: TrackView[];
  leadout_lba: number | null;
  offset_note: string;
}

export interface SettingsView {
  out_dir: string;
  contact: string | null;
}

/** One drive's profile, as the engine reports it: what the drive advertises, never tested here. */
export interface ProfileView {
  key: string;
  vendor: string;
  product: string;
  revision: string;
  letter: string;
  profiled_utc: string;
  usable: boolean;
  reasons: string[];
  advertised: {
    cd_da_commands: boolean | null;
    c2_pointers: boolean | null;
    stream_accurate: boolean | null;
    cd_text: boolean | null;
    profiles: string[];
  };
  disc_check: { status: string; detail: string };
  /** The read offset the person set, in samples; null is the drive's native alignment. */
  offset: number | null;
  offset_validated: boolean;
  offset_note: string;
}

export interface ProfilesView {
  drives: ProfileView[];
}

export interface PlannedRequest {
  host: string;
  purpose: string;
}

/** What a lookup would send, shown to the person before anything is sent. */
export interface PlanView {
  requests: PlannedRequest[];
  contact_set: boolean;
}

export interface CandidateView {
  /** The number within its own source's list. */
  index: number;
  /** Which lookup found it, as `choose_names` takes it. */
  source: string;
  /** Where the names come from, in words for the person. */
  from: string;
  approximate: boolean;
  /** Null when the source of the names has no MusicBrainz release for them. */
  release_id: string | null;
  title: string;
  artist: string;
  date: string | null;
  country: string | null;
  barcode: string | null;
  labels: string[];
  format: string | null;
  disc: number;
  disc_total: number;
  track_count: number;
}

export interface ChosenView {
  album_path: string;
  title: string;
  artist: string;
  date: string | null;
  tracks: Array<{ number: number; title: string }>;
  note: string;
}

/** What a separate cover lookup would send, shown before anything is sent. */
export interface CoverPlanView {
  requests: PlannedRequest[];
  have_cover: boolean;
  notes: string[];
}

/** What a separate cover lookup came to: `saved`, `already_saved` or `none`, in the engine's words. */
export interface CoverFetchView {
  state: "saved" | "already_saved" | "none";
  detail: string;
  data_url: string | null;
}

/** A picture dropped on the window, checked by the engine and not yet kept. */
export interface StagedCoverView {
  data_url: string;
  media_type: string;
  width: number;
  height: number;
  bytes: number;
  has_current: boolean;
  current: string | null;
}

/** How long a rip is expected to take, for a clean disc, worked out by the engine. */
export interface EstimateView {
  sectors: number;
  read_seconds: number;
  encode_seconds: number;
  scan_seconds: number;
  total_seconds: number;
  basis: { kind: "history" | "typical"; samples: number | null };
  basis_words: string;
}

export interface EtaEvent {
  event: "eta";
  elapsed: number;
  remaining: number;
  estimating: boolean;
  speed_x: number | null;
  fraction: number;
}

export interface RipPlanView {
  estimate: EstimateView | null;
  requests: PlannedRequest[];
  uses_names: boolean;
  notes: string[];
}

export interface RipOptions {
  flac_level: number;
  cover: boolean;
  cue: boolean;
  subchannel: boolean;
}

export interface FinishedTrack {
  number: number;
  status: string;
  flac_ok: boolean;
  /** The engine's words for the FLAC file check: "passed", "FAILED" or "not run (...)". */
  flac_check: string;
  database_match: boolean;
  file: string;
}

/** What one track (or all of them) took, worked out by the engine. */
export interface ActivityRow {
  audio_seconds: number;
  read_seconds: number;
  encode_seconds: number;
  total_seconds: number;
  retries: number;
  /** Tenths of a CD multiple (82 is 8.2x); null when there was no reading time. */
  speed_tenths: number | null;
  pcm_bytes: number;
  /** The FLAC file's size; null when it could not be measured. */
  flac_bytes: number | null;
  /** The FLAC size as thousandths of the audio's size; null when unknown. */
  ratio_permille: number | null;
}

export interface ActivityReport {
  tracks: Array<ActivityRow & { number: number }>;
  total: ActivityRow;
}

/** The end of a rip that produced a disc summary. Every word of the state comes from the engine. */
export interface FinishedEvent {
  event: "finished";
  state: string;
  state_text: string;
  /** `completed`, `cancelled`, `timed_out` or `output_failed`, as the engine reports it. */
  run_status: string;
  /** The engine's sentence for a cancelled or timed-out run; null otherwise. */
  run_text: string | null;
  exit_code: number;
  summary_path: string | null;
  album_dir: string | null;
  tracks: FinishedTrack[];
  steps: Array<{ name: string; outcome: string; detail: string }>;
  requests: PlannedRequest[];
  offset_validated: boolean;
  took_seconds: number;
  note: string;
  /** What each finished track took; absent from an engine that does not measure it. */
  activity?: ActivityReport;
  /**
   * The tracks that did not come out, each with the engine's reason (given up on for time,
   * sectors that could not be read, a FLAC file that failed its check, never started because the
   * disc's time ran out). Empty when every track came out; absent from an older engine.
   */
  failed_tracks?: Array<{ number: number; reason: string }>;
}

export interface StoppedEvent {
  event: "stopped";
  kind: "needs_choice" | "failed";
  message: string;
}

/** The ripped discs under the output folder, the last ripped one first. */
export interface AlbumsView {
  albums: Array<{ id: string; name: string; tracks: number }>;
  unreadable: number;
}

export interface SoundProfilesView {
  /** `neutral`: the profile changes nothing. */
  profiles: Array<{ id: string; name: string; neutral: boolean }>;
  /** The person's own files that cannot be used, with the engine's reason. */
  invalid: Array<{ file: string; error: string }>;
  folder: string;
}

/** What an export would do, before it starts. */
export interface ExportPlanView {
  destination: string;
  tracks: number;
  replaces: boolean;
  missing_tracks: number[];
}

export interface ExportFinishedEvent {
  event: "export_finished";
  folder: string;
  profile: string;
  bits: number;
  tracks: Array<{ number: number; file: string }>;
  /** What is worth knowing about the result, in the engine's words. */
  notes: string[];
  took_seconds: number;
}

export interface ExportStoppedEvent {
  event: "export_stopped";
  kind: "cancelled" | "failed";
  message: string;
}

export type ExportEvent =
  | { event: "export_progress"; stage: string; track: number; track_percent: number; percent: number }
  | ExportFinishedEvent
  | ExportStoppedEvent;

export type JobEvent =
  | ExportEvent
  | { event: "track_start"; track: number; first_lba: number; last_lba: number; sectors: number }
  | { event: "progress"; track: number; pass: number; done: number; total: number }
  | { event: "retry"; track: number; lba: number }
  | { event: "encoding"; track: number }
  | { event: "step"; name: string; state: string; detail: string }
  | { event: "track_done"; track: number; status: string }
  | { event: "note"; text: string }
  | { event: "dropped" }
  | EtaEvent
  | FinishedEvent
  | StoppedEvent;

export interface Transport {
  post(message: string): void;
}

interface Pending {
  resolve: (value: unknown) => void;
  reject: (error: Error) => void;
  timer: ReturnType<typeof setTimeout>;
}

export class Bridge {
  private nextId = 1;
  private readonly pending = new Map<number, Pending>();

  constructor(
    private readonly transport: Transport,
    private readonly timeoutMs = 30_000,
  ) {}

  request<T>(type: string, fields: Record<string, unknown> = {}): Promise<T> {
    const id = this.nextId++;
    return new Promise<T>((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new Error(`no reply to ${type} within ${this.timeoutMs / 1000} s`));
      }, this.timeoutMs);
      this.pending.set(id, { resolve: resolve as (v: unknown) => void, reject, timer });
      this.transport.post(JSON.stringify({ ...fields, v: PROTOCOL_VERSION, id, type }));
    });
  }

  private readonly listeners: Array<(event: JobEvent) => void> = [];

  /** Be told of each event a running rip pushes (events carry no id). */
  onEvent(listener: (event: JobEvent) => void): void {
    this.listeners.push(listener);
  }

  /** Called with each reply or event text from the engine. Anything it does not recognise is ignored. */
  receive(text: string): void {
    let message: unknown;
    try {
      message = JSON.parse(text);
    } catch {
      return;
    }
    if (typeof message !== "object" || message === null) return;
    const m = message as Record<string, unknown>;
    if (m["v"] !== PROTOCOL_VERSION) return;
    if (typeof m["event"] === "string" && m["id"] === undefined) {
      for (const listener of this.listeners) listener(m as unknown as JobEvent);
      return;
    }
    if (typeof m["id"] !== "number") return;
    if (typeof m["ok"] !== "boolean") return;
    const entry = this.pending.get(m["id"]);
    if (!entry) return;
    this.pending.delete(m["id"]);
    clearTimeout(entry.timer);
    if (m["ok"]) {
      entry.resolve(m["result"]);
    } else {
      entry.reject(new Error(typeof m["error"] === "string" ? m["error"] : "the request failed"));
    }
  }
}
