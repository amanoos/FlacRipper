// @vitest-environment jsdom
import { describe, expect, it } from "vitest";
import { Bridge } from "../src/bridge";
import type { FinishedEvent, RipPlanView, StoppedEvent } from "../src/bridge";
import {
  ProgressView,
  renderResult,
  renderRipOptions,
  renderRipPlan,
  renderStopped,
} from "../src/screens/rip";

const finished = (over: Partial<FinishedEvent> = {}): FinishedEvent => ({
  event: "finished",
  state: "securely_extracted_not_database_verified",
  state_text: "Securely extracted, not database verified",
  run_status: "completed",
  run_text: null,
  exit_code: 0,
  summary_path: "D:\\Rips\\Band\\Album\\disc-summary.json",
  album_dir: "D:\\Rips\\Band\\Album",
  took_seconds: 702,
  tracks: [
    {
      number: 1,
      status: "secure",
      flac_ok: true,
      flac_check: "passed",
      database_match: false,
      file: "01 - One.flac",
    },
    {
      number: 2,
      status: "secure_after_retries",
      flac_ok: true,
      flac_check: "passed",
      database_match: false,
      file: "02 - Two.flac",
    },
  ],
  steps: [{ name: "rip", outcome: "done", detail: "2 tracks" }],
  requests: [],
  offset_validated: false,
  note: "A missing database match does not mean the rip is defective.",
  ...over,
});

const button = (el: HTMLElement, text: string) =>
  [...el.querySelectorAll("button")].find((b) => b.textContent?.includes(text))!;

describe("bridge events", () => {
  it("delivers events without an id to listeners and leaves replies alone", async () => {
    const sent: string[] = [];
    const bridge = new Bridge({ post: (m) => sent.push(m) });
    const got: unknown[] = [];
    bridge.onEvent((e) => got.push(e));
    const p = bridge.request<string>("cancel");
    const id = JSON.parse(sent[0]!).id;
    bridge.receive(JSON.stringify({ v: 1, event: "note", text: "hello" }));
    bridge.receive(JSON.stringify({ v: 1, id, ok: true, result: "done" }));
    await expect(p).resolves.toBe("done");
    expect(got).toEqual([{ v: 1, event: "note", text: "hello" }]);
  });

  it("ignores events of the wrong version and malformed ones", () => {
    const bridge = new Bridge({ post: () => {} });
    const got: unknown[] = [];
    bridge.onEvent((e) => got.push(e));
    bridge.receive(JSON.stringify({ v: 2, event: "note" }));
    bridge.receive(JSON.stringify({ v: 1, event: 5 }));
    bridge.receive("nonsense");
    expect(got).toEqual([]);
  });
});

describe("renderRipOptions", () => {
  it("offers the meaningful choices and starts with what was chosen", () => {
    const el = document.createElement("div");
    const started: unknown[] = [];
    renderRipOptions(el, true, (o) => started.push(o));
    const level = el.querySelector("select") as HTMLSelectElement;
    expect(level.value).toBe("8");
    expect(el.querySelectorAll("input[type=checkbox]").length).toBe(3);
    (el.querySelector("#opt-cover") as HTMLInputElement).checked = false;
    level.value = "5";
    (el.querySelector("form") as HTMLFormElement).dispatchEvent(
      new Event("submit", { cancelable: true }),
    );
    expect(started).toEqual([{ flac_level: 5, cover: false, cue: true, subchannel: true }]);
  });

  it("cannot start when the disc is not an audio disc", () => {
    const el = document.createElement("div");
    renderRipOptions(el, false, () => {});
    expect((el.querySelector("button[type=submit]") as HTMLButtonElement).disabled).toBe(true);
  });

  it("labels every control", () => {
    const el = document.createElement("div");
    renderRipOptions(el, true, () => {});
    for (const id of ["opt-level", "opt-cover", "opt-cue", "opt-scan"]) {
      expect(el.querySelector(`label[for="${id}"]`), id).toBeTruthy();
    }
  });
});

describe("renderRipPlan", () => {
  const plan: RipPlanView = {
    estimate: null,
    requests: [{ host: "coverartarchive.org", purpose: "one front-cover lookup" }],
    uses_names: true,
    notes: ["No names were chosen."],
  };

  it("lists the requests and the notes and offers to send and start", () => {
    const el = document.createElement("div");
    let confirmed = 0;
    renderRipPlan(el, plan, () => confirmed++, () => {});
    expect(el.textContent).toContain("coverartarchive.org");
    expect(el.textContent).toContain("No names were chosen.");
    button(el, "Send").click();
    expect(confirmed).toBe(1);
  });

  it("can be cancelled", () => {
    const el = document.createElement("div");
    let cancelled = 0;
    renderRipPlan(el, plan, () => {}, () => cancelled++);
    button(el, "Cancel").click();
    expect(cancelled).toBe(1);
  });
});

describe("ProgressView", () => {
  it("shows a bar per track that moves with the engine's progress", () => {
    const el = document.createElement("div");
    const view = new ProgressView(el, () => {});
    view.handle({ event: "track_start", track: 1, first_lba: 0, last_lba: 999, sectors: 1000 });
    view.handle({ event: "progress", track: 1, pass: 1, done: 500, total: 1000 });
    const bar = el.querySelector("progress") as HTMLProgressElement;
    expect(bar.value).toBe(500);
    expect(bar.max).toBe(1000);
    expect(el.textContent).toContain("pass 1");
    expect(el.textContent).toContain("50%");
    view.handle({ event: "progress", track: 1, pass: 2, done: 100, total: 1000 });
    expect(el.textContent).toContain("pass 2");
    view.handle({ event: "encoding", track: 1 });
    expect(el.textContent).toContain("encoding");
    view.handle({ event: "track_done", track: 1, status: "secure" });
    expect(el.textContent).toContain("secure");
  });

  it("names a re-read and a step as they happen", () => {
    const el = document.createElement("div");
    const view = new ProgressView(el, () => {});
    view.handle({ event: "track_start", track: 2, first_lba: 0, last_lba: 9, sectors: 10 });
    view.handle({ event: "retry", track: 2, lba: 7 });
    expect(el.textContent).toContain("re-reading");
    view.handle({ event: "step", name: "subchannel", state: "started", detail: "" });
    expect(el.textContent).toContain("subchannel");
  });

  it("has a Cancel button that asks to cancel", () => {
    const el = document.createElement("div");
    let cancelled = 0;
    new ProgressView(el, () => cancelled++);
    button(el, "Cancel").click();
    expect(cancelled).toBe(1);
  });

  it("ignores progress for a track it has not been told about", () => {
    const el = document.createElement("div");
    const view = new ProgressView(el, () => {});
    expect(() =>
      view.handle({ event: "progress", track: 9, pass: 1, done: 1, total: 2 }),
    ).not.toThrow();
  });
});

describe("ProgressView overall line", () => {
  it("shows the overall percentage it is told", () => {
    const el = document.createElement("div");
    const view = new ProgressView(el, () => {});
    view.setOverall(0.4267);
    expect(el.textContent).toContain("Overall: 42%");
    view.setOverall(1);
    expect(el.textContent).toContain("Overall: 100%");
  });
});

describe("timing in the Rip screen", () => {
  it("tells the caller when the scan option changes", () => {
    const el = document.createElement("div");
    const seen: boolean[] = [];
    renderRipOptions(el, true, () => {}, (scan) => seen.push(scan));
    const box = el.querySelector("#opt-scan") as HTMLInputElement;
    box.checked = false;
    box.dispatchEvent(new Event("change"));
    box.checked = true;
    box.dispatchEvent(new Event("change"));
    expect(seen).toEqual([false, true]);
  });

  it("shows the engine's eta in the progress view", () => {
    const el = document.createElement("div");
    const view = new ProgressView(el, () => {});
    view.handle({
      event: "eta",
      elapsed: 61,
      remaining: 600,
      estimating: true,
      speed_x: null,
      fraction: 0.1,
    });
    expect(el.textContent).toContain("Elapsed 1 min 1 s");
    expect(el.textContent).toContain("estimating");
  });

  it("says how long the rip took on the result", () => {
    const el = document.createElement("div");
    renderResult(el, finished(), () => {});
    expect(el.textContent).toContain("Took 11 min 42 s");
  });
});

describe("renderResult with a cover", () => {
  const PNG = "data:image/png;base64,iVBORw0KGgo=";

  it("shows the cover next to the result", () => {
    const el = document.createElement("div");
    renderResult(el, finished(), () => {}, PNG);
    const img = el.querySelector("img.cover") as HTMLImageElement;
    expect(img.getAttribute("src")).toBe(PNG);
  });

  it("shows no picture when there is none or it is not an inline picture", () => {
    for (const url of [null, "https://example.org/x.png", "javascript:alert(1)"]) {
      const el = document.createElement("div");
      renderResult(el, finished(), () => {}, url);
      expect(el.querySelector("img"), String(url)).toBeNull();
    }
  });
});

describe("renderResult", () => {
  it("shows the engine's state words and every track's status", () => {
    const el = document.createElement("div");
    renderResult(el, finished(), () => {});
    expect(el.textContent).toContain("Securely extracted, not database verified");
    expect(el.textContent).toContain("secure_after_retries");
    expect(el.textContent).toContain("does not mean the rip is defective");
    expect(el.textContent).toContain("D:\\Rips\\Band\\Album");
  });

  it("uses whatever state the engine reports, without judging it", () => {
    const el = document.createElement("div");
    renderResult(
      el,
      finished({ state: "needs_attention", state_text: "Needs attention" }),
      () => {},
    );
    expect(el.textContent).toContain("Needs attention");
    expect(el.textContent).not.toContain("Securely");
  });

  it("shows the engine's FLAC check words and its cancelled line, and never FAILED for a cancel", () => {
    const el = document.createElement("div");
    renderResult(
      el,
      finished({
        state: "needs_attention",
        state_text: "Needs attention",
        run_status: "cancelled",
        run_text: "Cancelled by you. The rip stopped before it finished.",
        tracks: [
          {
            number: 1,
            status: "incomplete",
            flac_ok: false,
            flac_check: "not run (the rip was cancelled)",
            database_match: false,
            file: "track01.pcm.partial",
          },
        ],
      }),
      () => {},
    );
    expect(el.textContent).toContain("Cancelled by you.");
    expect(el.textContent).toContain("not run (the rip was cancelled)");
    expect(el.textContent).not.toContain("FAILED");
  });

  it("lists the tracks that failed, with the engine's reason for each", () => {
    const el = document.createElement("div");
    renderResult(
      el,
      finished({
        state: "needs_attention",
        state_text: "Needs attention",
        run_status: "timed_out",
        run_text: "At least one track took too long and was given up on.",
        failed_tracks: [
          { number: 12, reason: "it did not finish within the time allowed for a track (30 minutes)" },
          { number: 13, reason: "not started: the time allowed for the disc (10 hours) ran out" },
        ],
      }),
      () => {},
    );
    expect(el.textContent).toContain("2 tracks failed");
    expect(el.textContent).toContain("Track 12: it did not finish within the time allowed for a track (30 minutes)");
    expect(el.textContent).toContain("Track 13: not started");
  });

  it("says nothing about failures when none failed, or when an older engine sends no list", () => {
    const el = document.createElement("div");
    renderResult(el, finished({ failed_tracks: [] }), () => {});
    expect(el.textContent).not.toContain("failed");
    renderResult(el, finished(), () => {});
    expect(el.textContent).not.toContain("failed");
  });

  it("shows no cancelled line when the engine sends none", () => {
    const el = document.createElement("div");
    renderResult(el, finished(), () => {});
    expect(el.textContent).not.toContain("Cancelled");
  });

  it("opens the folder on request", () => {
    const el = document.createElement("div");
    let opened = 0;
    renderResult(el, finished(), () => opened++);
    button(el, "Open folder").click();
    expect(opened).toBe(1);
  });

  it("shows text as text", () => {
    const el = document.createElement("div");
    renderResult(
      el,
      finished({
        tracks: [
          {
            number: 1,
            status: "secure",
            flac_ok: true,
            flac_check: "passed",
            database_match: false,
            file: "<img src=x onerror=alert(1)>.flac",
          },
        ],
      }),
      () => {},
    );
    expect(el.querySelector("img")).toBeNull();
  });
});

describe("renderStopped", () => {
  it("says a choice is needed and that nothing was replaced", () => {
    const el = document.createElement("div");
    const e: StoppedEvent = {
      event: "stopped",
      kind: "needs_choice",
      message: "x/01.flac already exists",
    };
    renderStopped(el, e);
    expect(el.textContent).toContain("already exists");
    expect(el.textContent).toContain("Nothing was ripped");
  });

  it("says a rip failed", () => {
    const el = document.createElement("div");
    renderStopped(el, { event: "stopped", kind: "failed", message: "no table of contents" });
    expect(el.textContent).toContain("stopped");
    expect(el.textContent).toContain("no table of contents");
  });
});
