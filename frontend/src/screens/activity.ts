// The activity report of a finished rip: what each track took and how small its FLAC file came
// out. Every number is worked out by the engine from what it measured; this only words them.
// All text goes in as text, never as markup.

import type { ActivityReport, ActivityRow } from "../bridge";
import { formatDuration, formatRatio, formatSize, formatSpeed } from "./timing";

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

const COLUMNS = [
  "Track",
  "Audio",
  "Reading",
  "Read speed",
  "FLAC + check",
  "Total",
  "Re-reads",
  "Audio size",
  "FLAC size",
  "FLAC is",
];

function cells(label: string, r: ActivityRow): HTMLElement[] {
  return [
    el("td", label),
    el("td", formatDuration(r.audio_seconds)),
    el("td", formatDuration(r.read_seconds)),
    el("td", formatSpeed(r.speed_tenths)),
    el("td", formatDuration(r.encode_seconds)),
    el("td", formatDuration(r.total_seconds)),
    el("td", String(r.retries)),
    el("td", formatSize(r.pcm_bytes)),
    el("td", r.flac_bytes === null ? "-" : formatSize(r.flac_bytes)),
    el("td", formatRatio(r.ratio_permille)),
  ];
}

/** The table, or nothing when no track was timed (a rip stopped before its first track ended). */
export function renderActivity(report: ActivityReport | undefined): HTMLElement | null {
  if (!report || report.tracks.length === 0) return null;
  const table = el("table", undefined, { class: "activity" });
  table.append(el("caption", "Rip activity"));
  const head = el("tr");
  for (const name of COLUMNS) head.append(el("th", name, { scope: "col" }));
  const thead = el("thead");
  thead.append(head);
  const body = el("tbody");
  for (const t of report.tracks) {
    const row = el("tr");
    row.append(...cells(String(t.number), t));
    body.append(row);
  }
  const foot = el("tfoot");
  const total = el("tr");
  total.append(...cells("All", report.total));
  foot.append(total);
  table.append(thead, body, foot);
  const note = el(
    "p",
    "Reading is both passes and any re-reads; read speed is seconds of audio per second of reading. \"FLAC is\" is the file's size as a share of the audio it holds (lower is smaller). Sizes of files that could not be measured are left out.",
    { class: "note" },
  );
  const box = el("div", undefined, { class: "activity-report" });
  box.append(table, note);
  return box;
}
