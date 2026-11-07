// The cover lookup that stands apart from the rip: the person can ask for the front cover as soon
// as names are chosen and see the picture right away, before ripping. Like every request, it is
// sent only after the person has seen what would be sent and agreed. All text goes in as text,
// never as markup, and the picture is shown only if the engine hands over an inline PNG or JPEG.

import type { CoverFetchView, CoverPlanView } from "../bridge";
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
  parts.push(button("Cancel", onCancel));
  into.replaceChildren(...parts);
}

/** The answer: the picture that came back, or a plain line saying there is none. */
export function renderCoverResult(
  into: HTMLElement,
  result: CoverFetchView,
  onAgain: () => void,
): void {
  const parts: HTMLElement[] = [el("h3", "Front cover")];
  if (result.state !== "none" && isInlinePicture(result.data_url)) {
    const img = el("img", undefined, {
      class: "cover-lookup-image",
      alt: "Front cover from the Cover Art Archive",
    });
    img.setAttribute("src", result.data_url);
    const text =
      result.state === "saved"
        ? "Cover received from the Cover Art Archive."
        : "A cover was already saved for this disc.";
    const side = el("div");
    side.append(el("p", text), el("p", result.detail, { class: "note" }));
    const panel = el("div", undefined, { class: "cover-panel" });
    panel.append(img, side);
    parts.push(panel);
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
  into.replaceChildren(...parts);
}
