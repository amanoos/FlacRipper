// Builds the page into frontend/dist: one bundled script, the HTML and the stylesheet. The Rust
// host embeds exactly these three files; there is no Node at run time.
import { build } from "esbuild";
import { copyFile, mkdir, rm } from "node:fs/promises";

await rm("dist", { recursive: true, force: true });
await mkdir("dist", { recursive: true });
await build({
  entryPoints: ["src/app.ts"],
  bundle: true,
  format: "esm",
  target: "es2022",
  outfile: "dist/app.js",
  legalComments: "none",
  logLevel: "info",
});
await copyFile("index.html", "dist/index.html");
await copyFile("src/styles.css", "dist/styles.css");
