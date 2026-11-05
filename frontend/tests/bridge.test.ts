import { describe, expect, it, vi } from "vitest";
import { Bridge, type Transport } from "../src/bridge";

function setup(timeoutMs = 1000) {
  const sent: string[] = [];
  const transport: Transport = { post: (m) => sent.push(m) };
  return { sent, bridge: new Bridge(transport, timeoutMs) };
}

describe("Bridge", () => {
  it("sends a versioned request with an id and resolves with the result", async () => {
    const { sent, bridge } = setup();
    const p = bridge.request<{ drives: unknown[] }>("list_drives");
    const req = JSON.parse(sent[0]!);
    expect(req).toEqual({ v: 1, id: req.id, type: "list_drives" });
    bridge.receive(JSON.stringify({ v: 1, id: req.id, ok: true, result: { drives: [] } }));
    await expect(p).resolves.toEqual({ drives: [] });
  });

  it("adds fields to the request", () => {
    const { sent, bridge } = setup();
    void bridge.request("read_disc", { drive: "G" }).catch(() => {});
    expect(JSON.parse(sent[0]!)).toMatchObject({ type: "read_disc", drive: "G" });
  });

  it("rejects with the engine's message on an error reply", async () => {
    const { sent, bridge } = setup();
    const p = bridge.request("read_disc", { drive: "G" });
    const id = JSON.parse(sent[0]!).id;
    bridge.receive(JSON.stringify({ v: 1, id, ok: false, error: "no disc in the drive" }));
    await expect(p).rejects.toThrow("no disc in the drive");
  });

  it("matches replies to requests by id, in any order", async () => {
    const { sent, bridge } = setup();
    const a = bridge.request<string>("list_drives");
    const b = bridge.request<string>("list_drives");
    const [ida, idb] = sent.map((s) => JSON.parse(s).id);
    expect(ida).not.toBe(idb);
    bridge.receive(JSON.stringify({ v: 1, id: idb, ok: true, result: "b" }));
    bridge.receive(JSON.stringify({ v: 1, id: ida, ok: true, result: "a" }));
    await expect(a).resolves.toBe("a");
    await expect(b).resolves.toBe("b");
  });

  it("ignores replies it does not know and malformed replies", async () => {
    const { sent, bridge } = setup();
    const p = bridge.request<string>("list_drives");
    const id = JSON.parse(sent[0]!).id;
    for (const junk of [
      "",
      "nonsense",
      "[]",
      "{}",
      '{"v":1,"id":999,"ok":true,"result":1}',
      '{"v":2,"id":1,"ok":true}',
      `{"v":1,"id":${id},"ok":"yes"}`,
    ]) {
      expect(() => bridge.receive(junk)).not.toThrow();
    }
    bridge.receive(JSON.stringify({ v: 1, id, ok: true, result: "fine" }));
    await expect(p).resolves.toBe("fine");
  });

  it("rejects a request that gets no reply in time", async () => {
    vi.useFakeTimers();
    const { bridge } = setup(500);
    const caught = bridge.request("list_drives").catch((e: Error) => e.message);
    await vi.advanceTimersByTimeAsync(501);
    await expect(caught).resolves.toContain("no reply");
    vi.useRealTimers();
  });
});
