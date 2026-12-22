# Roadmap to v1.0

New standalone app, new name, built from the core of ytm-rs-enhanced.
No fixed release date. Each stage ends when its "Done when" line is true.

## 0. Bridge release
v0.4.6 on `feat/coal-ui`. Frozen: only fix what stops the app from being usable.

## 1. Untangle the core (old repo, new branch)
- Move auto-advance, crossfade, AutoMix trigger and cover clip handling out of the egui app.
- Small steps, with tests after each one.
- Stop video decoding from producing egui image types.
**Done when:** `cargo test --locked` passes and playback, AutoMix and covers still work.

## 2. Framework spike (throwaway code)
Try Tauri 2 first; Slint as the backup. Build one screen that has:
- an audio track playing
- one animated cover / Canvas video
- full-screen, word-synced lyrics with 3 different effects
**Done when:** it stays smooth and in sync on the PC in fullscreen, and memory use is acceptable to me.
Then write down the framework choice and why.

## 3. New repo with a plain player
- Pick the name.
- Carry over the core, GPL-3.0 license and copyright notices; note what was changed and when.
- Own data folder and keyring name.
- Sign in, search, queue, play. Media keys / Windows controls.
**Done when:** I can use it for a full day of listening.

## 4. Visuals
- Spotify Canvas / animated covers, then AutoMix.
- Full-screen lyrics, top anchored.
- One file per effect behind a shared interface.
- Preview mode: play any effect on demand, with sliders and 0.25x speed.
- Port effects a few at a time, favorites first. Not all 50 are required for v1.0.
- Keep only reliable lyric providers.
**Done when:** my 10 favorite effects look as good as or better than in v0.4.6.

## 5. Onboarding and release
- First-run setup.
- Test on a clean Windows user account.
- v1.0.

## After v1.0
Bug fixes, more effects, themes. Then, if wanted: offline downloads, Discord Rich Presence, Linux and macOS.

## Proposed scope (change if needed)
| Feature | v1.0 |
|---|---|
| Media keys / Windows controls | Yes |
| Offline downloads | Later |
| Discord Rich Presence | Later |
| Local uploads | No |
| Scrobblers | No |
| lyrics-server | Only if word-synced lyrics need it |

## Rules for coding agents
- One task per session. Commit after each approved step.
- Do not change approved effects unless asked.
- Before each task, say which model fits it and why.
