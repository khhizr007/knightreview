# KnightReview on Google Play: listing and declarations

What goes into Play Console for `com.devianlabs.knightreview` (Devian Labs Studio), kept here so a change
to the app can be checked against what the store says.

## Store listing

**App name** (30 max): `KnightReview: Chess Analysis`

**Short description** (80 max):

> Review your chess games and learn from your mistakes, for free.

**Full description** (4,000 max):

```text
KnightReview reviews your chess games and shows you what went right, what went wrong, and what you could have played instead.

Type your Chess.com or Lichess username, pick a game, and a moment later you have a full review. No account, no password, no daily limit.

WHAT YOU GET
• Move grades from Brilliant and Great down to Mistake, Miss and Blunder, so you see at a glance where the game turned.
• A coach that explains why in plain words: the fork, the pin, the piece left hanging, the threat that was missed. Tap a line to watch it played out on the board.
• Accuracy for both players, an evaluation graph and the key moments of the game.
• Retry: go back to a mistake and look for the better move yourself.
• Your own ideas count too. Play any move on the board and it is graded and explained the same way.
• Grades that fit your level. A move is judged by how much of your winning chances it keeps at your rating, not only by engine numbers.

MADE FOR YOUR PHONE
• Reviews run on your phone with Stockfish 18, even with no internet connection.
• Finished reviews are saved on your phone, so you can come back to them any time.
• Smooth board animations, sounds and haptic feedback, each with its own switch.
• Your recent games load straight from your public profile.

PRIVATE BY DESIGN
• No sign-up and no password. KnightReview only reads public games.
• No ads and no tracking.
• Your games are reviewed on your phone and stay there. Phones with too little memory for the engine use our server, which deletes its copy after a day.

OPEN SOURCE
KnightReview is free and open source under the GPL-3.0 licence: github.com/khhizr007/knightreview

KnightReview is an independent project and is not affiliated with Chess.com or Lichess.
```

**Graphics** (in `docs/mobile/play/`, made by the app build in a 414 × 736 phone viewport at 3×):

| Asset | File | Play requirement |
|---|---|---|
| App icon | `docs/mobile/play-icon-512.png` | 512 × 512 PNG |
| Feature graphic | `play/feature-graphic-1024x500.png` | 1024 × 500 PNG or JPEG |
| Phone screenshots | `play/screenshot-1-mistake.png` … `screenshot-4-setup.png` | 2 to 8, 9:16, 1242 × 2208 |

The screenshots show the Opera game (Morphy, Paris 1858) and a seven-move trap game, both public
domain, so no real player's name is shown.

**Category**: App, Education. **Tags**: Education, Sports coaching.
**Contact**: saiyyedkhhizr@gmail.com, https://knightreview.online.
**Privacy policy**: https://knightreview.online/privacy.html (the same file the app bundles,
`frontend/public/privacy.html`; it is live once the website is redeployed from main).

## App content declarations

| Declaration | Answer | Why |
|---|---|---|
| Ads | No ads | No ad SDK, no ads. |
| Sign-in details (app access) | No sign-in | Reviewers type any public username, e.g. `hikaru` on Chess.com. |
| Government app | No | |
| Financial features | None | |
| Health features | None | |
| Trader status | The account's existing trader status | Devian Labs Studio is a trader; no app exception. |
| Target audience | Left to Khizr | Picking under-13 groups brings the Families policy (see below). |
| Content rating | Everyone / PEGI 3 expected | Questionnaire: no violence, sex, language, drugs, gambling, user-to-user chat, location sharing, purchases or open web browsing. |

## Data safety

What the app sends off the phone, from the code (`src/mobile/players.ts`, `src/lib/onlineGames.ts`,
`src/api/client.ts`):

| Data sent | To | Kept |
|---|---|---|
| The username being typed | Chess.com or Lichess public API | By that site |
| The game record (PGN: both usernames, ratings, moves, clocks, dates, game link), only when the review runs on the server | knightreview.online | One day |
| A position and move the user tries, with the review, only when the phone cannot grade it | knightreview.online (`/api/judge`) | Not stored |

Reviews and explored moves run on the phone by default (docs/mobile.md, "Reviews on the phone"); data
handled only on the phone is not "collected" in Play's terms. The game record still goes to the server on
phones that cannot run the engine (too little memory) and when the user turns off **Review on this
phone**, so the answers below stay as they are.

Play Console answers:

- Collects or shares required data types: **Yes**.
- Encrypted in transit: **Yes** (HTTPS only, cleartext refused in the manifest).
- Users can request deletion: **Yes**, by email (the privacy policy says how). No KnightReview accounts exist.
- **Personal info → User IDs** (the chess username): collected, not shared, not ephemeral (it is inside the
  stored game record), required, purpose *App functionality*.
- **App activity → Other user-generated content** (the game record): collected, not shared, not ephemeral,
  required, purpose *App functionality*.
- Not shared: the request to Chess.com or Lichess is the user asking for their own games there, which Play
  counts as a user-initiated transfer, and the review server is our own.
- Nothing else: no location, contacts, device IDs, analytics, crash reporting or ads SDKs.

## Families (only if under-13 age groups are picked)

Choosing any age group under 13 puts the app under Play's Families policy: content and data practices
must suit children, the app must not ask children for personal information beyond what is needed,
and the data a child enters (a username, which can be personal) must be disclosed. The current setup asks
for a public chess username, and sends game records to the server when a review runs there. Decide the
audience before choosing.
