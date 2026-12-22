# Stage 1 plan: untangle the core

Approved. Implements stage 1 of [ROADMAP.md](ROADMAP.md), using
[rewrite-map.md](rewrite-map.md).

Playback, AutoMix and cover state moves a piece at a time into a new
`src/player/` folder with no egui in it. The interface calls it, then does its
own screen updates.

Branch: `refactor/stage-1-core`, from `feat/coal-ui`. Each step is one session
and one commit, made after approval.

| Step | What changes | Extra check | Model |
|---|---|---|---|
| 0. Baseline | Create the branch, commit the docs, run clippy and tests, write a listening checklist | Record anything that already fails | Sonnet 5.6 |
| 1. Video frames | `video.rs` returns its own pixel buffer. `art.rs`, `ui/nowplaying.rs` and the Canvas test adapt | Music video and both cover sources; CPU use, since there may be one extra copy per frame | Sonnet 5.6 |
| 2. Queue | Move `queue.rs`, `shuffle.rs` and `Repeat` to `player/`, no behavior change | Existing queue tests pass | Sonnet 5.6 |
| 3. AutoMix trigger | Move `set_crossfade` and `tick_automix_ai` | New tests for when analysis runs or is skipped | Opus 5.6 |
| 4. Generations and gapless | Move the generation counter, `stage_next` and `sync_staged` | Tests for stale and staged tracks; gapless album | Opus 5.6 |
| 5a. Song endings | Move the decision in `pump` when a song ends or nears its end: next, again, loop back, sleep or nothing. The interface still carries it out | Tests for Repeat one, sleep timer, A-B loop, jam guest, stale events | Opus 5.6 |
| 5b. Next and Previous | Move the rules in `next`, `prev` and `skip_disliked`, including whether a skip blends or cuts. `App::next` and `App::prev` stay as thin wrappers | Tests for hidden songs, the 3-second Previous rule, blend or cut; skipping during a blend | Opus 5.6 |
| 5c. Starting a song | Move the playback half of `start_current` and the state resets it shares with `on_gapless_advanced`. Art, lyrics, media controls and toasts stay in the interface | Tests for a fresh start, resuming partway, video/song swap, blend or cut; restarting the app mid-song | Opus 5.6 |
| 5d. Seek-back fix | Fix the seek-back problem (below). The only behavior change in step 5 | A test for each cause confirmed; seeking back before and during a blend | Opus 5.6 |
| 6. Cover clips | Move lookup, prefetch and prewarm timing; textures stay in the interface | Transitions, seeking back, resizing, hiding the window | Opus 5.6 |

Every step also has to pass `cargo clippy --locked --all-targets -- -D warnings`
and `cargo test --locked`, then run the app against
[listening-checklist.md](listening-checklist.md).

## The seek-back problem (5d)

Seeking back around a transition can jump forward in the next song instead. Two
likely causes, from reading the code. Reproduce them before fixing:

1. Once a blend begins, the next song is the current one, so a seek-bar drag
   begun on the old song lands in the next one. Fix: ignore that drag. Going
   back to the old song mid-blend is a separate feature.
2. While a seek back is being prepared, the old position keeps running. If it
   reaches the blend point first, the next song starts and the seek is dropped.

## Later fixes

Both predate the refactor and change behavior, so each gets its own commit after step 5:

- **Skipping during a blend is abrupt.** With "when skipping" off, Next stops the blend and
  both songs at once, then starts the next song. Use the short fade that skipping mid-blend
  already gets with it on (`QUICK_FADE_MS` in `src/audio.rs`).
- **Repeat one doesn't blend after seeking close to the end.** Seeking past the point where the
  blend would begin (the last 4 seconds of an 8-second crossfade, say) plays the song out and
  restarts it. Blend over what's left instead.

## Done when

- Tests pass.
- Nothing in `src/player/` or `video.rs` refers to egui.
- Playback, AutoMix and covers behave as before by ear and eye.

## Choices

- No separate timer yet. The egui loop keeps ticking the controller; the timer
  comes in stage 3, so a timing change doesn't get mixed into the move.
- The other small egui couplings (thumbnail rectangles, dialogs, icons) stay
  unless moved code needs them gone.
