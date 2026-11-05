// @vitest-environment jsdom
import { describe, expect, it } from "vitest";
import type { EstimateView } from "../src/bridge";
import {
  TimingPanel,
  aboutDuration,
  estimateSentence,
  formatDuration,
} from "../src/screens/timing";

describe("formatDuration", () => {
  it("writes exact times the way people read them", () => {
    expect(formatDuration(0)).toBe("0 s");
    expect(formatDuration(42)).toBe("42 s");
    expect(formatDuration(60)).toBe("1 min 0 s");
    expect(formatDuration(702)).toBe("11 min 42 s");
    expect(formatDuration(3725)).toBe("1 h 2 min 5 s");
  });

  it("copes with odd numbers", () => {
    expect(formatDuration(-5)).toBe("0 s");
    expect(formatDuration(Number.NaN)).toBe("0 s");
    expect(formatDuration(59.6)).toBe("1 min 0 s");
  });
});

describe("aboutDuration", () => {
  it("rounds so that it never sounds exact", () => {
    expect(aboutDuration(42)).toBe("about 40 s");
    expect(aboutDuration(5)).toBe("about 5 s");
    expect(aboutDuration(130)).toBe("about 2 min");
    expect(aboutDuration(1043)).toBe("about 17 min");
    expect(aboutDuration(5400)).toBe("about 1 h 30 min");
    expect(aboutDuration(8000)).toBe("about 2 h 15 min");
  });

  it("says about 1 min for the last stretch rather than counting seconds in minutes", () => {
    expect(aboutDuration(75)).toBe("about 1 min");
  });

  it("copes with odd numbers", () => {
    expect(aboutDuration(-1)).toBe("about 0 s");
    expect(aboutDuration(Number.NaN)).toBe("about 0 s");
  });
});

const estimate = (over: Partial<EstimateView> = {}): EstimateView => ({
  sectors: 217307,
  read_seconds: 977,
  encode_seconds: 51,
  scan_seconds: 6,
  total_seconds: 1034,
  basis: { kind: "history", samples: 3 },
  basis_words: "based on this drive's last 3 rips",
  ...over,
});

describe("estimateSentence", () => {
  it("is an about-figure with its basis and the clean-disc caveat", () => {
    const s = estimateSentence(estimate());
    expect(s).toContain("about 17 min");
    expect(s).toContain("based on this drive's last 3 rips");
    expect(s).toContain("clean disc");
    expect(s.toLowerCase()).toContain("scratched");
  });

  it("uses the engine's words for the basis, whatever they are", () => {
    const s = estimateSentence(
      estimate({
        basis: { kind: "typical", samples: null },
        basis_words: "typical speed; this drive has no history yet",
      }),
    );
    expect(s).toContain("typical speed; this drive has no history yet");
  });

  it("never promises", () => {
    const s = estimateSentence(estimate()).toLowerCase();
    expect(s).not.toContain("will take");
    expect(s).not.toContain("exactly");
    expect(s).not.toContain("guarantee");
  });
});

describe("TimingPanel", () => {
  const eta = (over: Record<string, unknown> = {}) => ({
    event: "eta" as const,
    elapsed: 125,
    remaining: 900,
    estimating: false,
    speed_x: 8.2,
    fraction: 0.12,
    ...over,
  });

  it("shows elapsed time, time left and speed from the engine's numbers", () => {
    const el = document.createElement("div");
    const panel = new TimingPanel(el);
    panel.update(eta());
    expect(el.textContent).toContain("Elapsed 2 min 5 s");
    expect(el.textContent).toContain("about 15 min left");
    expect(el.textContent).toContain("8.2×");
  });

  it("says it is estimating while the engine says so", () => {
    const el = document.createElement("div");
    const panel = new TimingPanel(el);
    panel.update(eta({ estimating: true, speed_x: null }));
    expect(el.textContent).toContain("estimating");
    expect(el.textContent).not.toContain("×");
  });

  it("starts empty and says nothing until it is told something", () => {
    const el = document.createElement("div");
    new TimingPanel(el);
    expect(el.textContent).toContain("Estimating");
  });

  it("is a polite live region a screen reader can follow without being flooded", () => {
    const el = document.createElement("div");
    new TimingPanel(el);
    const region = el.querySelector("[role=timer], [aria-live]");
    expect(region).toBeTruthy();
    expect(region!.getAttribute("aria-live")).not.toBe("assertive");
  });

  it("shows text as text", () => {
    const el = document.createElement("div");
    const panel = new TimingPanel(el);
    panel.update(eta());
    expect(el.querySelector("script")).toBeNull();
  });
});
