# Listening checklist

Run `cargo run --release --locked` and compare against v0.4.6. Note anything
that already misbehaves before step 1, so it isn't blamed on the refactor.

## Playback

- [ ] Play a song, pause, resume, seek forward and back.
- [ ] Let a song end: the next one starts, and title, art and lyrics change.
- [ ] Next and Previous, from the app and from the keyboard media keys.
- [ ] Skip five songs quickly: the song heard matches the song shown.
- [ ] Repeat one, then Repeat all on the last song of a short queue.
- [ ] Shuffle on and off.
- [ ] Gapless (crossfade and AutoMix off): an album that runs together has no gap.
- [ ] Crossfade on: songs blend when they end.
- [ ] A-B loop holds; sleep timer "end of song" stops after the song.
- [ ] Jam as a guest, if you use it: follows the host.

## AutoMix

- [ ] Turn it on: the card shows analysis, then a planned blend.
- [ ] Let three transitions play through: no gap, jump or wrong tempo afterwards.
- [ ] Minimize to the tray before a transition: it still blends.
- [ ] Change the next song just before a transition: the new one blends in.
- [ ] Skip during a blend: only the new song plays.

## Covers and video

- [ ] Animated covers on: an Apple cover and a Spotify Canvas both play.
- [ ] AutoMix transition: the cover dissolves, with no flash of a still cover.
- [ ] Manual skip: clean switch, no dissolve.
- [ ] Seek back just before a transition, then let it happen again.
- [ ] Resize, fullscreen, mini player, minimize and restore: the clip comes back.
- [ ] A music video stays in step with the audio after seeking.
