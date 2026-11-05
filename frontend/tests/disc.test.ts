// @vitest-environment jsdom
import { describe, expect, it } from "vitest";
import { formatLength, renderDisc, renderDrives } from "../src/screens/disc";
import type { DiscView, DriveView } from "../src/bridge";

const disc: DiscView = {
  state: "audio",
  tracks: [
    { number: 1, is_audio: true, start_lba: 33, length_sectors: 119740 },
    { number: 2, is_audio: true, start_lba: 119773, length_sectors: 51332 },
    { number: 3, is_audio: false, start_lba: 171105, length_sectors: null },
  ],
  leadout_lba: 217340,
  offset_note: "no offset applied (the drive's native alignment)",
};

describe("formatLength", () => {
  it("writes minutes, seconds and frames (75 to the second)", () => {
    expect(formatLength(0)).toBe("00:00:00");
    expect(formatLength(75)).toBe("00:01:00");
    expect(formatLength(119740)).toBe("26:36:40");
    expect(formatLength(null)).toBe("unknown");
  });
});

describe("renderDrives", () => {
  it("lists drives as buttons and reports the pick", () => {
    const el = document.createElement("div");
    const picked: string[] = [];
    const drives: DriveView[] = [
      { letter: "G", vendor: "hp HLDS", product: "DVDROM DUD1N", revision: "MDM2" },
    ];
    renderDrives(el, drives, "G", (l) => picked.push(l));
    const button = el.querySelector("button") as HTMLButtonElement;
    expect(button.textContent).toContain("G:");
    expect(button.textContent).toContain("DVDROM DUD1N");
    expect(button.getAttribute("aria-pressed")).toBe("true");
    button.click();
    expect(picked).toEqual(["G"]);
  });

  it("says so when there is no optical drive", () => {
    const el = document.createElement("div");
    renderDrives(el, [], null, () => {});
    expect(el.textContent).toContain("No optical drive");
  });

  it("shows names as text, never as markup", () => {
    const el = document.createElement("div");
    renderDrives(
      el,
      [{ letter: "G", vendor: "<img src=x onerror=alert(1)>", product: "P", revision: "R" }],
      null,
      () => {},
    );
    expect(el.querySelector("img")).toBeNull();
    expect(el.textContent).toContain("<img src=x onerror=alert(1)>");
  });
});

describe("renderDisc", () => {
  it("shows the tracks, the lead-out, and the offset note", () => {
    const el = document.createElement("div");
    renderDisc(el, disc);
    expect(el.textContent).toContain("Audio disc");
    expect(el.textContent).toContain("2 audio tracks");
    const rows = el.querySelectorAll("tbody tr");
    expect(rows.length).toBe(3);
    expect(rows[0]!.textContent).toContain("26:36:40");
    expect(rows[2]!.textContent).toContain("data");
    expect(el.textContent).toContain("native alignment");
    expect(el.textContent).toContain("217340");
  });

  it("describes a data disc and a mixed disc", () => {
    const el = document.createElement("div");
    renderDisc(el, { ...disc, state: "data" });
    expect(el.textContent).toContain("no audio");
    renderDisc(el, { ...disc, state: "mixed" });
    expect(el.textContent).toContain("Mixed");
  });

  it("replaces what was there instead of adding to it", () => {
    const el = document.createElement("div");
    renderDisc(el, disc);
    renderDisc(el, disc);
    expect(el.querySelectorAll("table").length).toBe(1);
  });
});
