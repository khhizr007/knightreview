// Haptic feedback, played by the app's KrHaptics plugin (android/.../HapticsPlugin.java).
//
// The patterns follow the reference app's haptics table (docs/mobile.md, "Haptics"): each pattern is a
// list of Android VibrationEffect.Composition primitives played back to back, with a strength from 0
// to 1. Phones that cannot play every primitive ("basic") get one of Android's predefined effects for
// the main events only, and nothing for the rest; phones without a vibrator, and the website, get
// nothing. Silence is better than a cheap buzz.
import { registerPlugin } from "@capacitor/core";
import { isNative } from "./native";

/** Android `VibrationEffect.Composition` primitive ids. */
const CLICK = 1;
const THUD = 2;
const SPIN = 3;
const QUICK_RISE = 4;
const QUICK_FALL = 6;
const TICK = 7;

/** Android `VibrationEffect` predefined effect ids, for phones without primitives. */
const EFFECT_CLICK = 0;
const EFFECT_DOUBLE_CLICK = 1;
const EFFECT_TICK = 2;
const EFFECT_HEAVY_CLICK = 5;

type Primitive = readonly [kind: number, scale: number];
type Pattern = readonly Primitive[];

const scaled = (p: Pattern, by: number): Pattern => p.map(([kind, scale]) => [kind, Math.min(1, scale * by)] as const);
const times = (p: Pattern, n: number): Pattern => Array.from({ length: n }, () => p).flat();

// The building blocks of the table.
const LIGHT: Pattern = [[CLICK, 0.6]];
const MEDIUM: Pattern = [[CLICK, 0.8]];
const HEAVY: Pattern = [[CLICK, 1]];
const SOFT: Pattern = [
  [TICK, 0.5],
  [TICK, 0.75],
];
const RIGID: Pattern = [
  [TICK, 1],
  [TICK, 1],
];
const SELECTION: Pattern = [[TICK, 0.75]];

export type HapticEvent =
  | "movePlayer"
  | "moveOpponent"
  | "capturePlayer"
  | "captureOpponent"
  | "castle"
  | "check"
  | "illegal"
  | "win"
  | "lose"
  | "draw"
  /** A move stepped through quickly (holding Next or Back): replaces the move's own pattern. */
  | "fast"
  /** A small UI step: a list row opening, the pull-to-refresh threshold. */
  | "selection"
  /** The review is being worked out (played at progress steps). */
  | "analyzing"
  /** The report appears. */
  | "results"
  | "brilliant"
  | "great"
  | "miss"
  | "mistake"
  | "blunder"
  | "correct"
  | "incorrect"
  | "error"
  | "success";

const PATTERNS: Record<HapticEvent, Pattern> = {
  movePlayer: scaled(LIGHT, 0.8),
  moveOpponent: scaled(MEDIUM, 0.8),
  capturePlayer: [...HEAVY, ...RIGID],
  captureOpponent: [...scaled(RIGID, 0.8), ...scaled(HEAVY, 0.8)],
  castle: [...scaled(MEDIUM, 0.7), ...scaled(HEAVY, 0.7)],
  check: [[QUICK_FALL, 1]],
  illegal: times(scaled(LIGHT, 0.8), 2),
  win: [
    [SPIN, 1],
    [SPIN, 0.75],
    [QUICK_RISE, 0.75],
    [QUICK_FALL, 0.75],
  ],
  lose: [
    [SPIN, 1],
    [QUICK_FALL, 1],
  ],
  draw: times(scaled(HEAVY, 0.7), 2),
  fast: SELECTION,
  selection: SELECTION,
  analyzing: SELECTION,
  results: SOFT,
  brilliant: [
    [SPIN, 0.7],
    [SPIN, 0.7],
  ],
  great: times(MEDIUM, 5),
  miss: [[THUD, 0.5]],
  mistake: [[THUD, 0.75]],
  blunder: [[THUD, 1]],
  correct: times(scaled(HEAVY, 0.8), 3),
  incorrect: [...scaled(MEDIUM, 0.8), ...scaled(LIGHT, 0.8)],
  error: [[THUD, 0.75]],
  success: [[SPIN, 1]],
};

/** What a phone without primitives plays instead; null plays nothing. */
const FALLBACK: Record<HapticEvent, number | null> = {
  movePlayer: EFFECT_TICK,
  moveOpponent: EFFECT_TICK,
  capturePlayer: EFFECT_CLICK,
  captureOpponent: EFFECT_CLICK,
  castle: EFFECT_CLICK,
  check: EFFECT_HEAVY_CLICK,
  illegal: EFFECT_DOUBLE_CLICK,
  win: EFFECT_HEAVY_CLICK,
  lose: EFFECT_HEAVY_CLICK,
  draw: EFFECT_HEAVY_CLICK,
  fast: EFFECT_TICK,
  selection: EFFECT_TICK,
  analyzing: null,
  results: EFFECT_TICK,
  brilliant: EFFECT_DOUBLE_CLICK,
  great: EFFECT_DOUBLE_CLICK,
  miss: EFFECT_CLICK,
  mistake: EFFECT_HEAVY_CLICK,
  blunder: EFFECT_HEAVY_CLICK,
  correct: EFFECT_DOUBLE_CLICK,
  incorrect: EFFECT_HEAVY_CLICK,
  error: EFFECT_HEAVY_CLICK,
  success: EFFECT_DOUBLE_CLICK,
};

/** What the phone can play: every primitive ("rich"), predefined effects ("basic"), or nothing. */
export type HapticSupport = "rich" | "basic" | "none";

interface KrHapticsPlugin {
  support(): Promise<{ level: HapticSupport }>;
  play(options: { primitives: { t: number; s: number }[]; fallback: number }): Promise<void>;
}

const Native = registerPlugin<KrHapticsPlugin>("KrHaptics");

const KEY = "kr.haptics";
let support: HapticSupport = "none";
let enabled = readEnabled();

function readEnabled(): boolean {
  try {
    return localStorage.getItem(KEY) !== "0";
  } catch {
    return true;
  }
}

/** Asks the phone what it can play, once at start-up. */
export async function initHaptics(): Promise<HapticSupport> {
  if (!isNative) return (support = "none");
  try {
    support = (await Native.support()).level;
  } catch {
    support = "none";
  }
  return support;
}

export function hapticSupport(): HapticSupport {
  return support;
}

export function hapticsEnabled(): boolean {
  return enabled;
}

export function setHapticsEnabled(on: boolean) {
  enabled = on;
  try {
    localStorage.setItem(KEY, on ? "1" : "0");
  } catch {
    // The choice just won't persist.
  }
}

/** The primitives an event plays on a "rich" phone (exported for the tests and the docs). */
export function hapticPattern(event: HapticEvent): Pattern {
  return PATTERNS[event];
}

/** Plays an event's pattern now, if the phone can and the user has haptics on. */
export function haptic(event: HapticEvent) {
  if (!enabled || support === "none") return;
  const fallback = FALLBACK[event];
  if (support === "basic" && fallback === null) return;
  void Native.play({
    primitives: PATTERNS[event].map(([t, s]) => ({ t, s })),
    fallback: fallback ?? -1,
  }).catch(() => {});
}

/** Plays an event after a pause (the reference plays a move's class 150 ms after the move itself). */
export function hapticLater(event: HapticEvent, ms: number): () => void {
  const timer = setTimeout(() => haptic(event), ms);
  return () => clearTimeout(timer);
}
