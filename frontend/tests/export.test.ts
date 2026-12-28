// @vitest-environment jsdom
import { beforeEach, describe, expect, it } from "vitest";
import { readFileSync } from "node:fs";
import { Bridge } from "../src/bridge";
import { ExportScreen } from "../src/screens/export";

const albums = {
  albums: [
    { id: "a1", name: "Band\\New", tracks: 2 },
    { id: "a2", name: "Band\\Old", tracks: 1 },
  ],
  unreadable: 0,
};
const profiles = {
  profiles: [
    { id: "reference", name: "Reference", neutral: true },
    { id: "warm", name: "Warm", neutral: false },
  ],
  invalid: [] as Array<{ file: string; error: string }>,
  folder: "C:\\App\\sound-profiles",
};
const plan = { destination: "D:\\Rips\\Enhanced\\Band\\New [warm]", tracks: 2, replaces: false, missing_tracks: [] as number[] };

type Answer = Record<string, unknown> | { error: string };

function setup(answers: Record<string, Answer> = {}) {
  const asked: Array<Record<string, unknown>> = [];
  const said: string[] = [];
  const table: Record<string, Answer> = {
    list_albums: albums,
    list_sound_profiles: profiles,
    plan_export: plan,
    start_export: { started: true },
    cancel: { cancelled: true },
    open_folder: { opened: "x" },
    ...answers,
  };
  const bridge: Bridge = new Bridge({
    post: (text) => {
      const req = JSON.parse(text) as Record<string, unknown>;
      asked.push(req);
      const answer = table[req["type"] as string]!;
      const reply =
        "error" in answer
          ? { v: 1, id: req["id"], ok: false, error: answer["error"] }
          : { v: 1, id: req["id"], ok: true, result: answer };
      queueMicrotask(() => bridge.receive(JSON.stringify(reply)));
    },
  });
  const box = document.getElementById("export")!;
  const screen = new ExportScreen(box, bridge, (t) => said.push(t));
  const push = (event: Record<string, unknown>) => bridge.receive(JSON.stringify({ v: 1, ...event }));
  const of = (type: string) => asked.filter((r) => r["type"] === type);
  return { asked, said, table, box, screen, push, of };
}

const settle = () => new Promise((r) => setTimeout(r, 0));
const pick = (id: string, value: string) => {
  const s = document.getElementById(id) as HTMLSelectElement;
  s.value = value;
  s.dispatchEvent(new Event("change"));
};
const press = (text: string) => {
  const b = [...document.querySelectorAll("button")].find((x) => x.textContent === text);
  if (!b) throw new Error(`no button ${text}`);
  if (b.type === "submit") b.form!.requestSubmit(b);
  else b.click();
};

const finished = {
  event: "export_finished",
  folder: plan.destination,
  profile: "Warm",
  bits: 24,
  tracks: [
    { number: 1, file: "01 - A.flac" },
    { number: 2, file: "02 - B.flac" },
  ],
  notes: ["Every track was lowered by 1.6 dB."],
  took_seconds: 61,
};

beforeEach(() => {
  document.body.innerHTML = '<div id="export"></div>';
});

describe("the Export screen", () => {
  it("offers the last ripped album first and shows where the copy would go", async () => {
    const s = setup();
    await s.screen.load();
    await settle();
    expect((document.getElementById("export-album") as HTMLSelectElement).value).toBe("a1");
    expect(s.of("plan_export")[0]).toMatchObject({ album: "a1", profile: "reference", bits: 24 });
    expect(s.box.textContent).toContain(plan.destination);
    expect(s.box.textContent).toContain("Reference (changes nothing)");
    expect(s.of("start_export")).toHaveLength(0);
  });

  it("says that 24 bits add no detail from the CD, and only for 24 bits", async () => {
    const s = setup();
    await s.screen.load();
    expect(s.box.textContent).toContain("add no detail that was not on the CD");
    pick("export-bits", "16");
    expect(s.box.textContent).not.toContain("add no detail");
  });

  it("exports the choice, shows each track's progress and then the result", async () => {
    const s = setup();
    await s.screen.load();
    pick("export-album", "a2");
    pick("export-profile", "warm");
    pick("export-bits", "16");
    await settle();
    press("Export");
    await settle();
    const { v: _v, id: _id, type: _type, ...sent } = s.of("start_export")[0]!;
    expect(sent).toEqual({ album: "a2", profile: "warm", bits: 16, replace: false });
    expect((s.box.querySelector("fieldset") as HTMLFieldSetElement).disabled).toBe(true);

    s.push({ event: "export_progress", stage: "measuring", track: 1, track_percent: 40, percent: 10 });
    s.push({ event: "export_progress", stage: "measuring", track: 2, track_percent: 5, percent: 26 });
    s.push({ event: "export_progress", stage: "writing", track: 1, track_percent: 70, percent: 65 });
    expect(s.box.querySelectorAll("progress")).toHaveLength(2);
    expect(s.box.textContent).toContain("writing: 70%");
    expect(s.box.textContent).toContain("Overall: 65%");

    s.push(finished);
    await settle();
    expect(s.box.querySelectorAll("progress")).toHaveLength(0);
    expect(s.box.textContent).toContain("Every track was lowered by 1.6 dB.");
    expect(s.box.textContent).toContain("02 - B.flac");
    expect((s.box.querySelector("fieldset") as HTMLFieldSetElement).disabled).toBe(false);
    press("Open the export's folder");
    expect(s.of("open_folder")[0]).toMatchObject({ export: true });
  });

  it("replaces an earlier export only after asking", async () => {
    const s = setup({ plan_export: { ...plan, replaces: true } });
    await s.screen.load();
    await settle();
    press("Export");
    expect(s.box.textContent).toContain("Replace the earlier export?");
    expect(document.activeElement!.textContent).toBe("Keep it");
    press("Keep it");
    expect(s.of("start_export")).toHaveLength(0);
    press("Export");
    press("Replace it");
    await settle();
    expect(s.of("start_export")).toHaveLength(1);
    expect(s.of("start_export")[0]).toMatchObject({ replace: true });
  });

  it("forgets an open question about replacing when the choice changes", async () => {
    const s = setup({ plan_export: { ...plan, replaces: true } });
    await s.screen.load();
    await settle();
    press("Export");
    pick("export-profile", "warm");
    expect(s.box.textContent).not.toContain("Replace the earlier export?");
  });

  it("cancels, and says that nothing was left behind", async () => {
    const s = setup();
    await s.screen.load();
    await settle();
    press("Export");
    await settle();
    press("Cancel the export");
    await settle();
    expect(s.of("cancel")).toHaveLength(1);
    s.push({ event: "export_stopped", kind: "cancelled", message: "cancelled" });
    expect(s.box.textContent).toContain("The export was cancelled");
    expect(document.activeElement!.textContent).toBe("The export was cancelled");
    expect(s.box.textContent).toContain("No unfinished files were left");
  });

  it("shows the engine's reason when an export fails or cannot start", async () => {
    const s = setup({ start_export: { error: "a rip or an export is already running" } });
    await s.screen.load();
    await settle();
    press("Export");
    await settle();
    expect(s.said.at(-1)).toContain("already running");
    expect((s.box.querySelector("fieldset") as HTMLFieldSetElement).disabled).toBe(false);
    s.push({ event: "export_stopped", kind: "failed", message: "the disk is full" });
    expect(s.box.textContent).toContain("the disk is full");
  });

  it("does not offer to export what the engine refuses", async () => {
    const s = setup({ plan_export: { error: "03 - C.flac has no usable TRACKNUMBER tag" } });
    await s.screen.load();
    await settle();
    expect(s.box.textContent).toContain("no usable TRACKNUMBER");
    expect((s.box.querySelector("button[type=submit]") as HTMLButtonElement).disabled).toBe(true);
  });

  it("warns about missing tracks and about profile files that cannot be used", async () => {
    const s = setup({
      plan_export: { ...plan, missing_tracks: [3, 4] },
      list_sound_profiles: { ...profiles, invalid: [{ file: "mine.json", error: "<b>q</b> is out of range" }] },
    });
    await s.screen.load();
    await settle();
    expect(s.box.textContent).toContain("has no track 3, 4");
    expect(s.box.textContent).toContain("mine.json cannot be used: <b>q</b> is out of range");
    expect(s.box.querySelector("b")).toBeNull();
  });

  it("explains an empty list, and shows why the list could not be had", async () => {
    const s = setup({ list_albums: { albums: [], unreadable: 0 } });
    await s.screen.load();
    expect(s.box.textContent).toContain("no ripped discs in the output folder yet");
    s.table["list_albums"] = { error: "the settings cannot be read" };
    press("Look for albums again");
    await settle();
    expect(s.box.textContent).toContain("the settings cannot be read");
  });

  it("keeps the choice when looking again, and takes the new disc after a rip", async () => {
    const s = setup();
    await s.screen.load();
    pick("export-album", "a2");
    pick("export-profile", "warm");
    await s.screen.load();
    const album = () => (document.getElementById("export-album") as HTMLSelectElement).value;
    expect(album()).toBe("a2");
    s.push({ event: "finished" });
    await settle();
    await settle();
    expect(album()).toBe("a1");
    expect((document.getElementById("export-profile") as HTMLSelectElement).value).toBe("warm");
  });

  it("never shows the plan of an earlier choice for a later one", async () => {
    const waiting: Array<() => void> = [];
    const bridge: Bridge = new Bridge({
      post: (text) => {
        const req = JSON.parse(text) as Record<string, unknown>;
        const type = req["type"];
        const result =
          type === "list_albums" ? albums : type === "list_sound_profiles" ? profiles : { ...plan, destination: `to ${req["album"]}` };
        const send = () => bridge.receive(JSON.stringify({ v: 1, id: req["id"], ok: true, result }));
        if (type === "plan_export") waiting.push(send);
        else queueMicrotask(send);
      },
    });
    const box = document.getElementById("export")!;
    await new ExportScreen(box, bridge, () => {}).load();
    pick("export-album", "a2");
    waiting[1]!();
    waiting[0]!();
    await settle();
    expect(box.textContent).toContain("to a2");
    expect(box.textContent).not.toContain("to a1");
  });

  it("has a place on the page, a label for every field and no path in any request", async () => {
    expect(readFileSync("index.html", "utf8")).toContain('id="export"');
    const s = setup();
    await s.screen.load();
    await settle();
    for (const select of s.box.querySelectorAll("select")) {
      expect(s.box.querySelector(`label[for=${select.id}]`)).not.toBeNull();
    }
    press("Export");
    await settle();
    for (const r of s.asked) expect(JSON.stringify(r)).not.toContain("\\\\");
  });
});
