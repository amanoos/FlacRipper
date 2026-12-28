// Starts the page: connects the bridge to the host, lists the drives, shows the disc in the
// chosen one, and runs the Names and Settings screens. Presentation only; every fact on screen
// comes from the engine in a reply. The page asks for an online lookup only in two steps: it
// first asks the engine what would be sent and shows that, and sends the lookup (with
// confirmed:true) only when the person presses the button that says so.

import {
  Bridge,
  type CandidateView,
  type ChosenView,
  type CoverFetchView,
  type CoverPlanView,
  type DiscView,
  type DriveView,
  type PlanView,
  type ProfilesView,
  type RipOptions,
  type RipPlanView,
  type SettingsView,
  type StagedCoverView,
} from "./bridge";
import { DiscArt, overallFraction } from "./screens/art";
import { estimateSentence } from "./screens/timing";
import {
  renderCoverDropOnly,
  renderCoverOffer,
  renderCoverOwn,
  renderCoverPlan,
  renderCoverReplace,
  renderCoverResult,
} from "./screens/cover";
import { renderDisc, renderDrives } from "./screens/disc";
import { ExportScreen } from "./screens/export";
import { renderProfiles } from "./screens/profile";
import {
  ProgressView,
  renderResult,
  renderRipOptions,
  renderRipPlan,
  renderStopped,
} from "./screens/rip";
import {
  appendReleaseForm,
  appendSearchForm,
  appendTryOtherSources,
  renderCandidates,
  renderChosen,
  renderPlan,
  renderSettings,
} from "./screens/names";

declare global {
  interface Window {
    ipc?: { postMessage(message: string): void };
    __bridge_receive?: (text: string) => void;
  }
}

function byId(id: string): HTMLElement {
  const node = document.getElementById(id);
  if (!node) throw new Error(`the page has no #${id}`);
  return node;
}

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

export async function start(bridge: Bridge): Promise<void> {
  const status = byId("status");
  const drivesBox = byId("drives");
  const discBox = byId("disc");
  const namesBox = byId("names");
  // The cover lookup sits under the names. A page without the element gets one made for it.
  const coverBox =
    document.getElementById("cover-lookup") ??
    (() => {
      const made = document.createElement("div");
      made.id = "cover-lookup";
      namesBox.insertAdjacentElement("afterend", made);
      return made;
    })();
  // The release address field sits under the names too, and outlives what the names box shows.
  const releaseBox =
    document.getElementById("release-lookup") ??
    (() => {
      const made = document.createElement("div");
      made.id = "release-lookup";
      namesBox.insertAdjacentElement("afterend", made);
      return made;
    })();
  const settingsBox = byId("settings");
  const profileBox = byId("profile");
  const ripBox = byId("rip");
  const progressBox = byId("progress");
  const resultBox = byId("result");
  const estimateBox = byId("estimate");
  const art = new DiscArt(byId("art"));
  let selected: string | null = null;
  /** Counts the discs loaded, so an answer for an earlier disc is never shown for a later one. */
  let discGeneration = 0;
  let progress: ProgressView | null = null;
  let coverUrl: string | null = null;
  let audioTracks = 0;
  let tracksDone = 0;

  const say = (text: string) => {
    status.textContent = text;
  };

  // ---- names ----

  function offerLookup(letter: string): void {
    const ask = document.createElement("button");
    ask.type = "button";
    ask.textContent = "Look up names online ...";
    ask.addEventListener("click", () => void showPlan(letter));
    const note = document.createElement("p");
    note.className = "note";
    note.textContent =
      "The lookup is sent by itself when a disc is loaded; this is for trying again. You see the request and agree first. Without names the tracks get plain numbers.";
    namesBox.replaceChildren(ask, note);
  }

  async function showPlan(letter: string): Promise<void> {
    try {
      const plan = await bridge.request<PlanView>("plan_lookup", { drive: letter });
      renderPlan(
        namesBox,
        plan,
        () => void lookup(letter),
        () => offerLookup(letter),
      );
    } catch (e) {
      say(message(e));
    }
  }

  /**
   * The disc lookup. The person asked for it to go out by itself when a disc is loaded, so it is
   * sent with `confirmed: true` without the plan screen; the engine still sends nothing when the
   * answer is already saved. The cover lookup keeps its own confirmation.
   */
  async function lookup(letter: string): Promise<void> {
    const mine = discGeneration;
    say("Looking up this disc's names ...");
    namesBox.replaceChildren(
      Object.assign(document.createElement("p"), {
        className: "note",
        textContent:
          "Asking MusicBrainz for this disc (musicbrainz.org, one lookup). If it cannot name it, CTDB (db.cue.tools) is asked, once ...",
      }),
    );
    try {
      const { candidates, notes, keep_names } = await bridge.request<{
        candidates: CandidateView[];
        notes: string[];
        keep_names: boolean;
      }>("lookup", { drive: letter, confirmed: true });
      if (mine !== discGeneration) return; // another disc was loaded meanwhile
      const only = candidates.length === 1 ? candidates[0] : undefined;
      if (only && only.source === "musicbrainz" && !only.approximate && !keep_names) {
        // One exact release: no choice to make, so its names are kept at once.
        await choose(letter, only, candidates);
        if (mine !== discGeneration) return;
        say("MusicBrainz listed one release; its names were kept as a draft for the rip.");
        return;
      }
      showCandidates(letter, candidates, notes);
      // Nothing listed for this disc: the person can search by album name instead.
      if (candidates.length === 0) appendSearchForm(namesBox, (text) => void search(letter, text));
      say(
        keep_names
          ? "The names chosen earlier are kept; choosing a release replaces them."
          : "The lookup answered.",
      );
    } catch (e) {
      if (mine !== discGeneration) return;
      say(message(e));
      offerLookup(letter);
      appendSearchForm(namesBox, (text) => void search(letter, text));
    } finally {
      if (mine === discGeneration) showReleaseForm(letter);
    }
  }

  function showReleaseForm(letter: string): void {
    appendReleaseForm(releaseBox, (text) => void lookupRelease(letter, text));
  }

  /**
   * A release the person named by its address. Pressing the button is the confirmation for the
   * one request. The release is shown, not kept: Use this release keeps it, and sends nothing.
   */
  async function lookupRelease(letter: string, text: string): Promise<void> {
    const mine = discGeneration;
    say("Asking MusicBrainz for that release ...");
    try {
      const { candidates } = await bridge.request<{ candidates: CandidateView[] }>(
        "lookup_release",
        { drive: letter, text, confirmed: true },
      );
      if (mine !== discGeneration) return;
      renderCandidates(namesBox, candidates, (_, chosen) => void chooseRelease(letter, chosen));
      say("MusicBrainz answered. Check the release, then press Use this release.");
    } catch (e) {
      if (mine !== discGeneration) return;
      say(message(e));
    }
  }

  async function chooseRelease(letter: string, release: CandidateView): Promise<void> {
    const mine = discGeneration;
    try {
      const chosen = await bridge.request<ChosenView>("choose_release", {
        drive: letter,
        release_id: release.release_id,
      });
      if (mine !== discGeneration) return;
      renderChosen(namesBox, chosen);
      say("Names kept as a draft for the rip.");
      void fetchCover(letter);
    } catch (e) {
      if (mine !== discGeneration) return;
      say(message(e));
    }
  }

  /** The releases of the disc lookup, with the button for another source while one is left. */
  function showCandidates(letter: string, candidates: CandidateView[], notes: string[] = []): void {
    renderCandidates(
      namesBox,
      candidates,
      (_, chosen) => void choose(letter, chosen, candidates),
      notes,
    );
    offerOtherSources(letter, candidates);
  }

  /**
   * CTDB is left to ask when everything listed is MusicBrainz's. With nothing listed, the lookup
   * has already asked it.
   */
  function offerOtherSources(letter: string, listed: CandidateView[]): void {
    if (listed.length === 0 || listed.some((c) => c.source !== "musicbrainz")) return;
    appendTryOtherSources(namesBox, () => void tryOtherSources(letter, listed));
  }

  async function tryOtherSources(letter: string, listed: CandidateView[]): Promise<void> {
    const mine = discGeneration;
    say("Asking CTDB (db.cue.tools) ...");
    try {
      const { candidates } = await bridge.request<{ candidates: CandidateView[] }>("lookup_more", {
        drive: letter,
        source: "ctdb",
        confirmed: true,
      });
      if (mine !== discGeneration) return;
      if (candidates.length === 0) {
        say("CTDB names no release for this disc.");
        return;
      }
      showCandidates(letter, [...listed, ...candidates]);
      say("CTDB answered.");
    } catch (e) {
      if (mine !== discGeneration) return;
      say(message(e));
    }
  }

  /**
   * The search by album name, for a disc MusicBrainz knows nothing about. The person typed the
   * text and pressed Search, which is the confirmation for the one request it sends.
   */
  async function search(letter: string, text: string): Promise<void> {
    const mine = discGeneration;
    say("Searching MusicBrainz ...");
    try {
      const { candidates } = await bridge.request<{ candidates: CandidateView[] }>("search_names", {
        drive: letter,
        text,
        confirmed: true,
      });
      if (mine !== discGeneration) return;
      renderCandidates(namesBox, candidates, (index) => void chooseFound(letter, index));
      appendSearchForm(namesBox, (again) => void search(letter, again));
      say(
        candidates.length === 0
          ? "MusicBrainz lists no release with that name and this many tracks."
          : "MusicBrainz answered the search.",
      );
    } catch (e) {
      if (mine !== discGeneration) return;
      say(message(e));
    }
  }

  async function chooseFound(letter: string, index: number): Promise<void> {
    const mine = discGeneration;
    say("Asking MusicBrainz for that release's tracks ...");
    try {
      const chosen = await bridge.request<ChosenView>("choose_found", {
        drive: letter,
        index,
        confirmed: true,
      });
      if (mine !== discGeneration) return;
      renderChosen(namesBox, chosen);
      say("Names kept as a draft for the rip.");
      void fetchCover(letter);
    } catch (e) {
      if (mine !== discGeneration) return;
      say(message(e));
    }
  }

  async function choose(
    letter: string,
    release: CandidateView,
    listed: CandidateView[],
  ): Promise<void> {
    try {
      const chosen = await bridge.request<ChosenView>("choose_names", {
        drive: letter,
        index: release.index,
        source: release.source,
      });
      renderChosen(namesBox, chosen);
      offerOtherSources(letter, listed);
      if (release.release_id === null) {
        say(
          "Names kept as a draft for the rip. They have no MusicBrainz release, so no cover is looked up; you can drop your own picture on the window.",
        );
        return;
      }
      say("Names kept as a draft for the rip.");
      void fetchCover(letter);
    } catch (e) {
      say(message(e));
    }
  }

  // ---- the cover, asked for on its own and seen before any rip ----
  // Choosing a release sends the cover request by itself (the owner's decision of 2026-11-07).
  // When a disc is read with names chosen earlier and no cover saved, the button is offered.

  function offerCover(letter: string): void {
    renderCoverOffer(coverBox, () => void showCoverPlan(letter));
  }

  /**
   * When a disc is read: sends nothing. If names are already chosen the offer appears at once,
   * and a cover saved earlier is shown without any request.
   */
  async function probeCover(letter: string): Promise<void> {
    try {
      const plan = await bridge.request<CoverPlanView>("plan_cover", { drive: letter });
      if (plan.have_cover) {
        await showSavedCover(letter, plan);
      } else if (plan.requests.length > 0) {
        offerCover(letter);
      } else {
        renderCoverDropOnly(coverBox);
      }
    } catch {
      // The offer simply does not appear; the rip and its own cover option still work.
    }
  }

  async function showSavedCover(letter: string, plan: CoverPlanView): Promise<void> {
    await refreshCover(letter);
    renderCoverResult(
      coverBox,
      { state: "already_saved", detail: plan.notes.join(" "), data_url: coverUrl },
      () => offerCover(letter),
      () => void removeCover(letter),
    );
  }

  // ---- the person's own picture: the engine holds the dropped file; the page never has a path ----

  async function takeDrop(): Promise<void> {
    const letter = selected;
    if (!letter || audioTracks === 0) {
      say("Read an audio disc first, then drop the picture again.");
      return;
    }
    const mine = discGeneration;
    try {
      const staged = await bridge.request<StagedCoverView>("stage_cover", { drive: letter });
      if (mine !== discGeneration) return;
      if (!staged.has_current) {
        await applyCover(letter, staged, false);
        return;
      }
      renderCoverReplace(
        coverBox,
        staged,
        () => void applyCover(letter, staged, true),
        () => void keepCover(letter),
      );
    } catch (e) {
      say(message(e));
    }
  }

  async function applyCover(letter: string, staged: StagedCoverView, replace: boolean): Promise<void> {
    try {
      const { data_url } = await bridge.request<{ data_url: string | null }>("apply_cover", {
        drive: letter,
        replace,
      });
      coverUrl = data_url;
      art.setCover(data_url);
      renderCoverOwn(coverBox, { ...staged, data_url: data_url ?? staged.data_url }, () => void removeCover(letter));
      say("Your picture is the cover.");
    } catch (e) {
      say(message(e));
    }
  }

  async function keepCover(letter: string): Promise<void> {
    try {
      await bridge.request("discard_cover");
    } catch (e) {
      say(message(e));
    }
    await probeCover(letter);
  }

  async function removeCover(letter: string): Promise<void> {
    try {
      await bridge.request("remove_cover", { drive: letter });
    } catch (e) {
      say(message(e));
      return;
    }
    coverUrl = null;
    art.setCover(null);
    say("The cover was removed.");
    await probeCover(letter);
  }

  async function showCoverPlan(letter: string): Promise<void> {
    try {
      const plan = await bridge.request<CoverPlanView>("plan_cover", { drive: letter });
      if (plan.have_cover) {
        await showSavedCover(letter, plan);
        return;
      }
      renderCoverPlan(
        coverBox,
        plan,
        () => void fetchCover(letter),
        () => offerCover(letter),
      );
    } catch (e) {
      say(message(e));
    }
  }

  async function fetchCover(letter: string): Promise<void> {
    const mine = discGeneration;
    say("Asking the Cover Art Archive ...");
    try {
      const result = await bridge.request<CoverFetchView>("fetch_cover", {
        drive: letter,
        confirmed: true,
      });
      if (mine !== discGeneration) return;
      coverUrl = result.data_url;
      art.setCover(result.data_url);
      renderCoverResult(
        coverBox,
        result,
        () => offerCover(letter),
        () => void removeCover(letter),
      );
      say(
        result.state === "none"
          ? "The Cover Art Archive has no front cover for this release."
          : "The cover is here.",
      );
    } catch (e) {
      if (mine !== discGeneration) return;
      say(message(e));
      offerCover(letter);
    }
  }

  // ---- the cover (decoration: the engine hands over the one stored for this disc) ----

  async function refreshCover(letter: string): Promise<void> {
    try {
      const { data_url } = await bridge.request<{ data_url: string | null }>("get_cover", {
        drive: letter,
      });
      coverUrl = data_url;
      art.setCover(data_url);
    } catch {
      coverUrl = null;
      art.setCover(null);
    }
  }

  // ---- how long it will take (the engine works it out; the page only words it) ----

  async function refreshEstimate(letter: string, scan: boolean): Promise<void> {
    try {
      const plan = await bridge.request<RipPlanView>("plan_rip", {
        drive: letter,
        cover: false,
        subchannel: scan,
      });
      estimateBox.textContent = plan.estimate ? estimateSentence(plan.estimate) : "";
    } catch {
      estimateBox.textContent = "";
    }
  }

  // ---- rip ----

  const ejectButton = document.getElementById("eject") as HTMLButtonElement | null;

  const setRipEnabled = (enabled: boolean) => {
    const submit = ripBox.querySelector<HTMLButtonElement>("button[type=submit]");
    if (submit) submit.disabled = !enabled;
    // The disc being read must not be taken away: no eject while a rip runs.
    if (ejectButton) ejectButton.disabled = !enabled;
  };

  async function beginRip(letter: string, options: RipOptions): Promise<void> {
    try {
      // What the rip would do and send is shown first; a rip that sends nothing and has nothing
      // to tell goes straight ahead.
      const plan = await bridge.request<RipPlanView>("plan_rip", {
        drive: letter,
        cover: options.cover,
        subchannel: options.subchannel,
      });
      if (plan.requests.length === 0 && plan.notes.length === 0 && !options.cover) {
        await startRip(letter, options, false);
        return;
      }
      renderRipPlan(
        progressBox,
        plan,
        () => void startRip(letter, options, true),
        () => progressBox.replaceChildren(),
      );
    } catch (e) {
      say(message(e));
    }
  }

  async function startRip(letter: string, options: RipOptions, confirmed: boolean): Promise<void> {
    resultBox.replaceChildren();
    progress = new ProgressView(progressBox, () => void cancelRip());
    tracksDone = 0;
    art.setProgress(0);
    art.setSpinning(true);
    setRipEnabled(false);
    try {
      await bridge.request("start", { drive: letter, ...options, ...(confirmed ? { confirmed: true } : {}) });
      say("The rip started.");
    } catch (e) {
      progress = null;
      progressBox.replaceChildren();
      art.setSpinning(false);
      art.setProgress(null);
      setRipEnabled(true);
      say(message(e));
    }
  }

  async function cancelRip(): Promise<void> {
    try {
      const { cancelled } = await bridge.request<{ cancelled: boolean }>("cancel");
      say(cancelled ? "Cancelling: the rip stops at the next safe point." : "No rip is running.");
    } catch (e) {
      say(message(e));
    }
  }

  async function openFolder(): Promise<void> {
    try {
      await bridge.request("open_folder");
    } catch (e) {
      say(message(e));
    }
  }

  // ---- the export of a ripped disc: a screen of its own, with its own events ----
  const exportBox = document.getElementById("export");
  const exportScreen = exportBox ? new ExportScreen(exportBox, bridge, say) : null;

  bridge.onEvent((event) => {
    if (event.event === "dropped") {
      void takeDrop();
    } else if (event.event === "finished") {
      progress = null;
      setRipEnabled(true);
      art.setSpinning(false);
      art.setProgress(null);
      progressBox.replaceChildren();
      const letter = selected;
      void (letter ? refreshCover(letter) : Promise.resolve()).then(() => {
        renderResult(resultBox, event, () => void openFolder(), coverUrl);
        say("The rip ended.");
      });
    } else if (event.event === "stopped") {
      progress = null;
      setRipEnabled(true);
      art.setSpinning(false);
      art.setProgress(null);
      progressBox.replaceChildren();
      renderStopped(resultBox, event);
      say(event.kind === "needs_choice" ? "A choice is needed." : "The rip stopped.");
    } else {
      if (event.event === "track_done") tracksDone += 1;
      if (event.event === "progress") {
        const fraction = overallFraction(audioTracks, tracksDone, event.pass, event.done, event.total);
        art.setProgress(fraction);
        progress?.setOverall(fraction);
      }
      if (event.event === "step" && event.name === "cover" && event.state === "done" && selected) {
        const view = progress;
        void refreshCover(selected).then(() => view?.showCover(coverUrl));
      }
      progress?.handle(event);
    }
  });

  // ---- disc ----

  async function showDisc(letter: string): Promise<void> {
    selected = letter;
    discGeneration += 1;
    audioTracks = 0;
    say(`Reading the disc in ${letter}: ...`);
    discBox.replaceChildren();
    namesBox.replaceChildren();
    releaseBox.replaceChildren();
    coverBox.replaceChildren();
    ripBox.replaceChildren();
    estimateBox.textContent = "";
    coverUrl = null;
    art.setCover(null);
    try {
      const disc = await bridge.request<DiscView>("read_disc", { drive: letter });
      audioTracks = disc.tracks.filter((t) => t.is_audio).length;
      void refreshCover(letter);
      if (disc.state !== "data") void probeCover(letter);
      renderDisc(discBox, disc);
      say(`Read the disc in ${letter}:.`);
      if (disc.state !== "data") void lookup(letter);
      renderRipOptions(
        ripBox,
        disc.state !== "data",
        (options) => void beginRip(letter, options),
        (scan) => void refreshEstimate(letter, scan),
      );
      if (disc.state !== "data") void refreshEstimate(letter, true);
    } catch (e) {
      say(`${letter}: ${message(e)}`);
    }
  }

  async function refresh(): Promise<void> {
    say("Looking for optical drives ...");
    try {
      const { drives } = await bridge.request<{ drives: DriveView[] }>("list_drives");
      const pick = (letter: string) => {
        renderDrives(drivesBox, drives, letter, pick);
        void showDisc(letter);
      };
      const first = drives.find((d) => d.letter === selected) ?? drives[0];
      renderDrives(drivesBox, drives, first?.letter ?? null, pick);
      if (first) await showDisc(first.letter);
      else say("No optical drive was found.");
    } catch (e) {
      say(message(e));
    }
  }

  // ---- settings ----

  async function showSettings(): Promise<void> {
    try {
      const current = await bridge.request<SettingsView>("get_settings");
      renderSettings(settingsBox, current, (values) => void saveSettings(values));
    } catch (e) {
      say(message(e));
    }
  }

  async function saveSettings(values: { out_dir: string; contact: string }): Promise<void> {
    try {
      const saved = await bridge.request<SettingsView>("set_settings", values);
      renderSettings(settingsBox, saved, (v) => void saveSettings(v));
      void exportScreen?.load();
      say("Settings saved.");
    } catch (e) {
      say(message(e));
    }
  }

  // ---- the drive profile ----
  // The engine builds it the first time the program runs; the page only asks for it and shows it.

  function showProfiles(view: ProfilesView): void {
    renderProfiles(profileBox, view.drives, {
      onSetOffset: (key, samples) => void changeOffset(key, samples),
      onBadOffset: () => say("Enter a whole number of samples, or leave the field empty."),
      onRebuild: () => void rebuildProfiles(),
    });
  }

  async function loadProfiles(): Promise<void> {
    try {
      showProfiles(await bridge.request<ProfilesView>("get_profiles"));
    } catch (e) {
      say(message(e));
    }
  }

  async function rebuildProfiles(): Promise<void> {
    try {
      showProfiles(await bridge.request<ProfilesView>("rebuild_profiles"));
      say("The drive profile was built again.");
    } catch (e) {
      say(message(e));
    }
  }

  async function changeOffset(key: string, samples: number | null): Promise<void> {
    try {
      showProfiles(await bridge.request<ProfilesView>("set_offset", { key, samples }));
      say(samples === null ? "The offset was cleared." : "The offset was saved.");
    } catch (e) {
      say(message(e));
    }
  }

  // ---- changing the disc: the engine opens the tray; the page forgets the old disc ----

  async function eject(): Promise<void> {
    if (!selected) {
      say("No drive is chosen.");
      return;
    }
    try {
      await bridge.request("eject", { drive: selected });
    } catch (e) {
      say(message(e));
      return;
    }
    // What was on screen belonged to the disc that has just left.
    namesBox.replaceChildren();
    releaseBox.replaceChildren();
    coverBox.replaceChildren();
    ripBox.replaceChildren();
    resultBox.replaceChildren();
    estimateBox.textContent = "";
    coverUrl = null;
    audioTracks = 0;
    art.setCover(null);
    discBox.replaceChildren(
      Object.assign(document.createElement("p"), {
        textContent: "The tray is open. Put in the next disc, close the tray and press Look again.",
      }),
    );
    say("The tray is open.");
  }

  ejectButton?.addEventListener("click", () => void eject());
  byId("refresh").addEventListener("click", () => void refresh());
  await refresh();
  await loadProfiles();
  await showSettings();
  await exportScreen?.load();
}

if (typeof window !== "undefined" && window.ipc) {
  const ipc = window.ipc;
  const bridge = new Bridge({ post: (m) => ipc.postMessage(m) });
  window.__bridge_receive = (text) => bridge.receive(text);
  void start(bridge);
}
