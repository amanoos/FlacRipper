// @vitest-environment jsdom
import { describe, expect, it } from "vitest";
import {
  renderCandidates,
  renderChosen,
  renderPlan,
  renderSettings,
} from "../src/screens/names";
import type { CandidateView, ChosenView, PlanView, SettingsView } from "../src/bridge";

const plan: PlanView = {
  requests: [{ host: "musicbrainz.org", purpose: "one lookup by disc ID" }],
  contact_set: true,
};

const candidate = (over: Partial<CandidateView> = {}): CandidateView => ({
  index: 1,
  source: "musicbrainz",
  from: "MusicBrainz",
  approximate: false,
  release_id: "r1",
  title: "Violin Concerto",
  artist: "Beethoven; Anne-Sophie Mutter",
  date: "1985",
  country: "DE",
  barcode: "028941381828",
  labels: ["Deutsche Grammophon (415 565-2)"],
  format: "CD",
  disc: 1,
  disc_total: 1,
  track_count: 3,
  ...over,
});

describe("renderPlan", () => {
  it("lists every request and offers to send them", () => {
    const el = document.createElement("div");
    let confirmed = 0;
    renderPlan(el, plan, () => confirmed++, () => {});
    expect(el.textContent).toContain("musicbrainz.org");
    expect(el.textContent).toContain("one lookup by disc ID");
    const send = [...el.querySelectorAll("button")].find((b) => b.textContent?.includes("Send"));
    expect(send).toBeTruthy();
    send!.click();
    expect(confirmed).toBe(1);
  });

  it("says the program identifies itself, needing no account or key from the person", () => {
    const el = document.createElement("div");
    renderPlan(el, plan, () => {}, () => {});
    expect(el.textContent).toContain("identify itself");
    expect(el.textContent).toContain("No account or key is needed");
    expect(el.textContent).not.toContain("enter yours");
  });

  it("does not offer to send when no contact is set, and says why", () => {
    const el = document.createElement("div");
    renderPlan(el, { ...plan, contact_set: false }, () => {}, () => {});
    expect(el.textContent).toContain("contact");
    expect([...el.querySelectorAll("button")].some((b) => b.textContent?.includes("Send"))).toBe(
      false,
    );
  });

  it("can be cancelled without sending", () => {
    const el = document.createElement("div");
    let cancelled = 0;
    renderPlan(el, plan, () => {}, () => cancelled++);
    const cancel = [...el.querySelectorAll("button")].find((b) =>
      b.textContent?.includes("Cancel"),
    );
    cancel!.click();
    expect(cancelled).toBe(1);
  });
});

describe("renderCandidates", () => {
  it("shows each release's facts and reports the one chosen", () => {
    const el = document.createElement("div");
    const chosen: number[] = [];
    renderCandidates(
      el,
      [candidate(), candidate({ index: 2, title: "Other", country: null })],
      (i) => chosen.push(i),
    );
    expect(el.textContent).toContain("Violin Concerto");
    expect(el.textContent).toContain("028941381828");
    expect(el.textContent).toContain("Deutsche Grammophon");
    const buttons = el.querySelectorAll("button");
    expect(buttons.length).toBe(2);
    (buttons[1] as HTMLButtonElement).click();
    expect(chosen).toEqual([2]);
  });

  it("warns about an approximate match", () => {
    const el = document.createElement("div");
    renderCandidates(el, [candidate({ approximate: true })], () => {});
    expect(el.textContent).toContain("approximate");
  });

  it("says when MusicBrainz lists nothing for the disc", () => {
    const el = document.createElement("div");
    renderCandidates(el, [], () => {});
    expect(el.textContent).toContain("no release");
  });

  it("shows text as text", () => {
    const el = document.createElement("div");
    renderCandidates(el, [candidate({ title: "<script>alert(1)</script>" })], () => {});
    expect(el.querySelector("script")).toBeNull();
    expect(el.textContent).toContain("<script>alert(1)</script>");
  });
});

describe("renderChosen", () => {
  const chosen: ChosenView = {
    album_path: "D:\\Rips\\album.json",
    title: "Violin Concerto",
    artist: "Mutter",
    date: "1985",
    tracks: [
      { number: 1, title: "Allegro" },
      { number: 2, title: "Larghetto" },
    ],
    note: "A draft built from MusicBrainz data, not checked against the disc.",
  };

  it("lists the names read-only with the draft statement", () => {
    const el = document.createElement("div");
    renderChosen(el, chosen);
    expect(el.textContent).toContain("Allegro");
    expect(el.textContent).toContain("not checked against the disc");
    expect(el.querySelector("input")).toBeNull();
  });
});

describe("renderSettings", () => {
  const settings: SettingsView = { out_dir: "D:\\Rips", contact: null };

  it("shows the current values and saves what was typed", () => {
    const el = document.createElement("div");
    const saved: Array<{ out_dir: string; contact: string }> = [];
    renderSettings(el, settings, (v) => saved.push(v));
    const folder = el.querySelector("#setting-out-dir") as HTMLInputElement;
    const contact = el.querySelector("#setting-contact") as HTMLInputElement;
    expect(folder.value).toBe("D:\\Rips");
    expect(contact.value).toBe("");
    contact.value = "Me, https://example.org";
    (el.querySelector("form") as HTMLFormElement).dispatchEvent(
      new Event("submit", { cancelable: true }),
    );
    expect(saved).toEqual([{ out_dir: "D:\\Rips", contact: "Me, https://example.org" }]);
  });

  it("explains that the contact is optional, what is used without it, and where it is kept", () => {
    const el = document.createElement("div");
    renderSettings(el, settings, () => {});
    expect(el.textContent).toContain("optional");
    expect(el.textContent).toContain("project's web page");
    expect(el.textContent).toContain("settings file");
    expect(el.textContent).toContain("MusicBrainz");
  });

  it("labels both fields", () => {
    const el = document.createElement("div");
    renderSettings(el, settings, () => {});
    for (const id of ["setting-out-dir", "setting-contact"]) {
      expect(el.querySelector(`label[for="${id}"]`)).toBeTruthy();
    }
  });
});
