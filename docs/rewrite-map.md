# Rewrite map: playback, Canvas / animated covers, AutoMix

What a standalone app with a different UI framework would need from this repo.
Written from the `feat/coal-ui` branch (0.4.6) by reading the source. Nothing was
built or run, and "egui-free" means no egui or eframe references in the file, not
that it compiles on its own.

All paths are under `src/`.

## Summary

- The audio engine, stream buffer, YouTube client and AutoMix DSP and planner are
  egui-free.
- **The logic that decides what plays and when is not.** Auto-advance, crossfade
  hand-off, gapless staging, the AutoMix analysis pass and the cover clip
  lifecycle are methods on the egui `App`. Expect to rewrite these, not move them.
- Video and cover clips decode into `egui::ColorImage`.
- Reusing any of this code keeps the new app under GPL-3.0.

## How the pieces connect

```
UI (egui App::logic, once per frame)
 |-- Req --> backend.rs (tokio) -- resolve --> stream.rs --> decoder
 |                                                            |
 |<-- Resp + wake() --                                        v
 |-- AudioCmd --> audio.rs (own thread) <---------------- AudioCmd::Start
 |<-- AudioEvent (Ending, Finished) + AudioStatus atomics
 |-- tick_automix_ai --> "automix-ai" thread --> status.set_mix_snapshot
 |-- Req::Canvas --> canvas.rs / spotify_canvas.rs --> video::Loop
```

`backend::Backend::new` and `audio::spawn` take a plain `wake` callback
(`main.rs:248-292`). That is the seam a new UI plugs into.

## UI-independent files

### Core playback

| File | Role |
|---|---|
| `audio.rs` | Output device, mixing, crossfade, gapless, events |
| `audio/eq.rs`, `limiter.rs`, `reverb.rs`, `spectrum.rs`, `stereo.rs`, `tempo.rs` | DSP chain |
| `stream.rs`, `hls.rs`, `hls/transport.rs` | Ranged and segmented download buffer, decoders |
| `backend.rs` | Request/response runtime, stream resolution, prefetch |
| `ytm.rs`, `ytmapi.rs`, `innertube.rs`, `webmusic.rs`, `jsc.rs`, `ytdlp.rs`, `node.rs` | YouTube Music client and fallbacks |
| `opus.rs`, `m4a.rs`, `mp3.rs`, `quality.rs`, `audio_cache.rs`, `trim.rs` | Formats and caching |
| `proxy.rs`, `vault.rs`, `locale.rs`, `i18n.rs`, `update.rs` | Networking, credentials, translations (`update` supplies GitHub requests and the portable data folder) |
| `sources.rs`, `sponsorblock.rs`, `heatmap.rs`, `hook.rs` | Extra sources and song data |
| `airplay.rs`, `airplay/*`, `chromecast.rs` | Speaker output, reached through `destination.rs` |

### AutoMix

| File | Role |
|---|---|
| `audio/automix.rs` | Transition DSP (crossfade, filter sweeps, echo-out) |
| `audio/automix_plan.rs` | Transition planner, `MixSnapshot` |
| `audio/automix_ai.rs` | Beat, vocal and key analysis, per-track disk cache |
| `audio/automix_models.rs` | On-demand ONNX Runtime and model download |

### Canvas / animated covers

| File | Role |
|---|---|
| `canvas.rs` | Apple Music animated cover lookup, clip download, source choice |
| `spotify_canvas.rs` | Spotify Canvas lookup and 50 MB disk cache |
| `transfer/spotify.rs` | Spotify web client that `spotify_canvas.rs` signs in through |
| `transfer/mod.rs` | Spotify account state (`has_spotify_session`), and playlist transfer you may not want |

## Tied to egui

### Small coupling: easy to cut

| File | Coupling | Fix |
|---|---|---|
| `model.rs` | Thumbnail crops return `egui::Rect` | Return your own rect type |
| `art.rs` | Takes `egui::ColorImage`, returns `Color32`; falls back to `theme::RED` | Plain RGB buffers |
| `preset.rs` | `Color32` in theme data; `art::soften` callers read `preset::active()` | Drop or replace presets |
| `destination.rs` | Icons from `theme::icon` | Move icons to the UI |
| `media.rs` | Imports `ui::Repeat` | Move the enum into the model |
| `downloads.rs` | `pick_folder(&egui::Context)` and `ui::picking` | Move the dialog to the UI |
| `playlist_export.rs` | `ui::picking` around a file dialog | Same |
| `cache.rs` | `Storage::size` / `clear` take `&egui::Context` | Pass a wake callback |

`stream.rs` calls two helpers in `downloads.rs`, and `backend.rs` calls it widely,
so playback pulls in `downloads.rs` and, through it, `art.rs` and `lyrics.rs`.

### Real work

| File | What is in it |
|---|---|
| `video.rs` | OpenH264 decode, `video::Loop` (covers) and `video::Player`. Decode logic is generic, but frames, blur, glow colors and crop are egui types. Changing the pixel type frees the whole file. |
| `ui/playback.rs` | `set_crossfade`, `tick_automix_ai`, `stage_next`, `sync_staged`, `next`, `tick_prefetch_canvas`, `tick_prefetch_lyrics`. Few direct egui calls, but all `impl App`. |
| `ui/responses.rs` | Handles `Resp` and `AudioEvent`: auto-advance, repeat, A-B loop, starting clip players |
| `ui/mod.rs` | `App` state, settings load and save, the tick order in `logic()` |
| `ui/nowplaying.rs` | `CoverClip`, `cover_clip`, `maybe_prewarm_next_clip`, `loop_source` (roughly lines 2275-2520), mixed with drawing |
| `ui/queue.rs`, `ui/shuffle.rs` | No egui calls, but `queue.rs` uses `widgets::RowPick`. Well tested and worth moving. |
| `ui/automix_card.rs`, `ui/bleed.rs`, `ui/mini.rs` | AutoMix card, seek-bar zone, cover dissolve. Rebuild in the new framework. |
| `images.rs`, `shader.rs`, `renderer.rs`, `theme.rs` | egui image loaders, GPU background, theming. Don't port. |

## What's fragile

### Timing and shared state

1. **The UI drives AutoMix.** `tick_automix_ai` runs from `logic()`. If the new
   framework stops ticking when the window is hidden or minimized, no plan is
   made and songs fall back to a plain duration-based blend.
2. **The UI drives the hand-off.** After `AudioEvent::Ending` the UI must advance
   the queue and get the next song started. The audio thread waits
   `HANDOFF_WAIT` (5 s), then fades out without it.
3. **Generations are shared mutable state.** The UI writes `wanted_gen`,
   `staged_gen`, `position_ms` and `duration_ms` on `AudioStatus` directly. A
   missed write can play a stale song or show the wrong position.
4. **Analysis depends on buffer state.** The current song must be fully
   downloaded and not a podcast feed. The next one needs at least 2 s in memory,
   and prefetched streams start head-only.
5. **`set_crossfade` is order-sensitive** and clears staged tracks. AutoMix,
   crossfade and gapless exclude each other, with checks in several places.
6. **Cover clips are tuned by hand:** prewarm about 6 s before the transition,
   release the decoder on seek-back, restart after a resize outside 0.8-1.25x,
   drop when hidden. The dissolve depends on `last_change_automix`. Getting this
   wrong shows as a flash of the still cover or as high memory use.
7. **Frame pacing is manual.** `request_repaint_after` calls keep clips and the
   AutoMix card moving. A new framework needs its own timers.

### Outside services (can break without any change here)

- **YouTube:** private API, JavaScript challenges, bot checks, `yt-dlp`.
- **Spotify Canvas:** needs the `sp_dc` cookie, a TOTP secret fetched from a
  third-party repository (`code.thetadev.de`, with a built-in fallback), and
  query hashes scraped from the web player.
- **Apple covers:** a token scraped from `music.apple.com` scripts.
- **AutoMix models:** downloaded from another project's GitHub release
  (`kushagrasinghx/BitChord`). Mirror them if the new app is meant to last.
  ONNX Runtime 1.20.1 comes from Microsoft's releases.

### Process and global state

- **The binary re-runs itself** for sign-in (`--login`, `--login-spotify`),
  `--turnstile` and the Sing worker. The new app's `main` has to handle those
  flags before starting any UI, or those features break.
- **Globals need setting up:** `proxy::init` first, then `sources::load`,
  `automix_models::init`, and the Sing and preset state.
- **`audio.rs` wraps every song in `sing::Sing`**, so `sing/` and `ort` come along
  even without the Sing feature, unless you remove the wrapper.
- **Don't share storage with this app.** The data folder and keyring service are
  both `ytm-rs`. Two apps rotating the same session cookies risk signing each
  other out. Rename both, or set `YTM_DATA_DIR` while developing (that does not
  rename the keyring service).
- **Settings** such as `automix` and `animated_covers` live in eframe's `app.ron`.
  A new app needs its own format, and a migration if you want to keep them.
- **Vendored patches** in `vendor/`: `winit` and `epaint` serve the egui UI.
  Keep the `souvlaki` patch if you keep media keys.

## Suggested order

1. Cut the small couplings and change `video.rs` to plain pixel buffers.
2. Pull the playback orchestration out of `App` into a UI-free controller that
   owns the queue, generations and its own timer. This addresses items 1-3.
3. Move AutoMix onto that controller, then the cover clip lifecycle.
4. Build the new UI on top.

Steps 1-3 can be done and tested here, in the egui app, before any new UI exists.

## Existing tests to carry over

`#[test]` counts in the files that matter most: `ui/queue.rs` 54, `audio.rs` 52,
`backend.rs` 42, `video.rs` 21, `stream.rs` 15, `ui/playback.rs` 12,
`ui/nowplaying.rs` 12. AutoMix (14 across four files) and Canvas (10 across two)
are thinly covered, so add tests before moving them.
