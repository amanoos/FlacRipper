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
  index: number;
  approximate: boolean;
  release_id: string;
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

  /** Called with each reply text from the engine. Anything it does not recognise is ignored. */
  receive(text: string): void {
    let message: unknown;
    try {
      message = JSON.parse(text);
    } catch {
      return;
    }
    if (typeof message !== "object" || message === null) return;
    const m = message as Record<string, unknown>;
    if (m["v"] !== PROTOCOL_VERSION || typeof m["id"] !== "number") return;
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
