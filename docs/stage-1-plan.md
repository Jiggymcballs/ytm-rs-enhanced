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
| 5. Auto-advance and crossfade | Move song-ending event handling, then `next`, `prev` and starting a track. Probably needs splitting | Tests for repeat, sleep timer, A-B loop, jam guest | Opus 5.6 |
| 6. Cover clips | Move lookup, prefetch and prewarm timing; textures stay in the interface | Transitions, seeking back, resizing, hiding the window | Opus 5.6 |

Every step also has to pass `cargo clippy --locked --all-targets -- -D warnings`
and `cargo test --locked`, then run the app against
[listening-checklist.md](listening-checklist.md).

## Done when

- Tests pass.
- Nothing in `src/player/` or `video.rs` refers to egui.
- Playback, AutoMix and covers behave as before by ear and eye.

## Choices

- No separate timer yet. The egui loop keeps ticking the controller; the timer
  comes in stage 3, so a timing change doesn't get mixed into the move.
- The other small egui couplings (thumbnail rectangles, dialogs, icons) stay
  unless moved code needs them gone.
