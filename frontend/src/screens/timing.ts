// How long a rip takes, in words people read. Only formatting happens here: every number comes
// from the engine already worked out, and nothing here estimates, predicts or judges. Figures
// about the future are always rounded and called "about", so they never sound exact. All text
// goes in as text, never as markup.

import type { EstimateView, EtaEvent } from "../bridge";

function whole(seconds: number): number {
  return Number.isFinite(seconds) && seconds > 0 ? Math.round(seconds) : 0;
}

/** An exact time: "42 s", "11 min 42 s", "1 h 2 min 5 s". */
export function formatDuration(seconds: number): string {
  const s = whole(seconds);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const rest = s % 60;
  if (h > 0) return `${h} h ${m} min ${rest} s`;
  if (m > 0) return `${m} min ${rest} s`;
  return `${rest} s`;
}

/** A time ahead, rounded so it never sounds exact: "about 40 s", "about 17 min", "about 1 h 30 min". */
export function aboutDuration(seconds: number): string {
  const s = Number.isFinite(seconds) && seconds > 0 ? seconds : 0;
  if (s < 60) {
    const r = Math.round(s / 5) * 5;
    return r >= 60 ? "about 1 min" : `about ${r} s`;
  }
  if (s < 5400) return `about ${Math.round(s / 60)} min`;
  const minutes = Math.round(s / 300) * 5;
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  return m === 0 ? `about ${h} h` : `about ${h} h ${m} min`;
}

/** The sentence shown before a rip starts. The basis is the engine's own wording. */
export function estimateSentence(estimate: EstimateView): string {
  return (
    `Expect ${aboutDuration(estimate.total_seconds)} for a clean disc (${estimate.basis_words}). ` +
    "A scratched disc takes longer."
  );
}

/** The live timing line of a running rip: elapsed, time left, and the read speed. */
export class TimingPanel {
  private readonly line: HTMLElement;

  constructor(into: HTMLElement) {
    this.line = document.createElement("p");
    this.line.className = "timing";
    this.line.setAttribute("role", "timer");
    this.line.setAttribute("aria-live", "off");
    this.line.textContent = "Estimating…";
    into.append(this.line);
  }

  update(eta: EtaEvent): void {
    const parts = [
      `Elapsed ${formatDuration(eta.elapsed)}`,
      `${eta.estimating ? "estimating, " : ""}${aboutDuration(eta.remaining)} left`,
    ];
    if (eta.speed_x !== null && Number.isFinite(eta.speed_x)) {
      parts.push(`${eta.speed_x.toFixed(1)}×`);
    }
    this.line.textContent = parts.join(" · ");
  }
}

/** A size: "812 KB", "41.3 MB", "1.20 GB" (powers of 1000, as file managers show them). */
export function formatSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "-";
  if (bytes < 1_000_000) return `${Math.round(bytes / 1000)} KB`;
  if (bytes < 1_000_000_000) return `${(bytes / 1_000_000).toFixed(1)} MB`;
  return `${(bytes / 1_000_000_000).toFixed(2)} GB`;
}

/** A read speed in tenths of a CD multiple: 82 is "8.2x". Unknown is a dash. */
export function formatSpeed(tenths: number | null): string {
  return tenths === null || !Number.isFinite(tenths) ? "-" : `${(tenths / 10).toFixed(1)}x`;
}

/** How big the FLAC file is next to the audio it holds, in thousandths: 580 is "58.0%". */
export function formatRatio(permille: number | null): string {
  return permille === null || !Number.isFinite(permille) ? "-" : `${(permille / 10).toFixed(1)}%`;
}
