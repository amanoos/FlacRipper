// @vitest-environment jsdom
import { describe, expect, it } from "vitest";
import type { ProfileView } from "../src/bridge";
import { parseOffsetText, renderProfiles } from "../src/screens/profile";

const drive = (over: Partial<ProfileView> = {}): ProfileView => ({
  key: "hp HLDS|DVDROM DUD1N|MDM2",
  vendor: "hp HLDS",
  product: "DVDROM DUD1N",
  revision: "MDM2",
  letter: "G",
  profiled_utc: "2026-11-06T20:00:00Z",
  usable: true,
  reasons: [],
  advertised: {
    cd_da_commands: true,
    c2_pointers: true,
    stream_accurate: false,
    cd_text: null,
    profiles: ["CD-ROM", "DVD-ROM"],
  },
  disc_check: { status: "pending", detail: "no disc has been in this drive yet" },
  offset: null,
  offset_validated: false,
  offset_note: "no offset applied (the drive's native alignment)",
  ...over,
});

const handlers = () => {
  const calls: Array<[string, unknown]> = [];
  return {
    calls,
    h: {
      onSetOffset: (key: string, samples: number | null) => calls.push([key, samples]),
      onBadOffset: () => calls.push(["bad", null]),
      onRebuild: () => calls.push(["rebuild", null]),
    },
  };
};

const submit = (el: HTMLElement) =>
  el.querySelector("form")!.dispatchEvent(new Event("submit", { cancelable: true }));

describe("parseOffsetText", () => {
  it("accepts whole numbers, empty clears, anything else is refused", () => {
    expect(parseOffsetText("6")).toEqual({ ok: true, samples: 6 });
    expect(parseOffsetText(" -12 ")).toEqual({ ok: true, samples: -12 });
    expect(parseOffsetText("+30")).toEqual({ ok: true, samples: 30 });
    expect(parseOffsetText("")).toEqual({ ok: true, samples: null });
    for (const bad of ["1.5", "six", "6 samples", "0x10", "1e3"]) {
      expect(parseOffsetText(bad), bad).toEqual({ ok: false });
    }
  });
});

describe("renderProfiles", () => {
  it("shows each drive, what it advertised in the engine's facts, and says it was not tested", () => {
    const el = document.createElement("div");
    renderProfiles(el, [drive()], handlers().h);
    const text = el.textContent ?? "";
    expect(text).toContain("hp HLDS DVDROM DUD1N MDM2 (G:)");
    expect(text).toContain("Can be used for ripping audio CDs.");
    expect(text).toContain("CD-DA read commands: yes");
    expect(text).toContain("Stream accurate: no");
    expect(text).toContain("CD-Text: not reported");
    expect(text).toContain("CD-ROM, DVD-ROM");
    expect(text).toContain("advertised, not tested");
    expect(text).toContain("no disc has been in this drive yet");
    expect(text).toContain("native alignment");
  });

  it("says why a drive cannot be used, in the engine's words", () => {
    const el = document.createElement("div");
    renderProfiles(
      el,
      [drive({ usable: false, reasons: ["the drive could not be opened: access denied"] })],
      handlers().h,
    );
    expect(el.textContent).toContain("Cannot be used for ripping.");
    expect(el.textContent).toContain("access denied");
    expect(el.textContent).not.toContain("Can be used");
  });

  it("sends the drive's key and the typed offset, and an empty field clears it", () => {
    const el = document.createElement("div");
    const { calls, h } = handlers();
    renderProfiles(el, [drive({ offset: 6, offset_validated: true })], h);
    const input = el.querySelector("input") as HTMLInputElement;
    expect(input.value).toBe("6");
    input.value = "-3";
    submit(el);
    input.value = "";
    submit(el);
    expect(calls).toEqual([
      ["hp HLDS|DVDROM DUD1N|MDM2", -3],
      ["hp HLDS|DVDROM DUD1N|MDM2", null],
    ]);
  });

  it("sends nothing for text that is not a whole number", () => {
    const el = document.createElement("div");
    const { calls, h } = handlers();
    renderProfiles(el, [drive()], h);
    (el.querySelector("input") as HTMLInputElement).value = "six";
    submit(el);
    expect(calls).toEqual([["bad", null]]);
  });

  it("rebuilds on request and labels every offset field", () => {
    const el = document.createElement("div");
    const { calls, h } = handlers();
    renderProfiles(
      el,
      [
        drive(),
        drive({ key: "ACME|CD|1", vendor: "ACME", product: "CD", revision: "1", letter: "H" }),
      ],
      h,
    );
    const rebuild = [...el.querySelectorAll("button")].find((b) =>
      b.textContent?.includes("Build the profile again"),
    )!;
    rebuild.click();
    expect(calls).toEqual([["rebuild", null]]);
    for (const input of el.querySelectorAll("input")) {
      expect(el.querySelector(`label[for="${input.id}"]`)).toBeTruthy();
    }
    expect(new Set([...el.querySelectorAll("input")].map((i) => i.id)).size).toBe(2);
  });

  it("offers to build the profile when there is none", () => {
    const el = document.createElement("div");
    const { calls, h } = handlers();
    renderProfiles(el, [], h);
    expect(el.textContent).toContain("No optical drive has been profiled yet.");
    el.querySelector("button")!.click();
    expect(calls).toEqual([["rebuild", null]]);
  });

  it("shows a drive's text as text, never as markup", () => {
    const el = document.createElement("div");
    renderProfiles(
      el,
      [drive({ vendor: "<img src=x onerror=alert(1)>", reasons: ["<b>x</b>"], usable: false })],
      handlers().h,
    );
    expect(el.querySelector("img")).toBeNull();
    expect(el.querySelector("b")).toBeNull();
  });
});
