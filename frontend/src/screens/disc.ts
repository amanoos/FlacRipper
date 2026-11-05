// The Disc screen: which drives there are and what the disc in the chosen drive is. All text goes
// in as text (never as markup), so a name read from a drive or a disc cannot inject anything.

import type { DiscView, DriveView } from "../bridge";

/** A length in sectors as MM:SS:FF (75 frames to the second), the way CD tools write it. */
export function formatLength(sectors: number | null): string {
  if (sectors === null) return "unknown";
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(Math.floor(sectors / 4500))}:${pad(Math.floor(sectors / 75) % 60)}:${pad(sectors % 75)}`;
}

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

export function renderDrives(
  into: HTMLElement,
  drives: DriveView[],
  selected: string | null,
  onPick: (letter: string) => void,
): void {
  if (drives.length === 0) {
    into.replaceChildren(el("p", "No optical drive was found."));
    return;
  }
  const list = el("ul", undefined, { class: "drive-list" });
  for (const d of drives) {
    const name = [d.vendor, d.product, d.revision].filter((s) => s !== "").join(" ");
    const button = el("button", `${d.letter}: ${name || "unknown drive"}`, {
      type: "button",
      "aria-pressed": String(d.letter === selected),
    });
    button.addEventListener("click", () => onPick(d.letter));
    const item = el("li");
    item.append(button);
    list.append(item);
  }
  into.replaceChildren(list);
}

const STATE_TEXT: Record<DiscView["state"], string> = {
  audio: "Audio disc",
  mixed: "Mixed disc (audio and data tracks)",
  data: "Data disc: no audio tracks to rip",
};

export function renderDisc(into: HTMLElement, disc: DiscView): void {
  const audio = disc.tracks.filter((t) => t.is_audio).length;
  const table = el("table");
  table.append(el("caption", "Table of contents"));
  const head = el("thead");
  const headRow = el("tr");
  for (const name of ["Track", "Type", "Start sector", "Length"]) {
    headRow.append(el("th", name, { scope: "col" }));
  }
  head.append(headRow);
  const body = el("tbody");
  for (const t of disc.tracks) {
    const row = el("tr");
    row.append(
      el("td", String(t.number)),
      el("td", t.is_audio ? "audio" : "data"),
      el("td", String(t.start_lba)),
      el("td", formatLength(t.length_sectors)),
    );
    body.append(row);
  }
  table.append(head, body);
  into.replaceChildren(
    el("h3", STATE_TEXT[disc.state]),
    el("p", `${audio} audio track${audio === 1 ? "" : "s"} on the disc.`),
    table,
    el("p", disc.leadout_lba === null ? "Lead-out: unknown" : `Lead-out: sector ${disc.leadout_lba}`),
    el("p", disc.offset_note, { class: "note" }),
  );
}
