// After the app build: put in the app's own sounds and drop what the Android app need not ship.
// - sounds/: the website's sound pack is not ours to put in a store app. The app ships the project's
//   own pack instead, app-sounds/ (THIRD_PARTY.md), with an index.json listing its files so the app
//   finds every take (src/lib/samples.ts). A sound it has no file for plays the project's synthesised
//   sound (src/lib/synth.ts).
// - robots.txt, sitemap.xml: for the website's search engines only.
import { copyFileSync, mkdirSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const out = fileURLToPath(new URL("../dist-app/", import.meta.url));
const pack = fileURLToPath(new URL("../app-sounds/", import.meta.url));
for (const name of ["sounds", "robots.txt", "sitemap.xml"]) {
  rmSync(out + name, { recursive: true, force: true });
}

const files = readdirSync(pack).filter((file) => file.endsWith(".mp3")).sort();
if (files.length === 0) throw new Error(`no sounds in ${pack}`);
mkdirSync(out + "sounds");
for (const file of files) copyFileSync(pack + file, out + "sounds/" + file);
writeFileSync(out + "sounds/index.json", JSON.stringify(files) + "\n");
console.log(`app assets: the app's own sounds (${files.length} files) in place of the website's; website-only files removed`);
