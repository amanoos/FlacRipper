// @vitest-environment jsdom
import { beforeEach, describe, expect, it } from "vitest";
import { start } from "../src/app";
import { Bridge } from "../src/bridge";

const disc = {
  state: "audio",
  tracks: [{ number: 1, is_audio: true, start_lba: 0, length_sectors: 1000 }],
  leadout_lba: 1000,
  offset_note: "no offset applied",
};

interface Setup {
  planRequests: Array<{ host: string; purpose: string }>;
  planNotes: string[];
  startError?: string;
  cover?: string | null;
  estimate?: Record<string, unknown> | null;
  /** What the engine says a separate cover lookup would send. */
  coverPlan?: { requests: Array<{ host: string; purpose: string }>; have_cover: boolean; notes: string[] };
  /** What the engine answers to a confirmed cover lookup (an error text makes it fail). */
  coverFetch?: { state: string; detail: string; data_url: string | null } | { error: string };
  /** What the engine makes of a dropped file (an error text makes it refuse it). */
  staged?: Record<string, unknown> | { error: string };
  /** Makes the engine refuse an eject with this text. */
  ejectError?: string;
  /** The releases the disc lookup lists (default: one exact release) and the search finds. */
  lookupList?: Array<typeof candidate>;
  found?: Array<typeof candidate>;
}

const candidate = {
  index: 1,
  source: "musicbrainz",
  from: "MusicBrainz",
  approximate: false,
  release_id: "r1",
  title: "Album",
  artist: "Band",
  date: "2020",
  country: "XW",
  barcode: null,
  labels: [],
  format: "CD",
  disc: 1,
  disc_total: 1,
  track_count: 1,
};

/** A fake engine that also pushes the events of a running rip. */
function engine(setup: Setup) {
  const asked: Array<Record<string, unknown>> = [];
  const bridge: Bridge = new Bridge({
    post: (text) => {
      const req = JSON.parse(text) as Record<string, unknown>;
      asked.push(req);
      const ok = (r: unknown) => ({ v: 1, id: req["id"], ok: true, result: r });
      const table: Record<string, unknown> = {
        list_drives: { drives: [{ letter: "G", vendor: "ACME", product: "CD", revision: "1" }] },
        read_disc: disc,
        get_profiles: { drives: [profile] },
        rebuild_profiles: { drives: [profile] },
        set_offset: { drives: [{ ...profile, offset: 6 }] },
        get_settings: { out_dir: "D:\\Rips", contact: "Me, https://example.org" },
        plan_rip: {
          estimate: setup.estimate ?? null,
          requests: setup.planRequests,
          uses_names: true,
          notes: setup.planNotes,
        },
        plan_lookup: {
          requests: [{ host: "musicbrainz.org", purpose: "one disc lookup" }],
          contact_set: true,
        },
        lookup: { candidates: setup.lookupList ?? [candidate], notes: [] },
        search_names: { candidates: setup.found ?? [candidate] },
        choose_found: {
          album_path: "D:\\Rips\\album-x.json",
          title: "Album",
          artist: "Band",
          date: "2020",
          tracks: [{ number: 1, title: "One" }],
          note: "a draft",
        },
        choose_names: {
          album_path: "D:\\Rips\\album-x.json",
          title: "Album",
          artist: "Band",
          date: "2020",
          tracks: [{ number: 1, title: "One" }],
          note: "a draft",
        },
        plan_cover:
          setup.coverPlan ??
          (asked.some((r) => r["type"] === "choose_names")
            ? {
                requests: [{ host: "coverartarchive.org", purpose: "one front-cover lookup" }],
                have_cover: false,
                notes: [],
              }
            : { requests: [], have_cover: false, notes: ["No names were chosen yet."] }),
        eject: { ejected: true },
        apply_cover: { data_url: "data:image/png;base64,TkVX" },
        discard_cover: {},
        remove_cover: { removed: true },
        start: { started: true },
        get_cover: { data_url: setup.cover ?? null },
        cancel: { cancelled: true },
        open_folder: { opened: "D:\\Rips\\Band\\Album" },
      };
      const type = req["type"] as string;
      const fetched = setup.coverFetch;
      const reply =
        type === "start" && setup.startError
          ? { v: 1, id: req["id"], ok: false, error: setup.startError }
          : type === "eject" && setup.ejectError
            ? { v: 1, id: req["id"], ok: false, error: setup.ejectError }
          : type === "stage_cover"
            ? setup.staged && "error" in setup.staged
              ? { v: 1, id: req["id"], ok: false, error: setup.staged["error"] }
              : ok(setup.staged)
          : type === "fetch_cover"
            ? fetched && "error" in fetched
              ? { v: 1, id: req["id"], ok: false, error: fetched.error }
              : ok(fetched ?? { state: "saved", detail: "saved cover.jpg", data_url: setup.cover ?? null })
            : ok(table[type]);
      queueMicrotask(() => bridge.receive(JSON.stringify(reply)));
    },
  });
  return { bridge, asked };
}

const flush = async () => {
  for (let i = 0; i < 8; i++) await Promise.resolve();
  await new Promise((r) => setTimeout(r, 0));
};

const click = (text: string) => {
  const b = [...document.querySelectorAll("button")].find((x) => x.textContent?.includes(text));
  if (!b) throw new Error(`no button "${text}"; page: ${document.body.textContent}`);
  b.click();
};

const submitRip = () =>
  (document.querySelector("#rip form") as HTMLFormElement).dispatchEvent(
    new Event("submit", { cancelable: true }),
  );

const push = (bridge: Bridge, event: Record<string, unknown>) =>
  bridge.receive(JSON.stringify({ v: 1, ...event }));

const profile = {
  key: "ACME|CD|1",
  vendor: "ACME",
  product: "CD",
  revision: "1",
  letter: "G",
  profiled_utc: "2026-11-06T20:00:00Z",
  usable: true,
  reasons: [],
  advertised: { cd_da_commands: true, c2_pointers: false, stream_accurate: false, cd_text: null, profiles: ["CD-ROM"] },
  disc_check: { status: "pending", detail: "no disc has been in this drive since the profile was made" },
  offset: null,
  offset_validated: false,
  offset_note: "no offset applied (the drive's native alignment)",
};

const finished = {
  event: "finished",
  took_seconds: 702,
  state: "securely_extracted_not_database_verified",
  state_text: "Securely extracted, not database verified",
  run_status: "completed",
  run_text: null,
  exit_code: 0,
  summary_path: "D:\\Rips\\Band\\Album\\disc-summary.json",
  album_dir: "D:\\Rips\\Band\\Album",
  tracks: [
    {
      number: 1,
      status: "secure",
      flac_ok: true,
      flac_check: "passed",
      database_match: false,
      file: "01.flac",
    },
  ],
  steps: [],
  requests: [],
  offset_validated: false,
  note: "A missing database match does not mean the rip is defective.",
};

beforeEach(() => {
  document.body.innerHTML = `
    <div id="drives"></div><button id="refresh"></button><div id="disc"></div><button id="eject"></button>
    <div id="names"></div><div id="cover-lookup"></div><div id="settings"></div><div id="profile"></div><p id="status"></p>
    <div id="rip"></div><p id="estimate"></p><div id="progress"></div><div id="result"></div><div id="art"></div>`;
});

describe("the rip flow", () => {
  it("shows the rip options once a disc is read, and starts nothing by itself", async () => {
    const { bridge, asked } = engine({ planRequests: [], planNotes: [] });
    await start(bridge);
    await flush();
    expect(document.querySelector("#rip form")).toBeTruthy();
    expect(asked.map((r) => r["type"])).not.toContain("start");
  });

  it("with a cover it shows what would be sent and starts only after Send, with confirmed:true", async () => {
    const { bridge, asked } = engine({
      planRequests: [{ host: "coverartarchive.org", purpose: "one front-cover lookup" }],
      planNotes: [],
    });
    await start(bridge);
    await flush();
    submitRip(); // the cover box is checked by default
    await flush();
    expect(asked.map((r) => r["type"])).toContain("plan_rip");
    expect(asked.map((r) => r["type"])).not.toContain("start");
    expect(document.getElementById("progress")!.textContent).toContain("coverartarchive.org");

    click("Send these requests and start");
    await flush();
    const started = asked.find((r) => r["type"] === "start")!;
    expect(started).toMatchObject({ drive: "G", flac_level: 8, cover: true, cue: true, subchannel: true, confirmed: true });
  });

  it("cancelling the plan starts nothing", async () => {
    const { bridge, asked } = engine({
      planRequests: [{ host: "coverartarchive.org", purpose: "x" }],
      planNotes: [],
    });
    await start(bridge);
    await flush();
    submitRip();
    await flush();
    click("Cancel");
    await flush();
    expect(asked.map((r) => r["type"])).not.toContain("start");
  });

  it("without a cover and with nothing to tell, it starts straight away and sends no confirmation", async () => {
    const { bridge, asked } = engine({ planRequests: [], planNotes: [] });
    await start(bridge);
    await flush();
    (document.getElementById("opt-cover") as HTMLInputElement).checked = false;
    submitRip();
    await flush();
    const started = asked.find((r) => r["type"] === "start")!;
    expect(started["cover"]).toBe(false);
    expect("confirmed" in started).toBe(false);
  });

  it("shows live progress from the engine's events and then the result in the engine's words", async () => {
    const { bridge } = engine({ planRequests: [], planNotes: [] });
    await start(bridge);
    await flush();
    (document.getElementById("opt-cover") as HTMLInputElement).checked = false;
    submitRip();
    await flush();
    push(bridge, { event: "track_start", track: 1, first_lba: 0, last_lba: 999, sectors: 1000 });
    push(bridge, { event: "progress", track: 1, pass: 1, done: 250, total: 1000 });
    expect(document.getElementById("progress")!.textContent).toContain("pass 1: 25%");
    push(bridge, { event: "track_done", track: 1, status: "secure" });
    push(bridge, finished);
    await flush();
    expect(document.getElementById("progress")!.children.length).toBe(0);
    const result = document.getElementById("result")!;
    expect(result.textContent).toContain("Securely extracted, not database verified");
    expect(result.textContent).toContain("does not mean the rip is defective");
  });

  it("shows the activity report under the result when the engine sends one", async () => {
    const { bridge } = engine({ planRequests: [], planNotes: [] });
    await start(bridge);
    await flush();
    (document.getElementById("opt-cover") as HTMLInputElement).checked = false;
    submitRip();
    await flush();
    const row = {
      audio_seconds: 100, read_seconds: 20, encode_seconds: 5, total_seconds: 25, retries: 0,
      speed_tenths: 50, pcm_bytes: 17_640_000, flac_bytes: 8_820_000, ratio_permille: 500,
    };
    push(bridge, { ...finished, activity: { tracks: [{ number: 1, ...row }], total: row } });
    await flush();
    const result = document.getElementById("result")!;
    expect(result.textContent).toContain("Rip activity");
    expect(result.textContent).toContain("5.0x");
    expect(result.textContent).toContain("50.0%");
  });

  it("cannot start a second rip while one runs, and can again when it ends", async () => {
    const { bridge } = engine({ planRequests: [], planNotes: [] });
    await start(bridge);
    await flush();
    (document.getElementById("opt-cover") as HTMLInputElement).checked = false;
    submitRip();
    await flush();
    const rip = () => document.querySelector("#rip button[type=submit]") as HTMLButtonElement;
    expect(rip().disabled).toBe(true);
    push(bridge, finished);
    expect(rip().disabled).toBe(false);
  });

  it("the Cancel button sends a cancel request", async () => {
    const { bridge, asked } = engine({ planRequests: [], planNotes: [] });
    await start(bridge);
    await flush();
    (document.getElementById("opt-cover") as HTMLInputElement).checked = false;
    submitRip();
    await flush();
    click("Cancel the rip");
    await flush();
    expect(asked.map((r) => r["type"])).toContain("cancel");
  });

  it("Open folder asks the engine to open it; the page names no path of its own", async () => {
    const { bridge, asked } = engine({ planRequests: [], planNotes: [] });
    await start(bridge);
    await flush();
    (document.getElementById("opt-cover") as HTMLInputElement).checked = false;
    submitRip();
    await flush();
    push(bridge, finished);
    await flush();
    click("Open folder");
    await flush();
    const open = asked.find((r) => r["type"] === "open_folder")!;
    expect(Object.keys(open).sort()).toEqual(["id", "type", "v"]);
  });

  it("a stopped rip (output exists) says nothing was replaced", async () => {
    const { bridge } = engine({ planRequests: [], planNotes: [] });
    await start(bridge);
    await flush();
    (document.getElementById("opt-cover") as HTMLInputElement).checked = false;
    submitRip();
    await flush();
    push(bridge, { event: "stopped", kind: "needs_choice", message: "x/01.flac already exists" });
    expect(document.getElementById("result")!.textContent).toContain("Nothing was replaced");
  });

  it("a refused start removes the progress view and says why", async () => {
    const { bridge } = engine({ planRequests: [], planNotes: [], startError: "a rip is already running" });
    await start(bridge);
    await flush();
    (document.getElementById("opt-cover") as HTMLInputElement).checked = false;
    submitRip();
    await flush();
    expect(document.getElementById("status")!.textContent).toContain("already running");
    expect(document.getElementById("progress")!.children.length).toBe(0);
  });

  // ---- the look: the disc graphic and the cover ----

  const PNG = "data:image/png;base64,iVBORw0KGgo=";

  it("asks for the cover of the disc in the chosen drive and puts it on the disc label", async () => {
    const { bridge, asked } = engine({ planRequests: [], planNotes: [], cover: PNG });
    await start(bridge);
    await flush();
    const ask = asked.find((r) => r["type"] === "get_cover")!;
    expect(ask).toMatchObject({ drive: "G" });
    expect(document.querySelector("#art image.label-image")!.getAttribute("href")).toBe(PNG);
  });

  it("shows no label picture when the engine has no cover for this disc", async () => {
    const { bridge } = engine({ planRequests: [], planNotes: [], cover: null });
    await start(bridge);
    await flush();
    expect(document.querySelector("#art image.label-image")!.getAttribute("href")).toBeNull();
  });

  it("spins the disc only while a rip runs and moves the ring with the engine's counts", async () => {
    const { bridge } = engine({ planRequests: [], planNotes: [] });
    await start(bridge);
    await flush();
    const spin = () => document.querySelector("#art g.spin")!;
    expect(spin().classList.contains("running")).toBe(false);
    (document.getElementById("opt-cover") as HTMLInputElement).checked = false;
    submitRip();
    await flush();
    expect(spin().classList.contains("running")).toBe(true);
    push(bridge, { event: "track_start", track: 1, first_lba: 0, last_lba: 999, sectors: 1000 });
    push(bridge, { event: "progress", track: 1, pass: 1, done: 500, total: 1000 });
    const ring = document.querySelector("#art circle.ring-progress")!;
    const full = Number(ring.getAttribute("stroke-dasharray"));
    // one audio track, pass 1 halfway: 25% overall
    expect(Number(ring.getAttribute("stroke-dashoffset"))).toBeCloseTo(full * 0.75, 2);
    expect(document.getElementById("progress")!.textContent).toContain("Overall: 25%");
    push(bridge, finished);
    await flush();
    expect(spin().classList.contains("running")).toBe(false);
  });

  it("shows the cover large on the result, from the engine's picture only", async () => {
    const { bridge } = engine({ planRequests: [], planNotes: [], cover: PNG });
    await start(bridge);
    await flush();
    (document.getElementById("opt-cover") as HTMLInputElement).checked = false;
    submitRip();
    await flush();
    push(bridge, finished);
    await flush();
    const img = document.querySelector("#result img.cover") as HTMLImageElement;
    expect(img).toBeTruthy();
    expect(img.getAttribute("src")).toBe(PNG);
    expect(img.getAttribute("alt")).toBe("Album cover");
  });

  it("refreshes the cover when the rip's cover step finishes", async () => {
    const { bridge, asked } = engine({ planRequests: [], planNotes: [], cover: PNG });
    await start(bridge);
    await flush();
    const before = asked.filter((r) => r["type"] === "get_cover").length;
    (document.getElementById("opt-cover") as HTMLInputElement).checked = false;
    submitRip();
    await flush();
    push(bridge, { event: "step", name: "cover", state: "done", detail: "saved" });
    await flush();
    expect(asked.filter((r) => r["type"] === "get_cover").length).toBe(before + 1);
  });

  // ---- changing the disc ----

  const ejectButton = () => document.getElementById("eject") as HTMLButtonElement;

  it("Eject asks the engine to open the tray of the chosen drive and clears what belonged to the old disc", async () => {
    const { bridge, asked } = engine({ planRequests: [], planNotes: [], cover: PNG });
    await start(bridge);
    await flush();
    await flush();
    expect(document.getElementById("names")!.textContent).toContain("Band");
    ejectButton().click();
    await flush();
    expect(asked.find((r) => r["type"] === "eject")).toMatchObject({ drive: "G" });
    expect(document.getElementById("names")!.textContent).toBe("");
    expect(document.getElementById("cover-lookup")!.textContent).toBe("");
    expect(document.getElementById("rip")!.textContent).toBe("");
    expect(document.getElementById("disc")!.textContent).toContain("Look again");
    expect(document.querySelector("#art image.label-image")!.getAttribute("href")).toBeNull();
    expect(document.getElementById("status")!.textContent).toContain("tray");
  });

  it("Eject that the engine refuses keeps the screen as it was and says why", async () => {
    const { bridge } = engine({
      planRequests: [],
      planNotes: [],
      ejectError: "a rip is running: cancel it or wait for it before ejecting",
    });
    await start(bridge);
    await flush();
    ejectButton().click();
    await flush();
    expect(document.getElementById("status")!.textContent).toContain("rip is running");
    expect(document.querySelector("#rip form")).toBeTruthy();
  });

  it("Eject is switched off while a rip runs and back on when it ends", async () => {
    const { bridge } = engine({ planRequests: [], planNotes: [] });
    await start(bridge);
    await flush();
    (document.getElementById("opt-cover") as HTMLInputElement).checked = false;
    expect(ejectButton().disabled).toBe(false);
    submitRip();
    await flush();
    expect(ejectButton().disabled).toBe(true);
    push(bridge, finished);
    expect(ejectButton().disabled).toBe(false);
  });

  // ---- the cover, asked for on its own before any rip ----

  it("asks for the cover by itself once a release is chosen, with no plan screen", async () => {
    const { bridge, asked } = engine({ planRequests: [], planNotes: [], cover: PNG });
    await start(bridge);
    await flush();
    await flush();
    const types = asked.map((r) => r["type"]);
    expect(types.indexOf("choose_names")).toBeGreaterThan(-1);
    expect(types.indexOf("fetch_cover")).toBeGreaterThan(types.indexOf("choose_names"));
    expect(asked.find((r) => r["type"] === "fetch_cover")).toMatchObject({ drive: "G", confirmed: true });
    expect(document.getElementById("cover-lookup")!.textContent).not.toContain("Get the cover now");
  });

  it("asks for the cover after a release is chosen from the album-name search too", async () => {
    const { bridge, asked } = engine({ planRequests: [], planNotes: [], cover: PNG, lookupList: [], found: [candidate] });
    await start(bridge);
    await flush();
    const input = document.getElementById("name-search-text") as HTMLInputElement;
    input.value = "album";
    input.form!.dispatchEvent(new Event("submit", { cancelable: true }));
    await flush();
    expect(asked.some((r) => r["type"] === "fetch_cover")).toBe(false);
    click("Use this release");
    await flush();
    await flush();
    const types = asked.map((r) => r["type"]);
    expect(types.indexOf("fetch_cover")).toBeGreaterThan(types.indexOf("choose_found"));
  });

  it("shows the cover that came back right away, before any rip, and puts it on the disc label", async () => {
    const { bridge, asked } = engine({ planRequests: [], planNotes: [], cover: PNG });
    await start(bridge);
    await flush();
    await flush();
    const img = document.querySelector("#cover-lookup img.cover-lookup-image") as HTMLImageElement;
    expect(img.getAttribute("src")).toBe(PNG);
    expect(document.getElementById("cover-lookup")!.textContent).toContain(
      "Cover received from the Cover Art Archive",
    );
    expect(document.querySelector("#art image.label-image")!.getAttribute("href")).toBe(PNG);
    expect(asked.map((r) => r["type"])).not.toContain("start");
  });

  it("shows a cover that is already saved as soon as the disc is read, without any request", async () => {
    const { bridge, asked } = engine({
      planRequests: [],
      planNotes: [],
      cover: PNG,
      coverPlan: { requests: [], have_cover: true, notes: ["A cover is already saved for this disc."] },
      coverFetch: { state: "already_saved", detail: "A cover is already saved for this disc.", data_url: PNG },
    });
    await start(bridge);
    await flush();
    await flush();
    const img = document.querySelector("#cover-lookup img.cover-lookup-image") as HTMLImageElement;
    expect(img.getAttribute("src")).toBe(PNG);
    expect(document.getElementById("cover-lookup")!.textContent).toContain("already saved");
  });

  it("says so, and shows no picture, when the Cover Art Archive has no cover for the release", async () => {
    const { bridge } = engine({
      planRequests: [],
      planNotes: [],
      coverFetch: { state: "none", detail: "the Cover Art Archive has no front cover", data_url: null },
    });
    await start(bridge);
    await flush();
    await flush();
    const box = document.getElementById("cover-lookup")!;
    expect(box.querySelector("img")).toBeNull();
    expect(box.textContent).toContain("no front cover");
    expect(box.textContent).not.toContain("Cover received");
  });

  it("a failed automatic cover lookup says why and offers the button, whose plan must be confirmed", async () => {
    const { bridge, asked } = engine({ planRequests: [], planNotes: [], coverFetch: { error: "offline" } });
    await start(bridge);
    await flush();
    await flush();
    expect(document.getElementById("status")!.textContent).toContain("offline");
    expect(document.querySelector("#cover-lookup img")).toBeNull();
    expect(asked.filter((r) => r["type"] === "fetch_cover")).toHaveLength(1);

    click("Get the cover now");
    await flush();
    expect(document.getElementById("cover-lookup")!.textContent).toContain("coverartarchive.org");
    click("Cancel");
    await flush();
    expect(asked.filter((r) => r["type"] === "fetch_cover")).toHaveLength(1);
    expect(document.getElementById("cover-lookup")!.textContent).toContain("Get the cover now");
  });

  it("shows the picture that came back as soon as the cover step is done, with a plain line saying so", async () => {
    const { bridge } = engine({ planRequests: [], planNotes: [], cover: PNG });
    await start(bridge);
    await flush();
    (document.getElementById("opt-cover") as HTMLInputElement).checked = false;
    submitRip();
    await flush();
    expect(document.querySelector("#progress img.cover-received")).toBeNull();
    push(bridge, { event: "step", name: "cover", state: "done", detail: "saved" });
    await flush();
    const img = document.querySelector("#progress img.cover-received") as HTMLImageElement;
    expect(img.getAttribute("src")).toBe(PNG);
    expect(img.getAttribute("alt")).toBe("Front cover received from the Cover Art Archive");
    expect(document.querySelector("#progress .cover-panel")!.textContent).toContain(
      "Cover received from the Cover Art Archive",
    );
  });

  it("shows no received-cover panel when the cover step was skipped or failed", async () => {
    const { bridge } = engine({ planRequests: [], planNotes: [], cover: PNG });
    await start(bridge);
    await flush();
    (document.getElementById("opt-cover") as HTMLInputElement).checked = false;
    submitRip();
    await flush();
    push(bridge, { event: "step", name: "cover", state: "skipped", detail: "no front cover" });
    push(bridge, { event: "step", name: "cover", state: "failed", detail: "offline" });
    await flush();
    expect(document.querySelector("#progress .cover-panel")).toBeNull();
  });

  it("shows no received-cover panel when the engine has no picture to hand over", async () => {
    const { bridge } = engine({ planRequests: [], planNotes: [], cover: null });
    await start(bridge);
    await flush();
    (document.getElementById("opt-cover") as HTMLInputElement).checked = false;
    submitRip();
    await flush();
    push(bridge, { event: "step", name: "cover", state: "done", detail: "saved" });
    await flush();
    expect(document.querySelector("#progress .cover-panel")).toBeNull();
  });

  // ---- a picture of the person's own, dropped on the window ----

  const MINE = "data:image/png;base64,TkVX";
  const staged = {
    data_url: MINE,
    media_type: "image/png",
    width: 600,
    height: 600,
    bytes: 20480,
    has_current: false,
    current: null,
  };
  const dropped = async (setup: Partial<Setup>) => {
    const e = engine({ planRequests: [], planNotes: [], lookupList: [], staged, ...setup });
    await start(e.bridge);
    await flush();
    await flush();
    push(e.bridge, { event: "dropped" });
    await flush();
    await flush();
    return e;
  };
  const panel = () => document.getElementById("cover-lookup")!;
  const typesOf = (asked: Array<Record<string, unknown>>) => asked.map((r) => r["type"]);

  it("says a picture can be dropped, even for a disc without names", async () => {
    const { bridge } = engine({ planRequests: [], planNotes: [], lookupList: [] });
    await start(bridge);
    await flush();
    await flush();
    expect(panel().textContent).toContain("drop your own JPEG or PNG");
    expect(panel().textContent).not.toContain("Get the cover now");
  });

  it("keeps a dropped picture at once when the disc has no cover, and sends nothing", async () => {
    const { asked } = await dropped({});
    expect(asked.find((r) => r["type"] === "stage_cover")).toMatchObject({ drive: "G" });
    expect(asked.find((r) => r["type"] === "apply_cover")).toMatchObject({ drive: "G", replace: false });
    expect(typesOf(asked)).not.toContain("fetch_cover");
    expect(panel().textContent).toContain("Your own picture, used as the cover. Nothing was sent.");
    expect(panel().textContent).toContain("PNG, 600 × 600, 20 KB");
    expect(panel().querySelector("img")!.getAttribute("src")).toBe(MINE);
    expect(document.querySelector("#art image.label-image")!.getAttribute("href")).toBe(MINE);
  });

  it("replaces a stored cover only after showing both and being told to", async () => {
    const { asked } = await dropped({ staged: { ...staged, has_current: true, current: PNG } });
    expect(typesOf(asked)).not.toContain("apply_cover");
    const shown = [...panel().querySelectorAll("img")].map((i) => i.getAttribute("src"));
    expect(shown).toEqual([PNG, MINE]);
    click("Use the new picture");
    await flush();
    expect(asked.find((r) => r["type"] === "apply_cover")).toMatchObject({ replace: true });
    expect(panel().textContent).toContain("Your own picture");
  });

  it("keeps the old cover when the person says so", async () => {
    const { asked } = await dropped({ staged: { ...staged, has_current: true, current: PNG } });
    click("Keep the old one");
    await flush();
    await flush();
    expect(typesOf(asked)).toContain("discard_cover");
    expect(typesOf(asked)).not.toContain("apply_cover");
  });

  it("says why a dropped file is refused and changes nothing", async () => {
    const { asked } = await dropped({ staged: { error: "notes.txt: not a JPEG or PNG picture." } });
    expect(document.getElementById("status")!.textContent).toContain("not a JPEG or PNG");
    expect(typesOf(asked)).not.toContain("apply_cover");
    expect(panel().textContent).toContain("drop your own JPEG or PNG");
  });

  it("removes the picture and goes back to the offer, requesting nothing", async () => {
    const { asked } = await dropped({});
    click("Remove this picture");
    await flush();
    await flush();
    expect(asked.find((r) => r["type"] === "remove_cover")).toMatchObject({ drive: "G" });
    expect(typesOf(asked)).not.toContain("fetch_cover");
    expect(panel().querySelector("img")).toBeNull();
    expect(panel().textContent).toContain("drop your own JPEG or PNG");
  });

  // ---- how long it will take ----

  const ESTIMATE = {
    sectors: 217307,
    read_seconds: 977,
    encode_seconds: 51,
    scan_seconds: 6,
    total_seconds: 1034,
    basis: { kind: "history", samples: 3 },
    basis_words: "based on this drive's last 3 rips",
  };

  it("shows the estimate sentence once the disc is read, asking with the scan option as it stands", async () => {
    const { bridge, asked } = engine({ planRequests: [], planNotes: [], estimate: ESTIMATE });
    await start(bridge);
    await flush();
    const plan = asked.find((r) => r["type"] === "plan_rip")!;
    expect(plan).toMatchObject({ drive: "G", cover: false, subchannel: true });
    const sentence = document.getElementById("estimate")!.textContent!;
    expect(sentence).toContain("about 17 min");
    expect(sentence).toContain("based on this drive's last 3 rips");
    expect(sentence).toContain("clean disc");
  });

  it("asks again when the scan option changes, because the scan changes the time", async () => {
    const { bridge, asked } = engine({ planRequests: [], planNotes: [], estimate: ESTIMATE });
    await start(bridge);
    await flush();
    const before = asked.filter((r) => r["type"] === "plan_rip").length;
    const scan = document.getElementById("opt-scan") as HTMLInputElement;
    scan.checked = false;
    scan.dispatchEvent(new Event("change"));
    await flush();
    const plans = asked.filter((r) => r["type"] === "plan_rip");
    expect(plans.length).toBe(before + 1);
    expect(plans[plans.length - 1]).toMatchObject({ subchannel: false });
  });

  it("shows no sentence when the engine has no estimate", async () => {
    const { bridge } = engine({ planRequests: [], planNotes: [], estimate: null });
    await start(bridge);
    await flush();
    expect(document.getElementById("estimate")!.textContent).toBe("");
  });

  it("shows the engine's eta numbers in the progress panel while the rip runs", async () => {
    const { bridge } = engine({ planRequests: [], planNotes: [] });
    await start(bridge);
    await flush();
    (document.getElementById("opt-cover") as HTMLInputElement).checked = false;
    submitRip();
    await flush();
    push(bridge, {
      event: "eta",
      elapsed: 125,
      remaining: 900,
      estimating: false,
      speed_x: 8.2,
      fraction: 0.12,
    });
    const text = document.getElementById("progress")!.textContent!;
    expect(text).toContain("Elapsed 2 min 5 s");
    expect(text).toContain("about 15 min left");
    expect(text).toContain("8.2×");
  });

  it("says how long the rip took on the result", async () => {
    const { bridge } = engine({ planRequests: [], planNotes: [] });
    await start(bridge);
    await flush();
    (document.getElementById("opt-cover") as HTMLInputElement).checked = false;
    submitRip();
    await flush();
    push(bridge, { ...finished, took_seconds: 702 });
    await flush();
    expect(document.getElementById("result")!.textContent).toContain("Took 11 min 42 s");
  });
});
