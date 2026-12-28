// The Export screen: a processed copy of a ripped disc, made with a sound profile. The page knows
// albums and profiles by their ids only; the engine finds the folders, does the work and words the
// result. An earlier export is replaced only after the person was asked. All text goes in as text,
// never as markup.

import type {
  AlbumsView,
  Bridge,
  ExportEvent,
  ExportFinishedEvent,
  ExportPlanView,
  ExportStoppedEvent,
  JobEvent,
  SoundProfilesView,
} from "../bridge";
import { formatDuration } from "./timing";

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  text?: string,
  attrs: Record<string, string> = {},
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (text !== undefined) node.textContent = text;
  for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, v);
  return node;
}

function button(text: string, onClick: () => void, primary = false): HTMLButtonElement {
  const b = el("button", text, { type: "button", class: primary ? "primary" : "secondary" });
  b.addEventListener("click", onClick);
  return b;
}

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

interface Choice {
  album: string;
  profile: string;
  bits: number;
}

/** Live progress of a running export, one line per track, fed with the engine's events. */
class ExportProgress {
  private readonly rows = new Map<number, { bar: HTMLProgressElement; phase: HTMLElement }>();
  private readonly list = el("ul", undefined, { class: "tracks" });
  private readonly overall = el("p", "Overall: 0%", { class: "overall" });

  constructor(into: HTMLElement, onCancel: () => void) {
    const cancel = button("Cancel the export", onCancel);
    into.replaceChildren(
      el("h3", "Exporting"),
      this.overall,
      el("p", "The whole disc is read and measured first, then the new files are written.", {
        class: "note",
      }),
      cancel,
      this.list,
    );
    cancel.focus();
  }

  update(event: Extract<ExportEvent, { event: "export_progress" }>): void {
    this.overall.textContent = `Overall: ${event.percent}%`;
    let row = this.rows.get(event.track);
    if (!row) {
      const bar = el("progress", undefined, {
        max: "100",
        value: "0",
        "aria-label": `Track ${event.track}`,
      });
      const phase = el("span", "", { class: "phase" });
      const item = el("li");
      item.append(el("span", `Track ${event.track}`, { class: "name" }), bar, phase);
      this.list.append(item);
      row = { bar, phase };
      this.rows.set(event.track, row);
    }
    row.bar.value = event.track_percent;
    row.phase.textContent = `${event.stage}: ${event.track_percent}%`;
  }
}

export class ExportScreen {
  private readonly optionsBox = el("div");
  private readonly progressBox = el("div");
  private readonly resultBox = el("div");
  private progress: ExportProgress | null = null;
  /** The last choice made, kept when the lists are loaded again. */
  private choice: Partial<Choice> = {};
  /** Counts the choices, so an answer for an earlier one is never shown for a later one. */
  private generation = 0;
  private plan: ExportPlanView | null = null;
  private fields: HTMLFieldSetElement | null = null;
  private submit: HTMLButtonElement | null = null;
  private readonly planBox = el("div", undefined, { "aria-live": "polite" });

  constructor(
    into: HTMLElement,
    private readonly bridge: Bridge,
    private readonly say: (text: string) => void,
  ) {
    into.replaceChildren(this.optionsBox, this.progressBox, this.resultBox);
    bridge.onEvent((event) => this.handle(event));
  }

  /** Load the albums and profiles. `newest` chooses the disc ripped last, else the choice stays. */
  async load(newest = false): Promise<void> {
    if (this.progress) return;
    try {
      const albums = await this.bridge.request<AlbumsView>("list_albums");
      const profiles = await this.bridge.request<SoundProfilesView>("list_sound_profiles");
      if (this.progress) return;
      if (newest) delete this.choice.album;
      this.renderOptions(albums, profiles);
    } catch (e) {
      this.optionsBox.replaceChildren(
        el("p", `The ripped discs could not be listed: ${message(e)}`),
        button("Look for albums again", () => void this.load()),
      );
    }
  }

  private renderOptions(albums: AlbumsView, profiles: SoundProfilesView): void {
    const again = button("Look for albums again", () => void this.load());
    const intro = el(
      "p",
      "Makes a copy of a ripped disc with its sound changed by a sound profile, in a folder of its own. The ripped files are only read, never changed.",
      { class: "note" },
    );
    const unreadable =
      albums.unreadable > 0
        ? [el("p", `${albums.unreadable} folder(s) could not be looked into.`, { class: "note" })]
        : [];
    if (albums.albums.length === 0) {
      this.fields = null;
      this.submit = null;
      this.optionsBox.replaceChildren(
        intro,
        el("p", "There are no ripped discs in the output folder yet. Rip a disc, or choose the folder with your rips in Settings."),
        ...unreadable,
        again,
      );
      return;
    }

    const select = (id: string, label: string, options: Array<[string, string]>, chosen?: string) => {
      const node = el("select", undefined, { id });
      for (const [value, text] of options) node.append(el("option", text, { value }));
      if (chosen !== undefined && options.some(([value]) => value === chosen)) node.value = chosen;
      return { node, parts: [el("label", label, { for: id }), node] };
    };
    const album = select(
      "export-album",
      "Album",
      albums.albums.map((a) => [a.id, `${a.name} (${a.tracks} ${a.tracks === 1 ? "track" : "tracks"})`]),
      this.choice.album,
    );
    const profile = select(
      "export-profile",
      "Sound profile",
      profiles.profiles.map((p) => [p.id, p.neutral ? `${p.name} (changes nothing)` : p.name]),
      this.choice.profile,
    );
    const bits = select(
      "export-bits",
      "Bits per sample",
      [
        ["24", "24"],
        ["16", "16 (as on the CD)"],
      ],
      this.choice.bits === undefined ? undefined : String(this.choice.bits),
    );
    const bitsNote = el("p", "", { class: "note" });
    const read = () => {
      this.choice = {
        album: album.node.value,
        profile: profile.node.value,
        bits: Number(bits.node.value),
      };
      bitsNote.textContent =
        bits.node.value === "24"
          ? "24 bits keep the precision of the processing. They add no detail that was not on the CD."
          : "";
      void this.refreshPlan();
    };
    for (const s of [album, profile, bits]) s.node.addEventListener("change", read);

    const submit = el("button", "Export", { type: "submit" });
    const fields = el("fieldset");
    fields.append(...album.parts, ...profile.parts, ...bits.parts, bitsNote, this.planBox, submit);
    const form = el("form");
    form.append(fields);
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      if (this.plan?.replaces) this.askToReplace(this.plan);
      else if (this.plan) void this.begin(false);
    });
    this.fields = fields;
    this.submit = submit;

    const own = el("details");
    own.append(
      el("summary", "Your own sound profiles"),
      el("p", `Put them as .json files in ${profiles.folder}, then look again.`),
    );
    const invalid = profiles.invalid.map((i) =>
      el("p", `${i.file} cannot be used: ${i.error}`, { class: "warning" }),
    );
    this.optionsBox.replaceChildren(intro, form, ...unreadable, ...invalid, own, again);
    read();
  }

  /** Ask the engine what this choice would do, and show where the files would go. */
  private async refreshPlan(): Promise<void> {
    const mine = ++this.generation;
    this.plan = null;
    if (this.submit) this.submit.disabled = true;
    this.progressBox.replaceChildren();
    try {
      const plan = await this.bridge.request<ExportPlanView>("plan_export", { ...this.choice });
      if (mine !== this.generation) return;
      this.plan = plan;
      const lines = [el("p", `New folder: ${plan.destination}`, { class: "path" })];
      if (plan.replaces) {
        lines.push(el("p", "There is an earlier export in that folder.", { class: "note" }));
      }
      if (plan.missing_tracks.length > 0) {
        lines.push(
          el("p", `The disc's folder has no track ${plan.missing_tracks.join(", ")}.`, { class: "warning" }),
        );
      }
      this.planBox.replaceChildren(...lines);
      if (this.submit) this.submit.disabled = false;
    } catch (e) {
      if (mine !== this.generation) return;
      this.planBox.replaceChildren(el("p", `This cannot be exported: ${message(e)}`, { class: "warning" }));
    }
  }

  private askToReplace(plan: ExportPlanView): void {
    const keep = button("Keep it", () => {
      this.progressBox.replaceChildren();
      this.submit?.focus();
    });
    this.progressBox.replaceChildren(
      el("h3", "Replace the earlier export?"),
      el("p", `The files in ${plan.destination} would be deleted once the new ones are complete.`),
      button("Replace it", () => void this.begin(true), true),
      keep,
    );
    keep.focus();
  }

  private async begin(replace: boolean): Promise<void> {
    this.resultBox.replaceChildren();
    if (this.fields) this.fields.disabled = true;
    this.progress = new ExportProgress(this.progressBox, () => void this.cancel());
    try {
      await this.bridge.request("start_export", { ...this.choice, replace });
      this.say("The export started.");
    } catch (e) {
      this.end();
      this.submit?.focus();
      this.say(message(e));
    }
  }

  private async cancel(): Promise<void> {
    try {
      const { cancelled } = await this.bridge.request<{ cancelled: boolean }>("cancel");
      this.say(cancelled ? "Cancelling the export ..." : "No export is running.");
    } catch (e) {
      this.say(message(e));
    }
  }

  private end(): void {
    this.progress = null;
    this.progressBox.replaceChildren();
    if (this.fields) this.fields.disabled = false;
  }

  /** Show how the export ended. Someone at its Cancel button is taken along to the result. */
  private showResult(heading: string, ...parts: HTMLElement[]): void {
    const follow = this.progressBox.contains(document.activeElement);
    this.end();
    const title = el("h3", heading, { tabindex: "-1" });
    this.resultBox.replaceChildren(title, ...parts);
    if (follow) title.focus();
  }

  private handle(event: JobEvent): void {
    if (event.event === "export_progress") {
      this.progress?.update(event);
    } else if (event.event === "export_finished") {
      this.renderFinished(event);
      this.say("The export ended.");
      // The folder now exists, so exporting the same again would replace it.
      void this.refreshPlan();
    } else if (event.event === "export_stopped") {
      this.renderStopped(event);
      this.say(event.kind === "cancelled" ? "The export was cancelled." : "The export stopped.");
      void this.refreshPlan();
    } else if (event.event === "finished") {
      // A new disc may be there.
      void this.load(true);
    }
  }

  private renderFinished(event: ExportFinishedEvent): void {
    const files = el("ul");
    for (const t of event.tracks) files.append(el("li", t.file));
    const details = el("details");
    details.append(
      el("summary", `${event.tracks.length} ${event.tracks.length === 1 ? "file" : "files"}`),
      files,
    );
    this.showResult(
      `Exported with the sound profile ${event.profile}, ${event.bits} bits`,
      el("p", `Took ${formatDuration(event.took_seconds)}.`, { class: "took" }),
      ...event.notes.map((n) => el("p", n)),
      el("p", `Folder: ${event.folder}`, { class: "path" }),
      button("Open the export's folder", () => void this.openFolder(), true),
      details,
    );
  }

  private renderStopped(event: ExportStoppedEvent): void {
    const parts: HTMLElement[] = [];
    if (event.kind !== "cancelled") parts.push(el("p", event.message));
    parts.push(
      el("p", "No unfinished files were left, and the ripped files were not changed.", { class: "note" }),
    );
    this.showResult(
      event.kind === "cancelled" ? "The export was cancelled" : "The export stopped",
      ...parts,
    );
  }

  private async openFolder(): Promise<void> {
    try {
      await this.bridge.request("open_folder", { export: true });
    } catch (e) {
      this.say(message(e));
    }
  }
}
