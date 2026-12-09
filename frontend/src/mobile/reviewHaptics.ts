// Which haptic a review move plays, by the reference app's rules (docs/mobile.md, "Haptics").
import type { Classification } from "../api/generated/Classification";
import type { MoveFlags } from "../api/generated/MoveFlags";
import type { HapticEvent } from "../platform/haptics";

/** The board haptic of a move, as the reference app's board plays it. A mate plays its move first. */
export function moveHaptic(flags: MoveFlags, mine: boolean): HapticEvent {
  if (flags.check && !flags.checkmate) return "check";
  if (flags.capture || flags.en_passant) return mine ? "capturePlayer" : "captureOpponent";
  if (flags.castle) return "castle";
  return mine ? "movePlayer" : "moveOpponent";
}

/** The haptic a move's class adds, 150 ms after the move, for the classes the reference marks. */
export function classHaptic(c: Classification | null | undefined): HapticEvent | null {
  switch (c) {
    case "brilliant":
      return "brilliant";
    case "great_find":
      return "great";
    case "miss":
      return "miss";
    case "mistake":
      return "mistake";
    case "blunder":
      return "blunder";
    default:
      return null;
  }
}
