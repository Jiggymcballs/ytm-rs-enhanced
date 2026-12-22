# Roadmap to v1.0

**Ember**: a new standalone app, built from the core of ytm-rs-enhanced.
No fixed release date. Each stage ends when its "Done when" line is true.

## 0. Bridge release
v0.4.6 on `feat/coal-ui`. Frozen: only fix what stops the app from being usable.

## 1. Untangle the core (old repo, new branch)
- Move auto-advance, crossfade, AutoMix trigger and cover clip handling out of the egui app.
- Small steps, with tests after each one.
- Stop video decoding from producing egui image types.
**Done when:** `cargo test --locked` passes and playback, AutoMix and covers still work.

## 2. Framework
**Chosen: Tauri 2.**

## 3. New repo with a plain player
- Name: Ember. Repo: `ember-player`, private to start.
- Steps: [new-repo-plan.md](new-repo-plan.md).
- Carry over the core, GPL-3.0 license and copyright notices; note what was changed and when.
- Own data folder and keyring name.
- Sign in, search, library and playlists, queue, play. Media keys / Windows controls.
**Done when:** I can use it for a full day of listening.

## 4. Clean UI
- Tidy the player's screens before adding visuals.
**Done when:** I am happy with how the plain player looks and works.

## 5. Covers and AutoMix
- Spotify Canvas / animated covers, then AutoMix.
**Done when:** covers and AutoMix work as well as in v0.4.6.

## 6. Plain synced lyrics
- Full-screen lyrics, top anchored, no effects yet.
- Keep only reliable lyric providers.
**Done when:** lyrics stay in sync in fullscreen.

## 7. Onboarding
- First-run setup.
- Test on a clean Windows user account.
**Done when:** a clean account gets from first launch to music playing.

## 8. Effects, then v1.0
The last step before v1.0.
- One file per effect behind a shared interface.
- Preview mode: play any effect on demand, with sliders and 0.25x speed.
- Port a few favorites. Not all 50 are required for v1.0.
**Done when:** my favorite effects look as good as or better than in v0.4.6. Then release v1.0.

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
