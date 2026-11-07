// @vitest-environment jsdom
// The activity report after a rip: the page words what the engine measured and works nothing out.

import { beforeEach, describe, expect, it } from "vitest";

import type { ActivityReport } from "../src/bridge";
import { renderActivity } from "../src/screens/activity";
import { formatRatio, formatSize, formatSpeed } from "../src/screens/timing";

const report: ActivityReport = {
  tracks: [
    {
      number: 1, audio_seconds: 245, read_seconds: 40, encode_seconds: 12, total_seconds: 52,
      retries: 2, speed_tenths: 61, pcm_bytes: 43_218_000, flac_bytes: 25_000_000, ratio_permille: 578,
    },
    {
      number: 2, audio_seconds: 180, read_seconds: 30, encode_seconds: 9, total_seconds: 39,
      retries: 0, speed_tenths: 60, pcm_bytes: 31_752_000, flac_bytes: null, ratio_permille: null,
    },
  ],
  total: {
    audio_seconds: 425, read_seconds: 70, encode_seconds: 21, total_seconds: 91, retries: 2,
    speed_tenths: 61, pcm_bytes: 74_970_000, flac_bytes: 25_000_000, ratio_permille: 578,
  },
};

describe("the activity report", () => {
  beforeEach(() => {
    document.body.innerHTML = "";
  });

  it("words sizes, speeds and ratios", () => {
    expect(formatSize(812_000)).toBe("812 KB");
    expect(formatSize(41_300_000)).toBe("41.3 MB");
    expect(formatSize(1_200_000_000)).toBe("1.20 GB");
    expect(formatSpeed(82)).toBe("8.2x");
    expect(formatSpeed(null)).toBe("-");
    expect(formatRatio(580)).toBe("58.0%");
    expect(formatRatio(null)).toBe("-");
  });

  it("shows one row per track and a total, with time, speed, re-reads and sizes", () => {
    const box = renderActivity(report)!;
    document.body.append(box);
    const rows = [...box.querySelectorAll("tbody tr")].map((r) =>
      [...r.querySelectorAll("td")].map((c) => c.textContent),
    );
    expect(rows[0]).toEqual([
      "1", "4 min 5 s", "40 s", "6.1x", "12 s", "52 s", "2", "43.2 MB", "25.0 MB", "57.8%",
    ]);
    expect(rows[1]![8]).toBe("-");
    expect(rows[1]![9]).toBe("-");
    const total = [...box.querySelectorAll("tfoot td")].map((c) => c.textContent);
    expect(total[0]).toBe("All");
    expect(total[2]).toBe("1 min 10 s");
  });

  it("shows nothing when no track was timed or the engine sent no report", () => {
    expect(renderActivity(undefined)).toBeNull();
    expect(renderActivity({ ...report, tracks: [] })).toBeNull();
  });
});
