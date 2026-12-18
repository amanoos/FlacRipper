// The Rip screen: the few choices that matter, the confirmation of any request the rip would send,
// live progress with Cancel, and the result. The page decides nothing about the rip: every status
// and the disc's state arrive from the engine already worded, and are shown as they came. All text
// goes in as text, never as markup.

import { renderActivity } from "./activity";
import { isInlinePicture } from "./art";
import { TimingPanel, formatDuration } from "./timing";
import type {
  FinishedEvent,
  JobEvent,
  RipOptions,
  RipPlanView,
  StoppedEvent,
} from "../bridge";

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  text?: string,
  attrs: Record<string, string> = {},
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (text !== undefined) node.textContent = text;
  for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, v);
  return node;
}

function button(text: string, onClick: () => void, primary = false): HTMLButtonElement {
  const b = el("button", text, { type: "button", class: primary ? "primary" : "secondary" });
  b.addEventListener("click", onClick);
  return b;
}

function checkbox(id: string, label: string, checked: boolean): HTMLElement[] {
  const box = el("input", undefined, { id, type: "checkbox" });
  box.checked = checked;
  return [box, el("label", label, { for: id, class: "inline" })];
}

export function renderRipOptions(
  into: HTMLElement,
  canStart: boolean,
  onStart: (options: RipOptions) => void,
  onScanChange: (scan: boolean) => void = () => {},
): void {
  const form = el("form");
  const level = el("select", undefined, { id: "opt-level" });
  for (let n = 0; n <= 8; n++) {
    const option = el("option", n === 8 ? "8 (smallest files)" : String(n), { value: String(n) });
    if (n === 8) option.selected = true;
    level.append(option);
  }
  const row = (...nodes: HTMLElement[]) => {
    const div = el("div", undefined, { class: "option" });
    div.append(...nodes);
    return div;
  };
  const submit = el("button", "Rip this disc", { type: "submit" });
  submit.disabled = !canStart;
  form.append(
    el("label", "FLAC compression level", { for: "opt-level" }),
    level,
    row(...checkbox("opt-cover", "Front cover (a saved one, else from the Cover Art Archive when names are chosen)", true)),
    row(...checkbox("opt-cue", "CUE sheet", true)),
    row(...checkbox("opt-scan", "Read the sub-channel for pre-gaps and ISRCs", true)),
    submit,
  );
  // The scan changes how long the rip takes, so the page asks the engine for a new estimate.
  (form.querySelector("#opt-scan") as HTMLInputElement).addEventListener("change", (event) =>
    onScanChange((event.target as HTMLInputElement).checked),
  );
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    const checked = (id: string) => (form.querySelector(`#${id}`) as HTMLInputElement).checked;
    onStart({
      flac_level: Number(level.value),
      cover: checked("opt-cover"),
      cue: checked("opt-cue"),
      subchannel: checked("opt-scan"),
    });
  });
  into.replaceChildren(form);
}

/** The confirmation before a rip that would send a request, with any notes about what it will do. */
export function renderRipPlan(
  into: HTMLElement,
  plan: RipPlanView,
  onConfirm: () => void,
  onCancel: () => void,
): void {
  const parts: HTMLElement[] = [el("h3", "Start the rip?")];
  if (plan.requests.length > 0) {
    const list = el("ul");
    for (const r of plan.requests) list.append(el("li", `${r.host}: ${r.purpose}`));
    parts.push(el("p", "These requests would be sent, and nothing else:"), list);
  }
  for (const note of plan.notes) parts.push(el("p", note, { class: "note" }));
  parts.push(
    button(plan.requests.length > 0 ? "Send these requests and start" : "Start", onConfirm, true),
    button("Cancel", onCancel),
  );
  into.replaceChildren(...parts);
}

interface Row {
  bar: HTMLProgressElement;
  phase: HTMLElement;
}

/** Live progress of a running rip, fed with the engine's events. */
export class ProgressView {
  private readonly rows = new Map<number, Row>();
  private readonly list = el("ul", undefined, { class: "tracks" });
  private readonly stepLine = el("p", "", { class: "note", role: "status" });
  private readonly overall = el("p", "Overall: 0%", { class: "overall" });
  private readonly timing: TimingPanel;
  private readonly coverBox = el("div", undefined, { class: "cover-box" });

  constructor(into: HTMLElement, onCancel: () => void) {
    const timingBox = el("div", undefined, { class: "timing-box" });
    this.timing = new TimingPanel(timingBox);
    into.replaceChildren(
      el("h3", "Ripping"),
      this.overall,
      timingBox,
      this.coverBox,
      this.list,
      this.stepLine,
      button("Cancel the rip", onCancel),
    );
  }

  /** How far through the whole disc, from 0 to 1, as worked out from the engine's own counts. */
  setOverall(fraction: number): void {
    const f = Number.isFinite(fraction) ? Math.min(1, Math.max(0, fraction)) : 0;
    this.overall.textContent = `Overall: ${Math.floor(f * 100)}%`;
  }

  /**
   * The front cover that came back from the lookup, shown with a plain line saying so. Called only
   * after the engine's cover step finished and handed over a picture; anything that is not an
   * inline picture shows nothing.
   */
  showCover(url: string | null): void {
    if (!isInlinePicture(url)) {
      this.coverBox.replaceChildren();
      return;
    }
    const img = el("img", undefined, {
      class: "cover-received",
      alt: "Front cover received from the Cover Art Archive",
    });
    img.setAttribute("src", url);
    const panel = el("div", undefined, { class: "cover-panel" });
    panel.append(img, el("p", "Cover received from the Cover Art Archive.", { class: "note" }));
    this.coverBox.replaceChildren(panel);
  }

  handle(event: JobEvent): void {
    switch (event.event) {
      case "track_start": {
        const bar = el("progress", undefined, { max: String(event.sectors), value: "0" });
        const phase = el("span", "starting", { class: "phase" });
        const item = el("li");
        item.append(el("span", `Track ${event.track}`, { class: "name" }), bar, phase);
        this.list.append(item);
        this.rows.set(event.track, { bar, phase });
        break;
      }
      case "progress": {
        const row = this.rows.get(event.track);
        if (!row) return;
        row.bar.max = Math.max(event.total, 1);
        row.bar.value = event.done;
        const percent = Math.floor((event.done * 100) / Math.max(event.total, 1));
        row.phase.textContent = `pass ${event.pass}: ${percent}%`;
        break;
      }
      case "retry": {
        const row = this.rows.get(event.track);
        if (row) row.phase.textContent = `re-reading sector ${event.lba}`;
        break;
      }
      case "encoding": {
        const row = this.rows.get(event.track);
        if (row) row.phase.textContent = "encoding to FLAC and checking the file";
        break;
      }
      case "track_done": {
        const row = this.rows.get(event.track);
        if (row) {
          row.bar.value = row.bar.max;
          row.phase.textContent = `done: ${event.status}`;
        }
        break;
      }
      case "step":
        this.stepLine.textContent = `${event.name}: ${event.state}${event.detail ? ` (${event.detail})` : ""}`;
        break;
      case "note":
        this.stepLine.textContent = event.text;
        break;
      case "eta":
        this.timing.update(event);
        break;
      default:
        break;
    }
  }
}

export function renderResult(
  into: HTMLElement,
  result: FinishedEvent,
  onOpenFolder: () => void,
  coverUrl: string | null = null,
): void {
  const table = el("table");
  table.append(el("caption", "Tracks"));
  const head = el("thead");
  const headRow = el("tr");
  for (const name of ["Track", "Status", "FLAC file check", "Database match", "File"]) {
    headRow.append(el("th", name, { scope: "col" }));
  }
  head.append(headRow);
  const body = el("tbody");
  for (const t of result.tracks) {
    const row = el("tr");
    row.append(
      el("td", String(t.number)),
      el("td", t.status),
      el("td", t.flac_check),
      el("td", t.database_match ? "yes" : "no"),
      el("td", t.file),
    );
    body.append(row);
  }
  table.append(head, body);

  const steps = el("ul");
  for (const s of result.steps) steps.append(el("li", `${s.name}: ${s.outcome}. ${s.detail}`));
  const details = el("details");
  details.append(el("summary", "What each step did"), steps);

  const failed = result.failed_tracks ?? [];
  const failedList = el("ul");
  for (const f of failed) failedList.append(el("li", `Track ${f.number}: ${f.reason}`));
  const parts: HTMLElement[] = [
    el("h3", result.state_text),
    ...(result.run_text ? [el("p", result.run_text, { class: "cancelled" })] : []),
    ...(failed.length > 0
      ? [el("h4", failed.length === 1 ? "1 track failed" : `${failed.length} tracks failed`), failedList]
      : []),
    el("p", `Took ${formatDuration(result.took_seconds)}.`, { class: "took" }),
    el("p", result.note, { class: "note" }),
    table,
    el(
      "p",
      result.offset_validated
        ? "The drive's validated offset was applied."
        : "No validated offset was applied (the drive's native alignment).",
      { class: "note" },
    ),
  ];
  if (result.album_dir) {
    parts.push(el("p", `Folder: ${result.album_dir}`), button("Open folder", onOpenFolder, true));
  }
  if (result.summary_path) parts.push(el("p", `Disc summary: ${result.summary_path}`, { class: "note" }));
  const activity = renderActivity(result.activity);
  if (activity) parts.push(activity);
  parts.push(details);
  const main = el("div", undefined, { class: "result-main" });
  main.append(...parts);
  const grid = el("div", undefined, { class: "result-grid" });
  if (isInlinePicture(coverUrl)) {
    const img = el("img", undefined, { class: "cover", alt: "Album cover" });
    img.setAttribute("src", coverUrl);
    grid.append(img);
  }
  grid.append(main);
  into.replaceChildren(grid);
}

export function renderStopped(into: HTMLElement, stopped: StoppedEvent): void {
  const heading =
    stopped.kind === "needs_choice"
      ? "Nothing was ripped: a choice is needed"
      : "The rip stopped";
  const parts = [el("h3", heading), el("p", stopped.message)];
  if (stopped.kind === "needs_choice") {
    parts.push(
      el(
        "p",
        "Nothing was replaced. Move the existing files or choose another output folder in Settings, then try again.",
        { class: "note" },
      ),
    );
  }
  into.replaceChildren(...parts);
}
