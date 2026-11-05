// The disc graphic: a record with a label that shows the album cover once there is one, a ring
// around it that fills with the real progress of a rip, and a spin that runs only while a rip does.
// It is decoration. Nothing here says anything about how good a rip is, and nothing is shown that
// the engine has not reported. Built with DOM calls only (the page's policy forbids inline styles
// and building markup from text); colours come from the stylesheet.

const SVG = "http://www.w3.org/2000/svg";
const CENTER = 112;
const RING_RADIUS = 106;
const CIRCUMFERENCE = 2 * Math.PI * RING_RADIUS;

/** Only an inline PNG or JPEG is ever shown as the label: nothing the page could fetch. */
const INLINE_PICTURE = /^data:image\/(png|jpeg);base64,[A-Za-z0-9+/]*={0,2}$/;

function s<K extends keyof SVGElementTagNameMap>(
  tag: K,
  attrs: Record<string, string | number> = {},
): SVGElementTagNameMap[K] {
  const node = document.createElementNS(SVG, tag);
  for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, String(v));
  return node;
}

/** True for an inline PNG or JPEG picture and nothing else: the only kind of image the page shows. */
export function isInlinePicture(url: string | null): url is string {
  return url !== null && INLINE_PICTURE.test(url);
}

const clamp01 = (n: number) => (Number.isFinite(n) ? Math.min(1, Math.max(0, n)) : 0);

/**
 * How far through a whole-disc rip, from the engine's own counts: tracks finished, and for the
 * current track the two passes it makes over every sector.
 */
export function overallFraction(
  trackCount: number,
  tracksDone: number,
  pass: number,
  done: number,
  total: number,
): number {
  if (trackCount <= 0 || total <= 0) return 0;
  const within = (Math.min(2, Math.max(1, pass)) - 1 + clamp01(done / total)) / 2;
  return clamp01((tracksDone + within) / trackCount);
}

export class DiscArt {
  private readonly svg: SVGSVGElement;
  private readonly spin: SVGGElement;
  private readonly image: SVGImageElement;
  private readonly ring: SVGCircleElement;

  constructor(into: HTMLElement) {
    this.svg = s("svg", { viewBox: "0 0 224 224", class: "disc-art", "aria-hidden": "true" });

    const defs = s("defs");
    const body = s("radialGradient", { id: "disc-body", cx: "50%", cy: "50%", r: "50%" });
    body.append(
      s("stop", { offset: "0%", class: "stop-inner" }),
      s("stop", { offset: "100%", class: "stop-outer" }),
    );
    const clip = s("clipPath", { id: "label-clip" });
    clip.append(s("circle", { cx: CENTER, cy: CENTER, r: 34 }));
    defs.append(body, clip);

    this.spin = s("g", { class: "spin" });
    this.spin.append(s("circle", { cx: CENTER, cy: CENTER, r: 96, fill: "url(#disc-body)" }));
    for (let r = 44; r <= 92; r += 6) {
      this.spin.append(s("circle", { cx: CENTER, cy: CENTER, r, class: "groove", fill: "none" }));
    }
    this.spin.append(
      s("path", { d: "M112 112 L112 16 A96 96 0 0 1 195 64 Z", class: "sheen" }),
      s("path", { d: "M112 112 L112 208 A96 96 0 0 1 29 160 Z", class: "sheen" }),
      s("circle", { cx: CENTER, cy: CENTER, r: 34, class: "label-bg" }),
    );
    this.image = s("image", {
      class: "label-image",
      x: 78,
      y: 78,
      width: 68,
      height: 68,
      preserveAspectRatio: "xMidYMid slice",
      "clip-path": "url(#label-clip)",
    });
    this.spin.append(this.image, s("circle", { cx: CENTER, cy: CENTER, r: 4, class: "hole" }));

    const track = s("circle", {
      cx: CENTER,
      cy: CENTER,
      r: RING_RADIUS,
      class: "ring-track",
      fill: "none",
    });
    this.ring = s("circle", {
      cx: CENTER,
      cy: CENTER,
      r: RING_RADIUS,
      class: "ring-progress",
      fill: "none",
      "stroke-linecap": "round",
      "stroke-dasharray": CIRCUMFERENCE,
      "stroke-dashoffset": CIRCUMFERENCE,
      transform: `rotate(-90 ${CENTER} ${CENTER})`,
    });

    this.svg.append(defs, this.spin, track, this.ring);
    into.replaceChildren(this.svg);
  }

  /** The cover as the label, or the plain label when none. Anything but an inline picture is ignored. */
  setCover(url: string | null): void {
    if (isInlinePicture(url)) {
      this.image.setAttribute("href", url);
    } else {
      this.image.removeAttribute("href");
    }
  }

  /** Spin while a rip is running, and only then. */
  setSpinning(on: boolean): void {
    this.spin.classList.toggle("running", on);
  }

  /** Fill the ring to this fraction (0 to 1), or hide it with null. */
  setProgress(fraction: number | null): void {
    this.svg.classList.toggle("has-progress", fraction !== null);
    const f = fraction === null ? 0 : clamp01(fraction);
    this.ring.setAttribute("stroke-dashoffset", String(CIRCUMFERENCE * (1 - f)));
  }
}
