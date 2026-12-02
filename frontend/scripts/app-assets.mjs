// After the app build: drop what the Android app must not or need not ship.
// - sounds/: the recorded sound pack is not ours to put in a store app; without it the app plays
//   the project's own synthesised sounds (src/lib/synth.ts).
// - robots.txt, sitemap.xml: for the website's search engines only.
import { rmSync } from "node:fs";
import { fileURLToPath } from "node:url";

const out = fileURLToPath(new URL("../dist-app/", import.meta.url));
for (const name of ["sounds", "robots.txt", "sitemap.xml"]) {
  rmSync(out + name, { recursive: true, force: true });
}
console.log("app assets: removed the sound pack and the website-only files");
