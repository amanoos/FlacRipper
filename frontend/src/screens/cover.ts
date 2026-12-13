// The cover lookup that stands apart from the rip: the person can ask for the front cover as soon
// as names are chosen and see the picture right away, before ripping. Like every request, it is
// sent only after the person has seen what would be sent and agreed. All text goes in as text,
// never as markup, and the picture is shown only if the engine hands over an inline PNG or JPEG.

import type { CoverFetchView, CoverPlanView, StagedCoverView } from "../bridge";
import { isInlinePicture } from "./art";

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

const dropLine = () =>
  el("p", "You can also drop your own JPEG or PNG on the window (up to 5 MB). Nothing is sent.", {
    class: "note",
  });

function picture(src: string, alt: string): HTMLImageElement {
  const img = el("img", undefined, { class: "cover-lookup-image", alt });
  img.setAttribute("src", src);
  return img;
}

function panelOf(img: HTMLImageElement, ...words: HTMLElement[]): HTMLElement {
  const side = el("div");
  side.append(...words);
  const panel = el("div", undefined, { class: "cover-panel" });
  panel.append(img, side);
  return panel;
}

const factsOf = (s: StagedCoverView) =>
  `${s.media_type === "image/png" ? "PNG" : "JPEG"}, ${s.width} \u00d7 ${s.height}, ${Math.ceil(s.bytes / 1024)} KB`;

/** A disc without names: there is no release to ask about, only the person's own picture. */
export function renderCoverDropOnly(into: HTMLElement): void {
  into.replaceChildren(el("h3", "Front cover"), dropLine());
}

/** The picture the person just gave, now the disc's cover. */
export function renderCoverOwn(into: HTMLElement, own: StagedCoverView, onRemove: () => void): void {
  const parts: HTMLElement[] = [el("h3", "Front cover")];
  if (isInlinePicture(own.data_url)) {
    parts.push(
      panelOf(
        picture(own.data_url, "Your own front cover"),
        el("p", "Your own picture, used as the cover. Nothing was sent."),
        el("p", factsOf(own), { class: "note" }),
        button("Remove this picture", onRemove),
      ),
    );
  }
  parts.push(dropLine());
  into.replaceChildren(...parts);
}

/** The disc already has a cover: both are shown and nothing changes until the person chooses. */
export function renderCoverReplace(
  into: HTMLElement,
  staged: StagedCoverView,
  onUse: () => void,
  onKeep: () => void,
): void {
  const parts: HTMLElement[] = [el("h3", "Replace the front cover?")];
  const both = el("div", undefined, { class: "cover-panel" });
  if (isInlinePicture(staged.current)) both.append(picture(staged.current, "The cover saved now"));
  else parts.push(el("p", "The cover saved now cannot be shown here."));
  if (isInlinePicture(staged.data_url)) both.append(picture(staged.data_url, "The picture you dropped"));
  parts.push(
    both,
    el("p", `The one dropped: ${factsOf(staged)}`, { class: "note" }),
    button("Use the new picture", onUse, true),
    button("Keep the old one", onKeep),
  );
  into.replaceChildren(...parts);
}

/** The start: nothing has been asked and nothing is sent by showing this. */
export function renderCoverOffer(into: HTMLElement, onAsk: () => void): void {
  into.replaceChildren(
    el("h3", "Front cover"),
    button("Get the cover now ...", onAsk),
    el(
      "p",
      "Nothing is sent until you have seen the request and agreed. A cover fetched here is used as it is by the rip, which then sends no second request.",
      { class: "note" },
    ),
    dropLine(),
  );
}

/** The confirmation: what would be sent and where. Nothing has been sent when this is shown. */
export function renderCoverPlan(
  into: HTMLElement,
  plan: CoverPlanView,
  onConfirm: () => void,
  onCancel: () => void,
): void {
  const parts: HTMLElement[] = [el("h3", "Get the front cover?")];
  if (plan.requests.length > 0) {
    const list = el("ul");
    for (const r of plan.requests) list.append(el("li", `${r.host}: ${r.purpose}`));
    parts.push(el("p", "This request would be sent, and nothing else:"), list);
  }
  for (const note of plan.notes) parts.push(el("p", note, { class: "note" }));
  if (plan.requests.length > 0) parts.push(button("Send this request", onConfirm, true));
  parts.push(button("Cancel", onCancel), dropLine());
  into.replaceChildren(...parts);
}

/** The answer: the picture that came back, or a plain line saying there is none. */
export function renderCoverResult(
  into: HTMLElement,
  result: CoverFetchView,
  onAgain: () => void,
  onRemove: () => void,
): void {
  const parts: HTMLElement[] = [el("h3", "Front cover")];
  if (result.state !== "none" && isInlinePicture(result.data_url)) {
    const text =
      result.state === "saved"
        ? "Cover received from the Cover Art Archive."
        : "A cover was already saved for this disc.";
    // A saved cover may be the person's own, so only a fresh answer names the Archive.
    parts.push(
      panelOf(
        picture(
          result.data_url,
          result.state === "saved" ? "Front cover from the Cover Art Archive" : "The saved front cover",
        ),
        el("p", text),
        el("p", result.detail, { class: "note" }),
        button("Remove this picture", onRemove),
      ),
    );
  } else {
    parts.push(
      el(
        "p",
        result.state === "none"
          ? "The Cover Art Archive has no front cover for this release."
          : "A cover is saved but cannot be shown here.",
      ),
      el("p", result.detail, { class: "note" }),
      button("Try again", onAgain),
    );
  }
  parts.push(dropLine());
  into.replaceChildren(...parts);
}
