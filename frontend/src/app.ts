// Starts the page: connects the bridge to the host, lists the drives and shows the disc in the
// chosen one. Presentation only; every fact on screen comes from the engine in a reply.

import { Bridge, type DiscView, type DriveView } from "./bridge";
import { renderDisc, renderDrives } from "./screens/disc";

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

export async function start(bridge: Bridge): Promise<void> {
  const status = byId("status");
  const drivesBox = byId("drives");
  const discBox = byId("disc");
  let selected: string | null = null;

  const say = (text: string) => {
    status.textContent = text;
  };

  async function showDisc(letter: string): Promise<void> {
    selected = letter;
    say(`Reading the disc in ${letter}: ...`);
    discBox.replaceChildren();
    try {
      const disc = await bridge.request<DiscView>("read_disc", { drive: letter });
      renderDisc(discBox, disc);
      say(`Read the disc in ${letter}:.`);
    } catch (e) {
      say(`${letter}: ${e instanceof Error ? e.message : String(e)}`);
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
      say(e instanceof Error ? e.message : String(e));
    }
  }

  byId("refresh").addEventListener("click", () => void refresh());
  await refresh();
}

if (typeof window !== "undefined" && window.ipc) {
  const ipc = window.ipc;
  const bridge = new Bridge({ post: (m) => ipc.postMessage(m) });
  window.__bridge_receive = (text) => bridge.receive(text);
  void start(bridge);
}
