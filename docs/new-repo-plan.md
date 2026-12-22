# New repo plan: Ember, the plain player in Tauri 2

Stage 3 of [ROADMAP.md](ROADMAP.md). Written 2026-12-22 from branch
`refactor/stage-1-core` (commit `e1a9002`), [rewrite-map.md](rewrite-map.md) and
`C:\Coding\tauri-spike\DECISION.md`. `rewrite-map.md` predates stage 1: the playback
decisions it says to rewrite are now in `src/player/`, free of egui.

## Decided

| What | Decision, 2026-12-22 |
|---|---|
| Name | **Ember** where people read it, `ember-player` for the repo, folders and keyring |
| Repo | `ember-player`, private to start |
| Library and playlists | Part of the plain player (step 10) |
| Look | Matte black coal texture with frosted glass. See [Design direction](#design-direction) |
| Like button | Stage 4. Until then, Liked songs are only shown and played |
| Closing the window | Music stops and the app quits. Minimizing keeps it playing |
| End of the queue | Goes on with radio, on by default, with a switch to turn it off |
| Old features to bring back | Mini player, tray, start with Windows, global shortcuts. See [Cuts](#cuts) |
| Word-synced lyrics | Source decided in stage 6 |
| YouTube fixes | Checked monthly in the original ytm-rs, and whenever playback breaks. Copied by hand, each noted in `NOTICE.md` |

The longer name is used for folders and the keyring because "Ember" alone is common, and another
app could use the same folder. This PC has no app data folder or saved
sign-in by either name now.

## In short

- Bring 44 of the app's modules over as a library crate, `engine/`. Most are copied without
  edits; five need egui code cut out.
- Write one new Rust piece: a controller that owns the queue and has its own timer. It replaces
  what `App` does in `src/ui/playback.rs` and `src/ui/responses.rs`.
- The page is plain HTML, CSS and JavaScript, as in the spike. It shows state and sends
  commands. It decides nothing about playback.
- Windows only until after v1.0.
- 13 steps, one session each. The name is in the data folder, the keyring and the window's
  identifier from the start: changing it later signs you out.

## What was checked

A throwaway copy of the file list below was built outside this repo:

- It compiles on Windows, with no egui, eframe or video decoder among its libraries, and with
  the `tao` and `wry` versions Tauri uses.
- 796 of its 802 tests pass (another 39 are off by default, as they are today). The six that
  fail test things cut here: other languages, unused messages, and links to jams and themes.
- Run the tests as one process. Run as three at once, a keyring test failed; alone it passed
  every time. The keyring code only guards against clashes inside one process.

Not checked: the new crate inside Tauri, sign-in, streaming, or media keys from a Tauri window.
Steps 2 to 11 do that.

## Files to bring over

All paths are under `src/`. A name covers its `.rs` file and its folder.

### Copy without edits (39)

| Group | Modules |
|---|---|
| Playback decisions | `player/` |
| Audio engine | `audio`, `sing`, `hook`, `destination`, `airplay`, `chromecast` |
| Streams and formats | `stream`, `hls`, `opus`, `m4a`, `mp3`, `quality`, `audio_cache` |
| YouTube Music | `backend`, `ytm`, `ytmapi`, `innertube`, `webmusic`, `jsc`, `ytdlp`, `node`, `sources`, `sponsorblock`, `heatmap` |
| Sign-in and network | `login`, `turnstile`, `vault`, `proxy` |
| Windows controls | `media` (with `media/thumbbar`) |
| Text | `i18n`, `locale`, `translate`, `lyrics`, `lyrics_cache` |
| Needed to compile, used later | `canvas`, `spotify_canvas`, `transfer`, `playlist_export` |

"Without edits" is before the renames in [Names](#data-folder-keyring-and-other-names).

`sing`, `airplay`, `lyrics`, `transfer` and others are here only because `audio.rs` and
`backend.rs` refer to them. Untangling them now would mean editing the two largest core files
for no visible gain. They stay unused, and keeping the files close to the originals makes it
easier to copy over fixes when YouTube changes something.

### Copy, then cut the egui code (5)

| File | Cut |
|---|---|
| `model.rs` | `square_uv`, `wide_uv_for`, `wide_uv`: cropping is CSS now |
| `cache.rs` | `Storage::size` and `Storage::clear` |
| `downloads.rs` | `pick_folder` |
| `link.rs` | `pasted` |
| `open.rs` | `DrainLinks` |

Remove the tests of the cut code too, plus the jam and theme link tests in `link.rs`, one in
`downloads.rs` that needs `art.rs`, and one in `spotify_canvas.rs` that needs the video decoder.

### Replace with a small stand-in

These go in `engine/src/lib.rs`, as the spike did it. Add `#![allow(dead_code)]` there, since
much of the core has no caller yet:

| Instead of | Keep only |
|---|---|
| `video.rs` | `be32`, `be64`, `boxes`, `find` (about 25 lines). The page plays video itself, so OpenH264 isn't needed |
| `update.rs` | `portable_dir`, `bundle_of`, `asset_sha256`, `github_api` and its rate-limit helpers. **Leave the updater out: it installs releases of ytm-rs-enhanced** |
| `jam.rs` | The `QueueEntry` struct, which the queue uses |
| `discord.rs` | The `Badge` struct |
| `art.rs` | `Art`, `SIZE`, `process`, `playlist_cover`, doing nothing. The real file comes back in stage 5 |
| `theme.rs` | Two icon constants |
| `deeplink.rs`, `themes_site.rs` | One function each, returning `None` |
| `ui/mod.rs` | `picking`, which just runs its argument |
| `main.rs` | `data_dir`, `unix_ms`, `unix_secs`, `wayland_session` |

### Other files

| Bring | Why |
|---|---|
| `LICENSE` | GPL-3.0 |
| `locales/en-US/` | The core's messages. The `i18n` tests about other languages and unused messages need trimming |
| `assets/ejs/` | YouTube's JavaScript challenges (`jsc.rs`) |
| `src/testdata/`, `src/hls/testdata/` | Tests |
| `vendor/souvlaki/` with its `LICENSE` | Patched media controls. Leave `vendor/winit` and `vendor/epaint` |
| The `locales()` part of `build.rs` | Builds the messages in |
| `Cargo.lock` | A starting point, so the core keeps its tested versions |
| `docs/listening-checklist.md` | The checks for playback |

### Read, don't copy

The controller is written from these. They hold the order things must happen in:

| Old code | What to take from it |
|---|---|
| `ui/playback.rs`: `start_current`, `skip`, `seek_to`, `toggle` | Starting, skipping, seeking, pausing |
| `ui/playback.rs`: `stage_next`, `sync_staged`, `on_gapless_advanced` | Gapless |
| `ui/playback.rs`: `recover`, `top_up`, `restore_session` | A broken download, radio at the end, last session |
| `ui/responses.rs`: `pump`, `on_play_error` | Audio events, media keys, unplayable songs |
| `ui/integrations.rs`: `fetch_media_cover` | Cover for the Windows controls |
| `main.rs`: `main` | Start-up order |

Everything else in `ui/`, plus `theme`, `preset`, `shader`, `renderer`, `images`, `backdrop`,
`appicon`, `tray` and the like, stays behind.

## Folder layout

```
ember-player/
  LICENSE               GPL-3.0, unchanged
  NOTICE.md             where the code came from, what changed and when
  README.md
  Cargo.toml            workspace: engine, src-tauri
  Cargo.lock
  engine/               the core, no Tauri and no UI
    Cargo.toml
    build.rs
    assets/ejs/
    locales/en-US/
    src/
      lib.rs            module list, stand-ins
      names.rs          the app's names, in one place
      controller.rs     new: queue, plays, its own timer
      clock.rs          new: the three timing fixes
      player/, audio.rs, backend.rs, ...
  src-tauri/            window, commands, media controls
    tauri.conf.json
    capabilities/
    icons/
    src/
      main.rs           start-up order, sign-in child process
      commands.rs       what the page can call
      media.rs          connects engine::media to the window
  ui/                   plain HTML, CSS, JS, no build step
    index.html
    style.css           coal and glass values at the top
    coal.png            grain tile
    js/
  vendor/souvlaki/
  docs/
```

Two crates, so `cargo test -p engine` runs without building Tauri. The crate can't be called
`core`, which is Rust's own.

**How the parts talk:**

- The controller runs on its own thread and wakes on backend answers, audio events, page
  commands, media keys, and a 100 ms timer. This removes the first two problems in
  `rewrite-map.md`: nothing stops when the window is hidden.
- The page calls commands (`play`, `pause`, `seek`, `search`, ...). Rust sends a `player` event
  whenever the song, queue or play state changes, so a pause from a media key shows at once.
- The page asks for the position 10 times a second and estimates in between, as in the spike.
- Most backend answers (`SearchResults`, `Collection`, `Library`) can't be sent as JSON yet.
  `Track`, `Card` and `Thumb` can. Add small structs for the page in `commands.rs`.
- Set a content security policy that allows covers only from Google's image hosts. The spike had
  none, but this page shows text and images from the internet. Put titles in as text, never as
  HTML.

## GPL-3.0 notices

Not legal advice; this is what the license text asks for. The code is **GPL-3.0-only**, so the
new app is too, with no "or later". The source files carry no copyright lines of their own, so
`NOTICE.md` has to say it:

```markdown
# Ember

Copyright (C) 2026 Jiggymcballs

Based on ytm-rs-enhanced (https://github.com/Jiggymcballs/ytm-rs-enhanced),
commit <full hash>, itself a fork of ytm-rs
(https://github.com/grapedjuice/ytm-rs).
Copyright (C) 2026 grapedjuice and the ytm-rs contributors.

This program is free software under the GNU General Public License,
version 3 only. It comes with no warranty. See LICENSE.

## What was changed

- <date>: copied the files under engine/ from that commit.
- <date>: removed the egui interface; added a controller and a Tauri window.

## Other code included

- souvlaki, MIT, vendor/souvlaki/LICENSE
- yt-dlp's EJS solver, notices inside engine/assets/ejs/
```

Also:

- **Commit the copied files unedited first**, then edit them in the next commit. Git then shows
  exactly what changed and when. Dates in `NOTICE.md` cover people who get the source without
  git.
- `license = "GPL-3.0-only"` in both `Cargo.toml` files.
- An About screen with the copyright line, "no warranty", the license and a link to the source.
- Every published build needs the source for that exact version, so tag each release.
- Before the first public release, list the licenses of the Rust libraries built in
  (`cargo about` can write that list). `art.rs` follows an MIT project (Kawarp), so add it to
  the notices when that file returns in stage 5.

## Data folder, keyring and other names

The new app must never share the old one's session: both would refresh the same Google cookies
and could sign each other out. You sign in again in the new app; nothing is copied over.

| What | Now | New |
|---|---|---|
| Data folder | `%APPDATA%\ytm-rs\data` | `%APPDATA%\ember-player\data` |
| Keyring service (`SERVICE` in `vault.rs`) | `ytm-rs` | `ember-player` |
| Default folder check (`key` in `vault.rs`) | `ytm-rs` | `ember-player`, always the same as the data folder |
| Tauri identifier, which names the page's own folder in `%LOCALAPPDATA%` | none | `io.github.jiggymcballs.ember-player` |
| Development profile variable | `YTM_DATA_DIR` | `EMBER_DATA_DIR` |
| Media controls (`attach` in `media.rs`) | `YT Music`, `ytm_rs`, `ytm-rs` | `Ember`, `ember_player`, `ember-player` |
| Name sent to servers and speakers (`sources.rs`, `lyrics.rs`, `automix_models.rs`, `ap2.rs`, `chromecast.rs`) | `ytm-rs`, in `lyrics.rs` with the original project's address | `ember-player`, with no address while the repo is private |
| Downloads folder (`default_folder` in `downloads.rs`) | `Music\ytm-rs` | `Music\Ember` |

- Put the names in `engine/src/names.rs` and use them from there.
- Three tests that are off by default (in `transfer/` and `spotify_canvas.rs`) open the `ytm-rs`
  data folder directly. Change those too, or they use the old app's sign-in.
- `YTM_DATA_DIR` is easy to miss: if it's set, both apps use that one folder and that one
  sign-in, whatever the rest is called.
- Leave `YTM_BACKGROUND` as it is. Setting it to `1` keeps test plays out of your YouTube
  history, so use it for every automated run.
- Settings go in `settings.json` in the data folder, written to a temporary file and then
  renamed. The old `app.ron` isn't read.

## The three timing fixes

From `src-tauri/src/player.rs` in the spike. They go in `engine/src/clock.rs`, tested without
sound. The spike had two fixed songs, so each needs a little more in a real app:

| Fix | In the spike | Also needed here |
|---|---|---|
| **1. Wrong word first after a seek** | Send the seek target along as `since`, never show a position before it, and write the new position at once | Set `since` when a song **starts partway** too (last session, a reopened download). Reset it to 0 when gapless moves to the next song, which happens without a start |
| **2. Late words while a pause fades out** | For 400 ms after a pause, send `AudioCmd::Refresh` with each position request | Start the 400 ms when the engine's `playing` turns false, not when the page's button is clicked. A pause from a media key would be missed otherwise |
| **3. A word flickers** | Hold steps back smaller than 30 ms, in Rust and in the page | Clear the held position on every seek and new song, or a small seek back would be ignored |

Carry over `ui/sync.js` too: `estimate`, `wordIndexAt` and `LYRIC_OFFSET_MS`. The position shown
is `position_smooth()` minus `lyric_latency()`.

There are no lyrics until stage 6, but the seek bar uses the same clock, so the fixes go in now.
Repeat the spike's sound test in stage 6. It has only been run with WAV files, not streams.

## Design direction

Matte black coal with frosted glass. v0.4.6 already has a tuned version of it in
`src/ui/glass.rs`, so start from those values as CSS variables. Only the numbers move: the egui
drawing code stays behind.

| Part | Starting value |
|---|---|
| Coal base | `#0C0C0F`, neutral, with no blue cast |
| Surface, top to bottom | `#151519` to `#0B0B0E`; hover `#1C1C21` to `#131317`; pressed `#24242A` to `#1A1A1F` |
| Grain | A 128 px repeating tile at about 5% opacity. The numbers for it are in `build_bead_blasted_tile` |
| Glass (player bar) | `backdrop-filter: blur(22px)` under the coal base at 86% |
| Edges | 1 px light line at 7.5%, top edge at 9%. Dry, not glossy |
| Text | `#F2F2F5`; secondary at 56% |

- **Coal is for surfaces, glass is for what floats** over other content: the player bar, menus
  and dialogs.
- **When:** the values and the player bar in step 7, the other screens in steps 9 and 10. Fine
  tuning is stage 4, so the plain player isn't held up by looks.
- **Measure the blur.** The spike didn't test `backdrop-filter`. Blurring over something that
  moves, such as an animated cover, is the expensive case, so check frame rate and memory in
  step 7 and again in stage 5.
- **Readable first:** secondary text needs enough contrast over glass, a visible focus ring, and
  a solid coal surface when Windows' transparency effects are off.

## Steps

One session and one commit each, after your approval. Every step must pass
`cargo clippy --locked --all-targets -- -D warnings` and `cargo test --locked`, then be tried in
the running app.

| Step | What | Done when | Model and why |
|---|---|---|---|
| **1. Empty app** | New repo with the layout, `LICENSE`, `NOTICE.md`, identifier, content security policy, an empty window | The window opens; `%LOCALAPPDATA%` has the new folder | Sonnet 5.6: standard setup |
| **2. Bring the core over** | First commit: files unedited. Second: cuts, stand-ins, trimmed tests | `cargo test -p engine` passes; no egui in `cargo tree` | Sonnet 5.6: the list above is exact |
| **3. Own names** | `names.rs` and the table above | Tests for the data folder and keyring name; a search for `ytm-rs` finds only credits, comments and test folders | Sonnet 5.6: small, but check it yourself. It protects your sign-in |
| **4. One song plays** | The controller's thread and timer; play a fixed song ID signed out, pause, stop | You hear it, also with the window minimized | Opus 5.6: threads and play numbers, where mistakes play the wrong song |
| **5. Queue** | Next, Previous, song end, radio after the last song, gapless, repeat, shuffle, reopening a broken download, skipping an unplayable song | Tests for each; five quick skips play the song shown | Opus 5.6: the riskiest step |
| **6. Position** | `clock.rs` with the three fixes, `player` event, `position` command | A test for each fix and each "also needed" | Opus 5.6: timing |
| **7. Player bar** | Cover, title, play, skip, seek, volume, in coal and glass | Works with mouse and keyboard; seek bar doesn't jump; blur measured at 3440x1440 | Sonnet 5.6: ordinary page work |
| **8. Sign in and out** | Reuse `login.rs` as a child process; account name shown | Still signed in after a restart, and the old app too | Opus 5.6: handles your Google session |
| **9. Search and queue screens** | Search songs, albums, playlists; play, add, remove, reorder | A search result plays; the queue matches what you hear | Sonnet 5.6: lists and forms |
| **10. Library** | Your playlists, Liked Music, albums; open one and play it | A playlist of several hundred songs opens and plays in order | Sonnet 5.6: more of step 9 |
| **11. Windows controls** | `media.rs`: media keys, the Windows overlay, taskbar buttons | Keys work while another app is in front; a pause shows in the page at once | Opus 5.6: window handles and threads |
| **12. Settings and last session** | `settings.json`; volume, output device, radio switch, last queue and place; one running copy; closing quits; About screen | Closing the window ends the app. Restart mid-song and carry on from there; a second launch shows the first window | Sonnet 5.6: reading and writing one file |
| **13. A full day** | Use it for a day, following the listening checklist; note and fix problems | The roadmap's "Done when": a full day of listening | You, then Sonnet 5.6 or Opus 5.6 for each fix |

Steps 7 and 8 can swap.

### Traps, by step

- **2: `tao` and `wry` must move to Tauri's versions** (0.38 and 0.58; the old app has 0.37 and
  0.57). Cargo refuses to mix them, even on Windows, because both bring GTK. For the same reason
  leave out the old `Cargo.toml`'s Linux and macOS sections.
- **2: clippy complains about two things** that only show once the core is a library:
  `Format` in `playlist_export.rs` has to be `pub`, and `Ctl` in `sing/source.rs` wants a
  `Default`. Fix them in the second commit.
- **4: start-up order.** `main` first runs the Sing worker check, then the sign-in flags
  (`--login`, `--turnstile`), and only then Tauri. The app starts a copy of itself for sign-in,
  so without this a second main window opens. Then: `proxy::init`, `i18n::init`,
  `audio::spawn`, `Backend::new`.
- **4: when starting a song,** number the new play before sending `Stop` or `Handoff`, as
  `start_current` does. Otherwise late answers for the old song count for the new one.
- **5: turn crossfade and AutoMix off and gapless on.** Gapless only works with both off.
- **8: keep the sign-in window's browser flags** (`proxy::webview`). They turn off device-bound
  sessions; with those on, the copied sign-in stops working after some hours.
- **11: the media controls must stay on the window's thread.** They hold a window handle and
  can't move to the controller's thread; use Tauri's `run_on_main_thread`. Don't call
  `set_direct`: it lets media keys bypass the controller, which only the old window needed.
- **12: check for a running copy after the sign-in flags,** or the sign-in window is taken for a
  second launch.

## Cuts

Not in the plain player, but coming back:

| Cut | Until |
|---|---|
| Clean UI details, like button, Home, Explore, artist pages, comments | Stage 4 or later |
| Animated covers, AutoMix, cover colors, Spotify sign-in for Canvas | Stage 5 |
| Lyrics, translation | Stage 6 |
| First-run setup | Stage 7 |
| Lyric effects | Stage 8 |
| Automatic updates | Before the first public release |
| Mini player, tray, start with Windows, global shortcuts | Wanted; no stage set yet |
| Downloads, Discord, themes, Linux and macOS | After v1.0 |

Dropped:

- Equalizer, reverb, speed, sleep timer, A-B loop
- AirPlay and Chromecast speakers
- Showing music videos: they play as audio
- Listen together, Sing, Recognize song, remote control
- Spotify playlist transfer, own audio sources, SponsorBlock, proxy settings
- Uploading files, Last.fm, ListenBrainz (the roadmap already said no)
- Languages other than English

Some dropped features still have code in `engine/`, because the core files refer to it. It stays
unused and gets no buttons. Removing it is a cleanup for after step 13, once playback is proven.

## Still open

- **Which lyrics server?** Decide in stage 6. The core asks one run by the original project's
  maintainer. Compare the other providers first; then ask the maintainer, or run your own.
- **An accent color?** The coal look has none. The old app took one from the cover. Decide in
  stage 4.
- **When do the window extras come back?** I suggest after v1.0, with the other later features.

## Unclear, and what I assumed

- **The roadmap says no local uploads.** I took that as no uploading of files. Songs you
  already uploaded to YouTube Music may still play.
- **The spike's crossfade test** used the engine directly. The controller here is new, so its
  result doesn't cover step 5.
- **Taskbar buttons** attach to the window in a low-level way that was only ever used with the
  old window. If they fail in step 11, leave them out: media keys don't depend on them.
- **Memory:** the spike's 150 MB was without the YouTube client. Measure again after step 9.
