// The Drives screen: the profile the engine built of the optical drives, and a read offset the
// person may set per drive. Every word about a drive comes from the engine; the page only lays it
// out. All text goes in as text, never as markup, so a name read from a drive cannot inject anything.

import type { ProfileView } from "../bridge";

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

const yesNo = (v: boolean | null) => (v === null ? "not reported" : v ? "yes" : "no");

/** What the person typed for an offset: empty clears it, a whole number sets it, else an error. */
export function parseOffsetText(text: string): { ok: true; samples: number | null } | { ok: false } {
  const t = text.trim();
  if (t === "") return { ok: true, samples: null };
  if (/^[+-]?\d+$/.test(t)) return { ok: true, samples: Number(t) };
  return { ok: false };
}

export interface ProfileHandlers {
  /** Called with the drive's key and the offset as typed; the engine checks the range. */
  onSetOffset: (key: string, samples: number | null) => void;
  onBadOffset: () => void;
  onRebuild: () => void;
}

export function renderProfiles(
  into: HTMLElement,
  drives: ProfileView[],
  handlers: ProfileHandlers,
): void {
  if (drives.length === 0) {
    into.replaceChildren(
      el("p", "No optical drive has been profiled yet."),
      button("Build the profile again", handlers.onRebuild),
    );
    return;
  }
  const parts: HTMLElement[] = [
    el(
      "p",
      "Built from what each drive says about itself, the first time the program ran. It is a record of what the drive advertises, not a test of it.",
      { class: "note" },
    ),
  ];
  for (const d of drives) {
    const name = [d.vendor, d.product, d.revision].filter((s) => s !== "").join(" ");
    const card = el("div", undefined, { class: "drive-profile" });
    card.append(el("h3", `${name || "Unknown drive"} (${d.letter}:)`));
    card.append(
      el("p", d.usable ? "Can be used for ripping audio CDs." : "Cannot be used for ripping."),
    );
    if (d.reasons.length > 0) {
      const reasons = el("ul");
      for (const r of d.reasons) reasons.append(el("li", r));
      card.append(reasons);
    }
    const a = d.advertised;
    const facts = el("ul");
    facts.append(
      el("li", `CD-DA read commands: ${yesNo(a.cd_da_commands)}`),
      el("li", `C2 error pointers: ${yesNo(a.c2_pointers)}`),
      el("li", `Stream accurate: ${yesNo(a.stream_accurate)}`),
      el("li", `CD-Text: ${yesNo(a.cd_text)}`),
      el("li", `Disc types: ${a.profiles.length > 0 ? a.profiles.join(", ") : "not reported"}`),
    );
    card.append(el("p", "What the drive says about itself (advertised, not tested):"), facts);
    card.append(el("p", d.disc_check.detail, { class: "note" }));

    const id = `offset-${d.key.replace(/[^A-Za-z0-9]/g, "_")}`;
    const form = el("form");
    const input = el("input", undefined, {
      id,
      type: "text",
      inputmode: "numeric",
      autocomplete: "off",
      placeholder: "empty: the drive's native alignment",
    });
    input.value = d.offset === null ? "" : String(d.offset);
    form.append(
      el("label", "Read offset in samples (optional)", { for: id }),
      input,
      el("p", d.offset_note, { class: "note" }),
      el("button", "Save offset", { type: "submit" }),
    );
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      const parsed = parseOffsetText(input.value);
      if (parsed.ok) handlers.onSetOffset(d.key, parsed.samples);
      else handlers.onBadOffset();
    });
    card.append(form);
    parts.push(card);
  }
  const rebuild = button("Build the profile again", handlers.onRebuild);
  rebuild.classList.add("profile-rebuild");
  parts.push(rebuild);
  into.replaceChildren(...parts);
}
