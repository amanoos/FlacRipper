// The Names and Settings screens. Names come from MusicBrainz only after the person has seen
// exactly which requests will be sent and agreed. All text goes in as text, never as markup.

import type { CandidateView, ChosenView, PlanView, SettingsView } from "../bridge";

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

/** The confirmation: what would be sent and where. Nothing has been sent when this is shown. */
export function renderPlan(
  into: HTMLElement,
  plan: PlanView,
  onConfirm: () => void,
  onCancel: () => void,
): void {
  const list = el("ul");
  for (const r of plan.requests) {
    list.append(el("li", `${r.host}: ${r.purpose}`));
  }
  const parts: HTMLElement[] = [
    el("h3", "Look this disc up online?"),
    el("p", "These requests would be sent, and nothing else:"),
    list,
  ];
  if (plan.contact_set) {
    parts.push(
      el(
        "p",
        "MusicBrainz asks every program to identify itself, so the program's name and a contact web address (the project's page, or the contact you saved in Settings) go in the request header. No account or key is needed.",
        { class: "note" },
      ),
      button("Send these requests", onConfirm, true),
    );
  } else {
    parts.push(
      el(
        "p",
        "No contact is set. MusicBrainz asks every program to give one; enter yours under Settings first. Nothing will be sent until then.",
        { class: "note" },
      ),
    );
  }
  parts.push(button("Cancel", onCancel));
  into.replaceChildren(...parts);
}

function detail(c: CandidateView): string {
  const bits = [
    c.date,
    c.country,
    c.format,
    c.disc_total > 1 ? `disc ${c.disc} of ${c.disc_total}` : null,
    `${c.track_count} tracks`,
    c.barcode ? `barcode ${c.barcode}` : null,
  ].filter((s): s is string => s !== null && s !== "");
  return bits.join(" · ");
}

export function renderCandidates(
  into: HTMLElement,
  candidates: CandidateView[],
  onChoose: (index: number, candidate: CandidateView) => void,
  notes: string[] = [],
): void {
  const passedOver = notes.map((n) => el("p", n, { class: "note" }));
  if (candidates.length === 0) {
    into.replaceChildren(
      el(
        "p",
        "There is no release listed for this disc. That is normal: nobody may have added it yet.",
      ),
      ...passedOver,
    );
    return;
  }
  const list = el("ol", undefined, { class: "candidates" });
  for (const c of candidates) {
    const item = el("li");
    item.append(el("strong", `${c.artist} - ${c.title}`), el("div", detail(c)));
    item.append(el("div", `From ${c.from}`, { class: "note" }));
    if (c.labels.length > 0) item.append(el("div", c.labels.join(", "), { class: "note" }));
    if (c.approximate) {
      const named = c.from.endsWith("(by address)");
      const why = named
        ? "You named this release by its address: check that it is this disc."
        : c.source === "musicbrainz"
          ? "This is an approximate match: no medium carries this disc's ID."
          : "This is an approximate match from another source: check that it is this disc.";
      item.append(el("div", why, { class: "warning" }));
    }
    item.append(button("Use this release", () => onChoose(c.index, c), true));
    list.append(item);
  }
  into.replaceChildren(
    el("h3", `${candidates.length} release${candidates.length === 1 ? "" : "s"} listed`),
    list,
    ...passedOver,
  );
}

/** A button under the names that asks the next source about the disc. */
export function appendTryOtherSources(into: HTMLElement, onTry: () => void): void {
  into.append(
    el(
      "p",
      "Not the right release? Another source can be asked: one request to db.cue.tools with this disc's table of contents.",
      { class: "note" },
    ),
    button("Try other sources", onTry),
  );
}

/**
 * The search by album name, added under the list when the disc's own lookup found nothing (or
 * the search found nothing). Pressing Search is the person's go-ahead for the one request it
 * names; the note says what that request holds.
 */
export function appendSearchForm(into: HTMLElement, onSearch: (text: string) => void): void {
  const form = el("form", undefined, { class: "name-search" });
  const input = el("input", undefined, {
    id: "name-search-text",
    type: "text",
    name: "album",
    autocomplete: "off",
    maxlength: "120",
    placeholder: "Part of the album name, e.g. Symphony No. 5",
  });
  form.append(
    el("label", "Search MusicBrainz by album name", { for: "name-search-text" }),
    input,
    el(
      "p",
      "Pressing Search sends one request to musicbrainz.org with the words you typed (every word must be in the title, the last may be only its start) and this disc's number of tracks. Choosing a result asks once more for that release's track list. Nothing else about the disc is sent.",
      { class: "note" },
    ),
    el("button", "Search", { type: "submit", class: "primary" }),
  );
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    const text = input.value.trim();
    if (text !== "") onSearch(text);
  });
  into.append(form);
}

/**
 * The release address field, shown in every names step. Pressing the button is the person's
 * go-ahead for the one request it names; only the release's ID is taken from what was pasted.
 */
export function appendReleaseForm(into: HTMLElement, onLookup: (text: string) => void): void {
  const form = el("form", undefined, { class: "name-search" });
  const input = el("input", undefined, {
    id: "release-address-text",
    type: "text",
    name: "release",
    autocomplete: "off",
    maxlength: "300",
    placeholder: "https://musicbrainz.org/release/...",
  });
  form.append(
    el("label", "MusicBrainz release address", { for: "release-address-text" }),
    input,
    el(
      "p",
      "Found the right release on musicbrainz.org? Paste its address (or just its ID). Pressing the button sends one request to musicbrainz.org for that release, built from its ID alone: nothing else you pasted and nothing about the disc is sent. Using the release sends nothing more.",
      { class: "note" },
    ),
    el("button", "Look up this release", { type: "submit", class: "primary" }),
  );
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    const text = input.value.trim();
    if (text !== "") onLookup(text);
  });
  into.replaceChildren(form);
}

export function renderChosen(into: HTMLElement, chosen: ChosenView): void {
  const list = el("ol");
  for (const t of chosen.tracks) list.append(el("li", t.title));
  into.replaceChildren(
    el("h3", `${chosen.artist} - ${chosen.title}`),
    list,
    el("p", chosen.note, { class: "note" }),
  );
}

export function renderSettings(
  into: HTMLElement,
  settings: SettingsView,
  onSave: (values: { out_dir: string; contact: string }) => void,
): void {
  const form = el("form");
  const folder = el("input", undefined, {
    id: "setting-out-dir",
    type: "text",
    name: "out_dir",
    autocomplete: "off",
  });
  folder.value = settings.out_dir;
  const contact = el("input", undefined, {
    id: "setting-contact",
    type: "text",
    name: "contact",
    autocomplete: "off",
    placeholder: "Your name, https://your-page or an e-mail",
  });
  contact.value = settings.contact ?? "";
  form.append(
    el("label", "Output folder", { for: "setting-out-dir" }),
    folder,
    el("label", "Contact for MusicBrainz (optional)", { for: "setting-contact" }),
    contact,
    el(
      "p",
      "MusicBrainz asks every program to identify itself; no account or key is needed. Leave this empty and the project's web page is used. A contact you enter replaces it, is saved in the settings file beside the program only, never in a rip log, a summary or the output folder, and is sent only in the MusicBrainz lookup (which goes out by itself when a disc is loaded) and in cover lookups you confirm.",
      { class: "note" },
    ),
    el("button", "Save settings", { type: "submit" }),
  );
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    onSave({ out_dir: folder.value, contact: contact.value });
  });
  into.replaceChildren(form);
}
