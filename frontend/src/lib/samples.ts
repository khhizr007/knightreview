// Recorded review sounds. A sound pack is a folder `sounds/` with an MP3 per sound, named after it
// (`move.mp3`, `result_good.mp3`, ...). The website serves `public/sounds/`. The Android app ships the
// project's own pack instead (`app-sounds/`, copied in by scripts/app-assets.mjs), where a sound can
// have several takes (`move.mp3`, `move_2.mp3`, ...) and `index.json` lists the files; each play picks
// a take at random, never the one played last.
// Every file is fetched and decoded once, at start-up, and kept as an AudioBuffer, so a sound starts
// at once however fast the board is stepped. A sound without a file is synthesised (synth.ts).
import { audioContext, playSynth, type SoundName } from "./synth";

/** Where the sound pack is served from. */
export const SOUNDS_URL = "/sounds/";

/** Whether the pack lists its files in `index.json`: only the Android app build's pack does. */
const INDEXED = import.meta.env.MODE === "app";

const NAMES: Record<SoundName, true> = {
  move: true,
  capture: true,
  castle: true,
  check: true,
  promote: true,
  brilliant: true,
  correct: true,
  incorrect: true,
  result_good: true,
  result_ok: true,
  result_bad: true,
};

function isSoundName(name: string): name is SoundName {
  return Object.hasOwn(NAMES, name);
}

/**
 * Each sound's files among a pack's file names, first take first: `move.mp3` is the move sound, and
 * `move_2.mp3`, `move_3.mp3`, ... are more takes of it. Files of no sound are left out.
 */
export function packFiles(files: readonly string[]): Map<SoundName, string[]> {
  const found = new Map<SoundName, { take: number; file: string }[]>();
  for (const file of files) {
    const match = /^(.+?)(?:_(\d+))?\.mp3$/.exec(file);
    if (!match) continue;
    const [, name = "", take = "1"] = match;
    if (!isSoundName(name)) continue;
    found.set(name, [...(found.get(name) ?? []), { take: Number(take), file }]);
  }
  return new Map([...found].map(([name, takes]) => [name, takes.sort((a, b) => a.take - b.take).map((t) => t.file)]));
}

/** Which of `count` takes to play: any but the one played last, when there are two or more. */
export function pickTake(count: number, last: number | undefined, random: () => number = Math.random): number {
  if (count < 2) return 0;
  if (last === undefined || last < 0 || last >= count) return Math.floor(random() * count);
  const take = Math.floor(random() * (count - 1));
  return take < last ? take : take + 1;
}

const samples = new Map<SoundName, AudioBuffer[]>();
const lastTake = new Map<SoundName, number>();
let loading: Promise<void> | null = null;

/** The pack's files for each sound: as its index lists them, else `<name>.mp3` for every sound. */
async function packIndex(): Promise<Map<SoundName, string[]>> {
  if (INDEXED) {
    try {
      const res = await fetch(`${SOUNDS_URL}index.json`);
      const files: unknown = res.ok ? await res.json() : null;
      if (Array.isArray(files)) return packFiles(files.filter((f): f is string => typeof f === "string"));
    } catch {
      // No readable index: one file per sound, as on the website.
    }
  }
  return new Map((Object.keys(NAMES) as SoundName[]).map((name) => [name, [`${name}.mp3`]]));
}

async function decode(file: string, decoder: BaseAudioContext): Promise<AudioBuffer | null> {
  const res = await fetch(`${SOUNDS_URL}${file}`);
  // A dev server answers a missing file with the app's page, so only audio counts.
  if (!res.ok || !res.headers.get("content-type")?.startsWith("audio/")) return null;
  return decoder.decodeAudioData(await res.arrayBuffer());
}

/** Fetches and decodes the sound pack, once. Missing or unreadable files are left to the synth. */
export function loadSamples(): Promise<void> {
  if (loading) return loading;
  if (typeof window === "undefined" || !window.OfflineAudioContext) return (loading = Promise.resolve());
  // Decoding needs no running context, so the page's own waits for the first sound (a user gesture).
  const decoder = new OfflineAudioContext(1, 1, 44100);
  loading = packIndex()
    .then((pack) =>
      Promise.all(
        [...pack].map(async ([name, files]) => {
          const takes = await Promise.all(files.map((file) => decode(file, decoder).catch(() => null)));
          const decoded = takes.filter((take): take is AudioBuffer => take !== null);
          if (decoded.length) samples.set(name, decoded);
        }),
      ),
    )
    .then(() => undefined);
  return loading;
}

/** Plays one sound now: a recording of it if the pack has one, else the synthesised sound. */
export function playSample(name: SoundName, volume = 1): void {
  const takes = samples.get(name) ?? [];
  const take = pickTake(takes.length, lastTake.get(name));
  const buffer = takes[take];
  if (!buffer) return playSynth(name, volume);
  lastTake.set(name, take);
  const ac = audioContext();
  if (!ac) return;
  const gain = ac.createGain();
  gain.gain.value = volume;
  gain.connect(ac.destination);
  const src = ac.createBufferSource();
  src.buffer = buffer;
  src.connect(gain);
  src.start();
}
