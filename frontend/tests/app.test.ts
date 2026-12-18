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

const candidates = [
  {
    index: 1, approximate: false, release_id: "r1", title: "Album", artist: "Band",
    date: "1985", country: null, barcode: null, labels: [], format: "CD",
    disc: 1, disc_total: 1, track_count: 1, source: "musicbrainz", from: "MusicBrainz",
  },
];

/** The same disc as CTDB names it. */
const fromCtdb = {
  ...candidates[0]!, approximate: true, source: "ctdb", from: "CTDB (Discogs)", title: "Elsewhere",
  release_id: null as unknown as string,
};

/** The release a pasted address names. */
const pasted = {
  ...candidates[0]!, approximate: true, title: "Pasted", release_id: "a0bb2d20-1b46-490f-8a17-d823603fa36a",
  from: "MusicBrainz (by address)",
};

/** A fake engine: answers each request by type, and keeps what was asked. */
function engine(
  contactSet: boolean,
  lookupError?: string,
  list: typeof candidates = candidates,
  found: typeof candidates = candidates,
  keepNames = false,
  releaseError?: string,
) {
  const asked: Array<Record<string, unknown>> = [];
  const bridge: Bridge = new Bridge({
    post: (text) => {
      const req = JSON.parse(text) as Record<string, unknown>;
      asked.push(req);
      const result = (r: unknown) => ({ v: 1, id: req["id"], ok: true, result: r });
      const table: Record<string, unknown> = {
        list_drives: { drives: [{ letter: "G", vendor: "ACME", product: "CD", revision: "1" }] },
        read_disc: disc,
        get_cover: { data_url: null },
        plan_rip: { estimate: null, requests: [], uses_names: false, notes: [] },
        get_profiles: { drives: [profile] },
        rebuild_profiles: { drives: [profile] },
        set_offset: { drives: [{ ...profile, offset: 6 }] },
        get_settings: { out_dir: "D:\\Rips", contact: contactSet ? "Me, https://example.org" : null },
        set_settings: { out_dir: "D:\\Rips", contact: "Me, https://example.org" },
        plan_lookup: {
          requests: [{ host: "musicbrainz.org", purpose: "one lookup" }],
          contact_set: contactSet,
        },
        lookup: { candidates: list, notes: [], keep_names: keepNames },
        lookup_more: { candidates: [fromCtdb] },
        search_names: { candidates: found },
        lookup_release: { candidates: [pasted], notes: [] },
        choose_release: {
          album_path: "D:\\Rips\\album.json", title: "Pasted", artist: "Band", date: null,
          tracks: [{ number: 1, title: "Pasted One" }], note: "A draft, not checked against the disc.",
        },
        choose_found: {
          album_path: "D:\\Rips\\album.json", title: "Found", artist: "Band", date: null,
          tracks: [{ number: 1, title: "Found One" }], note: "A draft, not checked against the disc.",
        },
        fetch_cover: { state: "none", detail: "no front cover", data_url: null },
        choose_names: {
          album_path: "D:\\Rips\\album.json", title: "Album", artist: "Band", date: null,
          tracks: [{ number: 1, title: "One" }], note: "A draft, not checked against the disc.",
        },
      };
      const type = req["type"] as string;
      const reply =
        type === "lookup" && lookupError
          ? { v: 1, id: req["id"], ok: false, error: lookupError }
          : type === "lookup_release" && releaseError
            ? { v: 1, id: req["id"], ok: false, error: releaseError }
            : type in table
            ? result(table[type])
            : { v: 1, id: req["id"], ok: false, error: "unknown" };
      queueMicrotask(() => bridge.receive(JSON.stringify(reply)));
    },
  });
  return { bridge, asked };
}

function page() {
  document.body.innerHTML = `
    <div id="drives"></div><button id="refresh"></button><div id="disc"></div>
    <div id="names"></div><div id="settings"></div><div id="profile"></div><p id="status"></p>
    <div id="rip"></div><p id="estimate"></p><div id="progress"></div><div id="result"></div><div id="art"></div>`;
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

describe("the page flow", () => {
  beforeEach(page);

  it("asks the engine for the drive profile at start-up and shows it", async () => {
    const { bridge, asked } = engine(true);
    await start(bridge);
    await flush();
    expect(asked.filter((r) => r["type"] === "get_profiles")).toHaveLength(1);
    const box = document.getElementById("profile")!;
    expect(box.textContent).toContain("ACME CD 1 (G:)");
    expect(box.textContent).toContain("advertised, not tested");
  });

  it("sends the drive's key and the typed offset, then shows the engine's answer", async () => {
    const { bridge, asked } = engine(true);
    await start(bridge);
    await flush();
    const box = document.getElementById("profile")!;
    (box.querySelector("input") as HTMLInputElement).value = "6";
    box.querySelector("form")!.dispatchEvent(new Event("submit", { cancelable: true }));
    await flush();
    const set = asked.find((r) => r["type"] === "set_offset");
    expect(set).toMatchObject({ key: "ACME|CD|1", samples: 6 });
    expect((box.querySelector("input") as HTMLInputElement).value).toBe("6");
    expect(document.getElementById("status")!.textContent).toContain("offset was saved");
  });

  it("sends nothing for an offset that is not a whole number and says why", async () => {
    const { bridge, asked } = engine(true);
    await start(bridge);
    await flush();
    const box = document.getElementById("profile")!;
    (box.querySelector("input") as HTMLInputElement).value = "six";
    box.querySelector("form")!.dispatchEvent(new Event("submit", { cancelable: true }));
    await flush();
    expect(asked.some((r) => r["type"] === "set_offset")).toBe(false);
    expect(document.getElementById("status")!.textContent).toContain("whole number");
  });

  it("builds the profile again only when asked", async () => {
    const { bridge, asked } = engine(true);
    await start(bridge);
    await flush();
    expect(asked.some((r) => r["type"] === "rebuild_profiles")).toBe(false);
    const rebuild = [...document.getElementById("profile")!.querySelectorAll("button")].find((b) =>
      b.textContent?.includes("Build the profile again"),
    )!;
    rebuild.click();
    await flush();
    expect(asked.filter((r) => r["type"] === "rebuild_profiles")).toHaveLength(1);
  });

  it("reads the drive and the disc, then looks the disc up by itself; the cover is not fetched", async () => {
    const { bridge, asked } = engine(true, undefined, [
      candidates[0]!,
      { ...candidates[0]!, index: 2, release_id: "r2" },
    ]);
    await start(bridge);
    await flush();
    const types = asked.map((r) => r["type"]);
    expect(types).toEqual([
      "list_drives", "read_disc", "get_cover", "plan_cover", "lookup", "plan_rip", "get_profiles", "get_settings",
    ]);
    expect(types).not.toContain("plan_lookup");
    expect(types).not.toContain("fetch_cover");
    const lookup = asked.find((r) => r["type"] === "lookup")!;
    expect(lookup).toMatchObject({ drive: "G", confirmed: true });
    expect(document.getElementById("names")!.textContent).toContain("Band - Album");
  });

  it("looks up again when a new disc is loaded with Look again", async () => {
    const { bridge, asked } = engine(true);
    await start(bridge);
    await flush();
    document.getElementById("refresh")!.click();
    await flush();
    expect(asked.filter((r) => r["type"] === "lookup")).toHaveLength(2);
  });

  it("when the lookup fails, says why and offers the button with its plan and confirmation", async () => {
    const { bridge, asked } = engine(true, "MusicBrainz did not answer");
    await start(bridge);
    await flush();
    expect(document.getElementById("status")!.textContent).toContain("did not answer");
    expect(document.getElementById("names")!.textContent).toContain("Look up names online");
    expect(document.getElementById("name-search-text")).not.toBeNull();

    click("Look up names online");
    await flush();
    expect(asked.map((r) => r["type"])).toContain("plan_lookup");
    expect(asked.filter((r) => r["type"] === "lookup")).toHaveLength(1);
    expect(document.getElementById("names")!.textContent).toContain("musicbrainz.org");
  });

  it("cancelling the plan after a failed lookup sends nothing more", async () => {
    const { bridge, asked } = engine(true, "MusicBrainz did not answer");
    await start(bridge);
    await flush();
    click("Look up names online");
    await flush();
    click("Cancel");
    await flush();
    expect(asked.filter((r) => r["type"] === "lookup")).toHaveLength(1);
    expect(document.getElementById("names")!.textContent).toContain("Look up names online");
  });

  // ---- a release named by its address ----

  const pasteAddress = async (text: string) => {
    const input = document.getElementById("release-address-text") as HTMLInputElement;
    input.value = text;
    input.form!.dispatchEvent(new Event("submit", { cancelable: true }));
    await flush();
  };
  const address = "https://musicbrainz.org/release/a0bb2d20-1b46-490f-8a17-d823603fa36a";

  it("offers the address field in every names step and sends nothing until it is used", async () => {
    for (const setup of [
      engine(true),
      engine(true, undefined, []),
      engine(true, "MusicBrainz did not answer"),
      engine(true, undefined, [{ ...candidates[0]!, approximate: true }, candidates[0]!]),
    ]) {
      page();
      await start(setup.bridge);
      await flush();
      expect(document.getElementById("release-address-text"), JSON.stringify(setup.asked.map((r) => r["type"]))).not.toBeNull();
      expect(setup.asked.some((r) => r["type"] === "lookup_release")).toBe(false);
    }
  });

  it("sends the pasted text, trimmed and confirmed, and shows the release without keeping it", async () => {
    const { bridge, asked } = engine(true, undefined, []);
    await start(bridge);
    await flush();
    await pasteAddress(`  ${address}  `);
    expect(asked.find((r) => r["type"] === "lookup_release")).toMatchObject({
      drive: "G", text: address, confirmed: true,
    });
    const box = document.getElementById("names")!;
    expect(box.textContent).toContain("Band - Pasted");
    expect(box.textContent).toContain("MusicBrainz (by address)");
    expect(box.textContent).toContain("check that it is this disc");
    expect(asked.some((r) => r["type"] === "choose_release" || r["type"] === "choose_names")).toBe(false);
    expect(document.getElementById("release-address-text")).not.toBeNull();
  });

  it("keeps the release only when Use this release is pressed, and shows its names", async () => {
    const { bridge, asked } = engine(true, undefined, []);
    await start(bridge);
    await flush();
    await pasteAddress(address);
    click("Use this release");
    await flush();
    expect(asked.find((r) => r["type"] === "choose_release")).toMatchObject({
      drive: "G", release_id: pasted.release_id,
    });
    expect(asked.some((r) => r["type"] === "choose_names")).toBe(false);
    expect(document.getElementById("names")!.textContent).toContain("Pasted One");
  });

  it("sends nothing for an empty address, and shows a refusal as a message", async () => {
    const empty = engine(true);
    await start(empty.bridge);
    await flush();
    await pasteAddress("   ");
    expect(empty.asked.some((r) => r["type"] === "lookup_release")).toBe(false);

    page();
    const { bridge } = engine(true, undefined, candidates, candidates, false, "that is a group of releases; open one release and copy its address");
    await start(bridge);
    await flush();
    await pasteAddress("https://musicbrainz.org/release-group/x");
    expect(document.getElementById("status")!.textContent).toContain("group of releases");
    expect(document.getElementById("names")!.textContent).not.toContain("Pasted");
  });

  // ---- the search by album name, for a disc the lookup found nothing for ----

  const typeAndSearch = async (text: string) => {
    const input = document.getElementById("name-search-text") as HTMLInputElement;
    input.value = text;
    input.form!.dispatchEvent(new Event("submit", { cancelable: true }));
    await flush();
  };
  const hit = { ...candidates[0]!, approximate: true, title: "Found" };

  it("offers a search field only when the lookup listed nothing, and sends nothing until Search", async () => {
    const withList = engine(true);
    await start(withList.bridge);
    await flush();
    expect(document.getElementById("name-search-text")).toBeNull();

    page();
    const { bridge, asked } = engine(true, undefined, []);
    await start(bridge);
    await flush();
    expect(document.getElementById("name-search-text")).not.toBeNull();
    expect(document.getElementById("names")!.textContent).toContain("no release");
    expect(asked.some((r) => r["type"] === "search_names")).toBe(false);
  });

  it("sends the typed words, confirmed, and lists what MusicBrainz found", async () => {
    const { bridge, asked } = engine(true, undefined, [], [hit]);
    await start(bridge);
    await flush();
    await typeAndSearch("  Symphony No. 5 ");
    const sent = asked.find((r) => r["type"] === "search_names")!;
    expect(sent).toMatchObject({ drive: "G", text: "Symphony No. 5", confirmed: true });
    const box = document.getElementById("names")!;
    expect(box.textContent).toContain("Band - Found");
    expect(box.textContent).toContain("approximate");
    expect(document.getElementById("name-search-text")).not.toBeNull(); // search again
  });

  it("sends nothing for an empty search", async () => {
    const { bridge, asked } = engine(true, undefined, []);
    await start(bridge);
    await flush();
    await typeAndSearch("   ");
    expect(asked.some((r) => r["type"] === "search_names")).toBe(false);
  });

  it("says so when the search finds nothing, and keeps the field", async () => {
    const { bridge } = engine(true, undefined, [], []);
    await start(bridge);
    await flush();
    await typeAndSearch("zzz");
    expect(document.getElementById("status")!.textContent).toContain("lists no release");
    expect(document.getElementById("name-search-text")).not.toBeNull();
  });

  it("choosing a found release asks the engine to keep it, confirmed, and shows its names", async () => {
    const { bridge, asked } = engine(true, undefined, [], [hit]);
    await start(bridge);
    await flush();
    await typeAndSearch("found");
    click("Use this release");
    await flush();
    expect(asked.find((r) => r["type"] === "choose_found")).toMatchObject({
      drive: "G",
      index: 1,
      confirmed: true,
    });
    expect(asked.some((r) => r["type"] === "choose_names")).toBe(false);
    expect(document.getElementById("names")!.textContent).toContain("Found One");
  });

  it("keeps the names at once when MusicBrainz lists exactly one exact release", async () => {
    const { bridge, asked } = engine(true, undefined, [candidates[0]!]);
    await start(bridge);
    await flush();
    expect(asked.find((r) => r["type"] === "choose_names")).toMatchObject({ drive: "G", index: 1 });
    expect(document.getElementById("names")!.textContent).toContain("One");
    expect(document.getElementById("names")!.textContent).not.toContain("Use this release");
    expect(asked.find((r) => r["type"] === "fetch_cover")).toMatchObject({ drive: "G", confirmed: true });
  });

  it("does not choose by itself when there are several releases or the one is approximate", async () => {
    for (const list of [
      [candidates[0]!, { ...candidates[0]!, index: 2, release_id: "r2" }],
      [{ ...candidates[0]!, approximate: true }],
    ]) {
      page();
      const { bridge, asked } = engine(true, undefined, list);
      await start(bridge);
      await flush();
      expect(asked.some((r) => r["type"] === "choose_names")).toBe(false);
      expect(document.getElementById("names")!.textContent).toContain("Use this release");
    }
  });

  it("choosing a release asks the engine to keep it and shows the names", async () => {
    const { bridge, asked } = engine(true, undefined, [
      candidates[0]!,
      { ...candidates[0]!, index: 2, release_id: "r2" },
    ]);
    await start(bridge);
    await flush();
    click("Use this release");
    await flush();
    const choose = asked.find((r) => r["type"] === "choose_names")!;
    expect(choose).toMatchObject({ drive: "G", index: 1 });
    expect(document.getElementById("names")!.textContent).toContain("One");
  });

  // ---- names from another source ----

  const sent = (asked: Array<Record<string, unknown>>, type: string) =>
    asked.filter((r) => r["type"] === type);

  it("shows a single fallback release with its source and waits for the choice", async () => {
    const { bridge, asked } = engine(true, undefined, [fromCtdb]);
    await start(bridge);
    await flush();
    expect(sent(asked, "choose_names")).toHaveLength(0);
    expect(document.getElementById("names")!.textContent).toContain("From CTDB (Discogs)");
    expect(document.getElementById("names")!.textContent).not.toContain("Try other sources");

    click("Use this release");
    await flush();
    expect(sent(asked, "choose_names")[0]).toMatchObject({ source: "ctdb", index: 1 });
    // No MusicBrainz release, so there is no release to ask the Cover Art Archive about.
    expect(sent(asked, "fetch_cover")).toHaveLength(0);
    expect(document.getElementById("status")!.textContent).toContain("no cover");
  });

  it("asks another source only on the button, and keeps the releases already listed", async () => {
    const { bridge, asked } = engine(true, undefined, [
      candidates[0]!,
      { ...candidates[0]!, index: 2, release_id: "r2" },
    ]);
    await start(bridge);
    await flush();
    expect(sent(asked, "lookup_more")).toHaveLength(0);
    click("Try other sources");
    await flush();
    expect(sent(asked, "lookup_more")[0]).toMatchObject({ source: "ctdb", confirmed: true });
    const names = document.getElementById("names")!;
    expect(names.textContent).toContain("Band - Album");
    expect(names.textContent).toContain("Band - Elsewhere");
    expect(names.textContent).not.toContain("Try other sources");
  });

  it("offers other sources after a single release was kept by itself", async () => {
    const { bridge, asked } = engine(true);
    await start(bridge);
    await flush();
    expect(sent(asked, "choose_names")).toHaveLength(1);
    click("Try other sources");
    await flush();
    expect(document.getElementById("names")!.textContent).toContain("Band - Elsewhere");
  });

  it("does not keep the only release over names chosen before", async () => {
    const { bridge, asked } = engine(true, undefined, candidates, candidates, true);
    await start(bridge);
    await flush();
    expect(sent(asked, "choose_names")).toHaveLength(0);
    expect(document.getElementById("names")!.textContent).toContain("Band - Album");
    expect(document.getElementById("status")!.textContent).toContain("chosen earlier are kept");
  });

  it("saving settings sends both values", async () => {
    const { bridge, asked } = engine(true);
    await start(bridge);
    await flush();
    (document.querySelector("#settings form") as HTMLFormElement).dispatchEvent(new Event("submit", { cancelable: true }));
    await flush();
    const set = asked.find((r) => r["type"] === "set_settings")!;
    expect(set).toMatchObject({ out_dir: "D:\\Rips", contact: "Me, https://example.org" });
  });
});
