# KnightReview on Android

The phone app is the website's review engine with an interface built for phones. It is a
[Capacitor 8](https://capacitorjs.com/) app: the same React code, the same board (chessground), the same
in-browser Stockfish for explored moves, and the same review server, packaged as an Android app with
small native plugins for haptics and for reviews on the phone. The review server's code and Stockfish
18 are built into the app, so a game is reviewed on the phone, offline, with the result the server
would give (see "Reviews on the phone").

- Code: `frontend/src/mobile/` (screens), `frontend/src/platform/` (haptics, storage, native checks),
  `frontend/src/hooks/useReviewController.tsx` (the review's state, shared with the desktop page),
  `frontend/android/` (the Android project).
- Preview in a browser: `npm run dev`, then open `http://localhost:5173/?ui=mobile` in a phone-sized
  window. The website itself is unchanged: phones still get the website until we decide otherwise
  (see "Not done yet").

<p>
  <img src="mobile/setup.png" alt="Setup: where do you play" width="19%" />
  <img src="mobile/games.png" alt="The game list" width="19%" />
  <img src="mobile/game-open.png" alt="A game opened in the list" width="19%" />
  <img src="mobile/report.png" alt="The report" width="19%" />
  <img src="mobile/review.png" alt="The review, with a coach phrase drawn on the board" width="19%" />
</p>

## Screens

| Screen | What it does |
|---|---|
| Setup | First run only. "Where do you play?": Chess.com, Lichess or both. Each username is checked on its site as you type, with the avatar and main rating shown when found. |
| Games | The latest 30 games per site, newest first, grouped by day, with filter chips for the time controls you play. Tap a game and it opens in place: final position, how it ended, the opening, your side, and **Review game** (or **Open review** once reviewed). Pull down to refresh. A reviewed game shows your accuracy in its row. |
| Reviewing | The board replays the game as the engine checks positions, under the coach's progress note. Leaving cancels the run, so the engine is free. A review on the phone keeps the screen on until it is done. If one fails on the phone, **Review on our server instead** runs it there. |
| Report | The coach's verdict, both players' accuracy (yours on the left), the evaluation graph (tap to open a move), the moves by class (tap a count to open the first), phase grades and takeaways. **Start Review** is docked at the bottom. |
| Review | See below. |
| Settings | Accounts, sounds, haptics, where reviews run (**Review on this phone**, on by default), the engine arrow, and what is kept where. |

There is no tab bar yet: two destinations do not need one. When the trainer lands, the bar becomes
Games, Learn and Profile.

## The review screen

From the top: the top bar (back, flip, options), the opponent, a thin evaluation strip, the board at the
full width of the phone, you, the coach, the move ribbon, and the buttons.

- **The coach sits under the board.** Our coach's phrases draw on the board: "Bxb1" draws its move,
  "Nc3" the better move, a pinned piece its pin. A finger tapping a phrase under the board never covers
  the arrows it draws. The reference app puts its coach above the board, where the tapping hand would
  cover them.
- **Phrases are underlined in the colour of what they draw**: orange for a move, red for an attack,
  blue for a defence, green for the best move. Tap one to pin its drawing; tap again to clear it. A short
  tip says so the first few times a note has phrases.
- **The evaluation is a strip across the top of the board**, as in the reference app's "top" placement,
  so the board keeps the phone's full width.
- **The buttons are in thumb reach**: the coach's own actions on the left (Explain, Best, Retry, with
  Retry in the mistake colour), then Back and a large **Next** on the right. Each mode brings its own
  set: a coach line has Prev, Play/Pause, Next and Got it; a retry has Hint, Show and Cancel; an
  explored move has Best, Explain and Resume.
- **Hold Back or Next to scrub**: after the long-press delay the board steps every 100 ms, with a light
  tick per move instead of each move's own haptic (the reference app's timing and feel).
- **Swipe the coach** left or right for the next or previous move. Swiping the board would fight with
  dragging pieces, so the board is left to moves.
- **The ribbon** keeps the current move centred, marks notable moves with their class icon and
  underlines the current one in its class colour.
- **Options** (the ⋮ sheet): which moves Next steps through (every move, mistakes only, key moments…),
  the engine arrow, engine lines while exploring, sounds, haptics, and play-through.
- **Everything the desktop review does still works**: drag a piece to explore, the live engine and the
  judged sideline, the coach's lines with narration, retry with the hint ladder.

## Haptics

The patterns come from the reference app's sound-and-haptics module (`soundandhaptics`, decompiled).
A pattern is a list of Android `VibrationEffect.Composition` primitives played back to back, each with a
strength from 0 to 1.

| Event | Pattern |
|---|---|
| Your move | CLICK .48 |
| Opponent's move | CLICK .64 |
| Your capture | CLICK 1 → TICK 1 → TICK 1 |
| Opponent's capture | TICK .8 → TICK .8 → CLICK .8 |
| Castle | CLICK .56 → CLICK .7 |
| Check | QUICK_FALL 1 |
| Mate, you win | SPIN 1 → SPIN .75 → QUICK_RISE .75 → QUICK_FALL .75 |
| Mate, you lose | SPIN 1 → QUICK_FALL 1 |
| Draw | CLICK .7 → CLICK .7 |
| A move while scrubbing | TICK .75 (instead of the move's own) |
| Brilliant | SPIN .7 → SPIN .7 |
| Great find | CLICK .8 × 5 |
| Miss / Mistake / Blunder | THUD .5 / .75 / 1 |
| The report appears | TICK .5 → TICK .75 |
| Review progress (each tenth) | TICK .75 |
| Retry found / not yet | CLICK .8 × 3 / CLICK .64 → CLICK .48 |
| Username found | SPIN 1 |
| A row opens, pull-to-refresh threshold | TICK .75 |

The rules, as in the reference app:

- A move's class haptic plays 150 ms after the move's own, and only for Brilliant, Great, Miss, Mistake
  and Blunder.
- A mate plays its move, then the result.
- Patterns play only on phones that support every primitive (Android 12 and newer with a capable
  motor).

## Launch

Android and the WebView share a charcoal background. The system splash uses an explicit transparent
drawable. Only the page draws the logo, so a rasterized system icon cannot change sharpness or
position at handoff. On a slow cold start the background is visible until the WebView paints.
The knight hops once and the tile settles into the setup or home logo in about 930 ms. Reduced
motion skips the intro. Both adaptive launcher variants share the same 108 dp geometry, with cutouts for themed icons.

## Board motion

On mobile, ordinary travel takes 128–190 ms depending on distance. Captures fade as the incoming
piece arrives. Hold-to-repeat shortens travel to 80 ms and centres the ribbon without smooth scrolling.
The badge wrapper holds its position while the SVG fades and scales in. Standout moves briefly tint
the square under the piece. Reduced motion skips the glide and the accent.

Pull to refresh (`src/mobile/pull.ts`): the list follows the finger with a resistance that grows
smoothly (no hard stop), ticks once at the threshold, and on release eases to a held place while
the games load (the spinner shows at least 600 ms), then eases back. The finger's moves never go
through React: each frame writes the list's and the indicator's transforms, which the compositor
moves without layout. A pull starts only at the top of the list, and not when the finger first goes
sideways or up.

To check a build, cold-start from both setup and a saved profile. Check round and squircle launcher
masks. Step forward and back through captures, castling, a check and a standout move on both board
orientations. Hold Next, release, then tap a piece and its destination. Repeat with animations disabled.

## Retry hints

A retry gives up to three hints, each leaving less to find, and none names the move (`src/lib/retry.ts`):

1. The goal, from the coach's events for the move, most important first: a mate ("There's a forced mate
   in 3. Start by looking at checks."), material to win, a threat to meet ("They're threatening a fork.
   Stop it."), a check to get out of, a sacrifice, a tactic, a trade, a quieter improvement ("Your king
   would be safer castled."), or what the played move allowed.
2. Where: the motif and the squares it is about, lit in amber.
3. Which piece: the best move's piece, ringed in white.

A wrong try says whether it was the move played in the game or a near miss, and the board shakes. Once
solved, the coach's sentence on the best move shows, with **Why** to watch its line.

## Sounds

The app plays its own sounds, not the website's pack (`frontend/public/sounds/`): `frontend/app-sounds/`,
copied into the app build by `scripts/app-assets.mjs`.

| Sound | Files | What it is |
|---|---|---|
| Move | `move.mp3`, `move_2.mp3`, `move_3.mp3`, `move_4.mp3` | A wooden piece set down on a board |
| Capture | `capture.mp3`, `capture_2.mp3` | A piece knocking another |
| Castle | `castle.mp3` | Two pieces set down, one after the other |
| Check | `check.mp3` | A sharper knock |
| Promote | `promote.mp3` | A knock and a short bell |
| Brilliant | `brilliant.mp3` | Rising bells, just after the move's knock |

- The board sounds are single hits cut from CC0 recordings of wooden board-game pieces
  (`THIRD_PARTY.md`). The Brilliant sound and promote's bell are made for this project.
- Each is as loud as the reference app's same sound, measured as heard through a phone speaker, a
  laptop and headphones.
- A sound with several takes plays one at random, never the one it played last, so a game does not
  sound like one sample on repeat. Another take is another file: `move_5.mp3`, `capture_3.mp3`.
- `brilliant.mp3` starts with 150 ms of silence. It plays with its move, so the bells come 150 ms after
  the knock, with the Brilliant haptic.
- The retry sounds (found it, not yet, and how good the answer was) have no file yet, so they are the
  synthesised ones (`src/lib/synth.ts`). A file named after the sound replaces it.

Where we differ:

- Phones without those primitives (Android 10 and 11, cheaper motors) get one of Android's predefined
  effects for the main events (tick, click, double click, heavy click). The reference app gives them
  nothing.
- Effects are marked as touch feedback (`USAGE_TOUCH`), so the system's touch-feedback switch turns
  them off too.
- Haptics have their own switch in Settings and in the review options.

The table is data in `src/platform/haptics.ts`; the plugin is
`android/app/src/main/java/com/devianlabs/knightreview/HapticsPlugin.java`.

## Reviews on the phone

The app carries its own copy of the review server and reviews games without a connection. Nothing is
reimplemented for the phone: the server's crate runs inside the app, and only the transport differs.

```text
React (src/api/client.ts)
  ├─ to the server: fetch https://knightreview.online/api/...
  └─ to the phone:  KrOfflineReview.request({ method, path, body })        src/platform/offline.ts
       → OfflineReviewPlugin.java → NativeReviews (JNI)                    android/.../offline/
       → review_mobile::Service: the server's axum router, answered with tower's oneshot
         (no socket, no port), its job and review stores, pipeline, rules and coach
       → EnginePool over UciLink → embedded-stockfish: Stockfish 18 in the app's process
```

- **The same review.** The phone uses the server's settings for every search: Stockfish 18 with its two
  release networks, one thread, a 64 MB hash cleared before each search, the Standard node budget and
  three lines. These decide every grade (with a 16 MB hash, 10.8% of moves were graded differently), so
  they are fixed in `review_mobile::engine_options`. The number of engines only changes the speed.
- **Proof.** `backend/crates/review-mobile/tests/parity.rs` reviews the calibration sample twice: through
  the phone's service (built-in engine, bundled opening data, the API answered in-process) and through
  the server's pipeline with a `stockfish` 18 process and `backend/data`. The two results must be the
  same JSON, field for field. All 16 games, 1,069 moves: identical. Built for 64-bit Arm Linux and run
  under QEMU against the x86 server, the same test gives identical reviews with both Arm builds (an
  emulated Cortex-A76 runs the dot-product build, a Cortex-A53 the NEON one): Stockfish searches the
  same trees on every CPU it supports.
- **Without Maia.** The phone has no human-move model. On 10 games (597 moves) that changed no grade,
  accuracy or summary; 49 notes (8.2%) leave out "hard to find at your level" or "a natural move, but".
- **Stockfish in the app's process**, not as a program it starts: Android does not let an app run
  programs from its own files, and kills busy child processes of background apps (Android 12 and
  newer); iOS allows neither. `cpp/bridge.cpp` takes the UCI commands the review code sends and prints
  what Stockfish's own `uci.cpp` prints, so the Rust code that drives the server's Stockfish processes
  (`engine/uci.rs`) drives these engines unchanged, through `UciLink`. Each engine is a
  `Stockfish::Engine` with its own thread, hash and copy of the networks' weights.
- **One copy of the networks.** The two networks (112 MB) are app assets stored uncompressed
  (`noCompress 'nnue'`) and mapped in place from the APK: nothing is unpacked or copied, and the phone
  pages them in as needed. The app checks their SHA-256 before the first engine starts. The library
  itself is small (Stockfish's code once per instruction set, plus the review code).
- **The fastest build for the CPU.** 64-bit Arm phones get a NEON build and a dot-product build
  (Armv8.2, most phones from 2018 on), chosen at run time; 32-bit Arm phones get an Armv7 NEON build, and
  x86 devices an SSE build. They search the same trees.
- **Engines and memory.** Each engine holds about 200 MB (measured: 360, 550 and 741 MB resident with
  one, two and three, the networks' 112 MB included once). The app runs three engines on phones with
  8 GB, two with 6 GB, one with 3 to 4 GB, never more than half the cores; phones with less memory, and
  Android Go phones, review on the server. Engines start with the first review and stop a minute after
  the last search, when the app goes to the background, or when Android asks for memory back.
- **Explored moves** are graded on the phone too: grading needs no engine search, only the review's rules
  (`/api/judge` with the review sent along), so it works offline, for reviews made on the server as well.
- **The server stays.** Settings → **Review on this phone** off sends reviews to the server, as before.
  Phones that cannot run the engine use the server without asking. A review that fails on the phone
  offers **Review on our server instead**.
- **Keep them in step.** A rules change reaches phones with the next app update, the server at its next
  deploy; between the two, a phone's review can differ from the website's. Moving the server to
  another Stockfish release means the same move for the app (and a new calibration).

## What the app keeps, and where it talks to

- Usernames, settings and the last game list: on the phone (localStorage).
- Finished reviews: on the phone (IndexedDB), gzipped, kept until the user deletes them (Settings →
  Saved reviews shows how many and their size). A review is about 350 kB of JSON and 40 to 45 kB
  gzipped (measured on five real 14- to 37-move games: 21 to 47 kB), so 1,000 reviews take about 45 MB.
  The full engine lines a review keeps for grading explored moves (`line_pvs`) add about 12% to that
  (five reviews of 18 to 40 moves: 26 to 49 kB gzipped without them, 29 to 55 kB with them), so
  about 50 MB. The app asks the WebView to keep its storage (`navigator.storage.persist()`); if the
  phone runs out of space, the oldest tenth of the reviews make room for a new one.
- Explored moves are graded on the phone when it can. Otherwise the server grades them: it keeps a
  review for a day; after that, or when it cannot be reached, the app sends the review along with the
  move (`POST /api/judge`: the game up to the branch, without the moves' engine lines and notes, 6 kB at
  the first move to about 80 kB at the end of a 37-move game, plus the review's lines of the branch
  position, about 4 kB), and nothing is stored. A server without that endpoint leaves the move
  ungraded, with the engine's lines still shown.
- The phone's own server keeps a finished review for a day too, in the app's cache directory (at most
  20), as the server does; the app's saved copy in IndexedDB is the one that lasts.
- On the phone or on the server, the first explored move from a game position is graded on the review's
  own lines there, so the move the review recommends is graded Best, never against it. Later explored
  moves are graded on the lines of the in-browser engine (Stockfish.js in the WebView) before and after
  the move.
- Network: Chess.com and Lichess public APIs for games and usernames, and `https://knightreview.online`
  for reviews when they run on the server. Requests go through Capacitor's native HTTP
  (`CapacitorHttp`), so the server needs no CORS change.
- Sounds: the app's own (see "Sounds"); the website's sound pack is left out of the app build.
- Android cloud backup and device-to-device transfer are off (`allowBackup="false"` and
  `res/xml/data_extraction_rules.xml`), so usernames and reviews never leave the phone that way.
  Cleartext HTTP is refused (`usesCleartextTraffic="false"`).

## Building the APK

Needs Node 22 or newer, JDK 21 and the Android SDK (platform 36). On this machine the SDK is in WSL at
`~/tools/android-sdk` and the JDK at `~/tools/re/jdk21`.

```bash
# 0. The native library, in WSL: the review server's code and Stockfish 18 for the four ABIs, into
#    android/app/src/main/jniLibs. It fetches Stockfish's source and networks into backend/vendor
#    the first time (tools/stockfish/fetch.sh). Needs the NDK (r28 or newer), the Android Rust
#    targets and cargo-ndk; see the script's header.
CARGO_TARGET_DIR=~/cargo-target/kr-android tools/android/build-native.sh

# 1. The web part (Windows or WSL), from frontend/:
npm run android:sync          # builds dist-app (--mode app) and copies it into android/

# 2. The APK, in WSL (Gradle on /mnt/c is slow, so build from a copy on the Linux disk):
rsync -a --delete --exclude build --exclude .gradle --exclude local.properties \
  /mnt/c/Users/khhizr/rea_projects/chess-review-public/frontend/android/ ~/work/kr-mobile/frontend/android/
rsync -a --delete /mnt/c/Users/khhizr/rea_projects/chess-review-public/frontend/node_modules/@capacitor/ \
  ~/work/kr-mobile/frontend/node_modules/@capacitor/
cd ~/work/kr-mobile/frontend/android
echo "sdk.dir=$HOME/tools/android-sdk" > local.properties
sed -i 's/\r$//' gradlew && chmod +x gradlew
# The networks are assets from backend/vendor (the copy above has no backend/).
export KR_STOCKFISH_ASSETS=/mnt/c/Users/khhizr/rea_projects/chess-review-public/backend/vendor/stockfish/assets
JAVA_HOME=~/tools/re/jdk21 ./gradlew --no-daemon assembleDebug
# → app/build/outputs/apk/debug/app-debug.apk
```

A release build stops when the networks or a native library is missing (`checkOfflineEngine`), so a
bundle never goes out without reviews on the phone. A debug build without them still works: its
reviews go to the server.

Install on a phone with USB debugging on: `adb install -r app-debug.apk`, or copy the APK to the phone
and open it (allow installs from that app).

### The Play Store bundle

The Play package is `com.devianlabs.knightreview` (registered in Play Console by Devian Labs Studio).
Play App Signing holds the app signing key; the bundle is signed with an upload key that never enters
the repository. The release build signs only when these are set (otherwise `bundleRelease` makes an
unsigned bundle):

```bash
export KR_UPLOAD_STORE=~/.local/share/knightreview/knightreview-upload.p12   # PKCS12 upload key
export KR_UPLOAD_ALIAS=knightreview
export KR_UPLOAD_STORE_PASSWORD=...   # never commit; PKCS12 uses the same password for the key
export KR_UPLOAD_KEY_PASSWORD="$KR_UPLOAD_STORE_PASSWORD"
JAVA_HOME=~/tools/re/jdk21 ./gradlew --no-daemon bundleRelease
# → app/build/outputs/bundle/release/app-release.aab
```

Raise `versionCode` in `android/app/build.gradle` for every upload. Play refuses a code it has seen.
Back up the upload key and its password. If it is lost, Play Console can reset the upload key (App
integrity → Play app signing), but that takes a support request.

The privacy policy is `frontend/public/privacy.html`: the app bundles it (Settings → Privacy policy, and
the link on setup) and the website serves it at `https://knightreview.online/privacy.html` for the
store listing. The listing icon is `docs/mobile/play-icon-512.png`.

## Checked so far

- Typecheck, lint and the unit tests (the haptic table, the move-to-haptic rules, the PGN facts the
  list shows, how the sound pack's takes are found and picked).
- The whole flow in a phone-sized browser (Edge, 412 × 915, touch): setup, the list, opening a game,
  the review run against the public server, the report, the review, a coach phrase, a coach line,
  retry, options, settings. The desktop review page renders as before.
- The app build loads its sound index and all ten sound files at start-up, and Edge decodes each one.
  The website build still loads its own pack, one file per sound, with no index.
- The debug APK builds; it contains the app build, the haptics plugin and the app's sounds.

Not checked yet, because it needs a phone: the haptics themselves, the sounds through a phone's
speaker, the back button, the status bar insets, the keyboard on setup, and opening a game on
Chess.com from the app.

Reviews on the phone, checked without a phone: the parity test (16 games, every field identical; on
emulated Arm, both Arm builds, 2 games each, identical too), engine memory
(360, 550 and 741 MB with one to three engines), the Android libraries (16 KB pages, no C++ runtime
to ship), and the API client's routing (src/api/client.test.ts). Not checked yet, because it needs a
phone: a review's speed and heat on real phones, which is what the engine counts in
`OfflineReviewPlugin.enginesFor` should be tuned against.

## Not done yet

- **Phones on the website.** The website could open this interface on phones, but the home page's
  text is what search engines index on mobile, so that needs its own decision.
- iOS (needs a Mac or a macOS build service, and a Core Haptics version of the plugin). Stockfish
  already runs inside the app's process, as iOS requires.
- Reviews on the phone while the app is in the background: Android pauses the app soon after it leaves
  the screen, and the review then waits until it is back. A foreground service would let it finish.
- "Review ready" notifications for long runs, sharing a move, older games beyond the latest 30 per site.
- The trainer, as a Learn tab, once it is merged.
