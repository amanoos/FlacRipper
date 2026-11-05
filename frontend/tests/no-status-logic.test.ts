import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

function sources(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    return statSync(path).isDirectory() ? sources(path) : path.endsWith(".ts") ? [path] : [];
  });
}

describe("the page holds no ripping or status logic", () => {
  const files = sources("src");

  it("never names a rip status or a disc state to decide anything", () => {
    // These words belong to the engine. The page shows them, as the engine words them, and never
    // branches on them. (The status of a track is shown as received, so these never appear.)
    const banned = [
      "secure_after_retries",
      "uncertain",
      "incomplete",
      "needs_attention",
      "recovered_unverified",
      "matches_database_entry",
      "securely_extracted",
      // the estimate's model belongs to the engine; the page only words what it is sent
      "read_rate_per_mm",
      "radius_mm",
      "AREA_PER_SECTOR",
      "rate_per_mm",
    ];
    for (const file of files) {
      const text = readFileSync(file, "utf8");
      for (const word of banned) {
        expect(text.includes(word), `${file} mentions ${word}`).toBe(false);
      }
    }
  });

  it("does not use the network itself or load anything remote", () => {
    for (const file of files) {
      const text = readFileSync(file, "utf8");
      for (const call of ["fetch(", "XMLHttpRequest", "WebSocket", "sendBeacon", "import(\"http"]) {
        expect(text.includes(call), `${file} uses ${call}`).toBe(false);
      }
      // The SVG namespace is a name, not an address anything is fetched from.
      const withoutAllowed = text
        .replace(/placeholder:[^\n]*/g, "")
        .replace("http://www.w3.org/2000/svg", "");
      expect(/https?:\/\//.test(withoutAllowed), `${file} names a remote address`).toBe(false);
    }
  });

  it("never builds markup from text", () => {
    for (const file of files) {
      const text = readFileSync(file, "utf8");
      for (const sink of ["innerHTML", "outerHTML", "insertAdjacentHTML", "document.write", "eval("]) {
        expect(text.includes(sink), `${file} uses ${sink}`).toBe(false);
      }
    }
  });
});
