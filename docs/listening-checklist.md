# Listening checklist

Run `cargo run --release --locked` and compare against v0.4.6. Note anything
that already misbehaves before step 1, so it isn't blamed on the refactor.

Last pass: 2026-12-22, on the finished stage 1 code. Everything tried passed. The
baseline before step 1 had two problems, both fixed since: a small cover flash on
AutoMix transitions, and seeking back before a transition jumping forward in the
next song.

## Playback

- [works] Play a song, pause, resume, seek forward and back.
- [works] Let a song end: the next one starts, and title, art and lyrics change.
- [works] Next and Previous, from the app and from the keyboard media keys.
- [works] Skip five songs quickly: the song heard matches the song shown.
- [works] Repeat one, then Repeat all on the last song of a short queue.
- [works] Shuffle on and off.
- [works] Gapless (crossfade and AutoMix off): an album that runs together has no gap.
- [works] Crossfade on: songs blend when they end.
- [dont use it] A-B loop holds; sleep timer "end of song" stops after the song.
- [dont use it] Jam as a guest, if you use it: follows the host.

## AutoMix

- [works] Turn it on: the card shows analysis, then a planned blend.
- [works] Let three transitions play through: no gap, jump or wrong tempo afterwards.
- [works] Minimize to the tray before a transition: it still blends.
- [works] Change the next song just before a transition: the new one blends in.
- [works] Skip during a blend: only the new song plays.

## Covers and video

- [on songs with spotify canvas or apple music, it works] Animated covers on: an Apple cover and a Spotify Canvas both play.
- [works] AutoMix transition: the cover dissolves, with no flash of a still cover.
- [works] Manual skip: clean switch, no dissolve.
- [works] Seek back just before a transition, then let it happen again.
- [works] Resize, fullscreen, mini player, minimize and restore: the clip comes back.
- [works] A music video stays in step with the audio after seeking.
