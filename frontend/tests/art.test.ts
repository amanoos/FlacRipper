// @vitest-environment jsdom
import { describe, expect, it } from "vitest";
import { DiscArt, overallFraction } from "../src/screens/art";

const labelImage = (el: HTMLElement) =>
  el.querySelector("image.label-image") as SVGImageElement;
const ring = (el: HTMLElement) => el.querySelector("circle.ring-progress") as SVGCircleElement;

describe("DiscArt", () => {
  it("draws a disc with a label and a progress ring", () => {
    const el = document.createElement("div");
    new DiscArt(el);
    expect(el.querySelector("svg")).toBeTruthy();
    expect(el.querySelector("g.spin")).toBeTruthy();
    expect(ring(el)).toBeTruthy();
    expect(el.querySelector("svg")!.getAttribute("aria-hidden")).toBe("true");
  });

  it("shows no cover until it is given one", () => {
    const el = document.createElement("div");
    const art = new DiscArt(el);
    expect(labelImage(el).getAttribute("href")).toBeNull();
    art.setCover("data:image/png;base64,AAAA");
    expect(labelImage(el).getAttribute("href")).toBe("data:image/png;base64,AAAA");
    art.setCover(null);
    expect(labelImage(el).getAttribute("href")).toBeNull();
  });

  it("refuses to show anything that is not an inline picture", () => {
    const el = document.createElement("div");
    const art = new DiscArt(el);
    for (const bad of [
      "https://example.org/x.png",
      "http://example.org/x.png",
      "file:///C:/x.png",
      "javascript:alert(1)",
      "data:text/html;base64,AAAA",
      "data:image/svg+xml;base64,AAAA",
    ]) {
      art.setCover(bad);
      expect(labelImage(el).getAttribute("href"), bad).toBeNull();
    }
    art.setCover("data:image/jpeg;base64,AAAA");
    expect(labelImage(el).getAttribute("href")).toBe("data:image/jpeg;base64,AAAA");
  });

  it("spins only while told a rip is running", () => {
    const el = document.createElement("div");
    const art = new DiscArt(el);
    const spin = el.querySelector("g.spin")!;
    expect(spin.classList.contains("running")).toBe(false);
    art.setSpinning(true);
    expect(spin.classList.contains("running")).toBe(true);
    art.setSpinning(false);
    expect(spin.classList.contains("running")).toBe(false);
  });

  it("moves the ring with real progress and hides it when there is none", () => {
    const el = document.createElement("div");
    const art = new DiscArt(el);
    const circumference = Number(ring(el).getAttribute("stroke-dasharray"));
    art.setProgress(0.25);
    expect(Number(ring(el).getAttribute("stroke-dashoffset"))).toBeCloseTo(circumference * 0.75, 3);
    art.setProgress(1);
    expect(Number(ring(el).getAttribute("stroke-dashoffset"))).toBeCloseTo(0, 3);
    art.setProgress(null);
    expect(el.querySelector("svg")!.classList.contains("has-progress")).toBe(false);
    art.setProgress(0.5);
    expect(el.querySelector("svg")!.classList.contains("has-progress")).toBe(true);
  });

  it("keeps the ring inside 0 to 100 percent", () => {
    const el = document.createElement("div");
    const art = new DiscArt(el);
    const circumference = Number(ring(el).getAttribute("stroke-dasharray"));
    art.setProgress(-3);
    expect(Number(ring(el).getAttribute("stroke-dashoffset"))).toBeCloseTo(circumference, 3);
    art.setProgress(7);
    expect(Number(ring(el).getAttribute("stroke-dashoffset"))).toBeCloseTo(0, 3);
    art.setProgress(Number.NaN);
    expect(Number(ring(el).getAttribute("stroke-dashoffset"))).toBeCloseTo(circumference, 3);
  });
});

describe("overallFraction", () => {
  it("counts finished tracks and the two passes of the current one", () => {
    // 3 tracks, none done, track 1 pass 1 halfway: (0 + 0.25) / 3
    expect(overallFraction(3, 0, 1, 500, 1000)).toBeCloseTo(0.25 / 3, 5);
    // track 2 (one done), pass 2 at the end: (1 + 1) / 3
    expect(overallFraction(3, 1, 2, 1000, 1000)).toBeCloseTo(2 / 3, 5);
  });

  it("is zero for no tracks or no total, and never above one", () => {
    expect(overallFraction(0, 0, 1, 5, 10)).toBe(0);
    expect(overallFraction(3, 0, 1, 5, 0)).toBe(0);
    expect(overallFraction(2, 5, 2, 10, 10)).toBe(1);
  });
});
