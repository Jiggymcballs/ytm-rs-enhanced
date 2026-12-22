---
name: ui-shots
description: Captures and inspects real GPU-rendered screenshots of key UI states using the debug-only harness in src/ui/debug_shots.rs. Use whenever verifying visual UI changes in src/ui/ (especially glass.rs, nowplaying.rs, shell.rs, karaoke.rs, and lyric_fx.rs) or when the user invokes /ui-shots.
---

# Automated UI Screenshot Verification (`ui-shots`)

Captures the real rendered framebuffer (including GPU frost blur, grain, and glow meshes) via `egui::Context::request_screenshot`, saves PNGs to `target/ui-shots/`, and exits cleanly with `ViewportCommand::Close`.

## Safety
- `src/ui/debug_shots.rs` is gated with `#![cfg(debug_assertions)]` — completely compiled out of release builds and inert when `YTM_UI_SHOT_DIR` is unset.
- While `YTM_UI_SHOT_DIR` is set, `App::save_to` is skipped so user settings and sessions are never overwritten.
- In debug shot mode, `src/main.rs` bypasses single-instance `forward_show()` and `init_logging()` so it runs cleanly alongside an already-open app instance without truncating its log.

## PowerShell Command
```powershell
$env:YTM_UI_SHOT_DIR = "target/ui-shots"
$env:YTM_BACKGROUND = "1"
$env:YTM_UI_SHOT_WAIT_FRAMES = "15"   # optional; first scene waits at least 28 frames
$env:YTM_UI_SHOT_SCENES = "stage_default,stage_time,stage_sun,stage_rain,bar_idle_dim" # optional
cargo run --locked
Remove-Item Env:YTM_UI_SHOT_DIR, Env:YTM_BACKGROUND, Env:YTM_UI_SHOT_WAIT_FRAMES, Env:YTM_UI_SHOT_SCENES -ErrorAction SilentlyContinue
```

## Locked Binary Fallback
If `target\debug\ytm-rs.exe` is locked by a running instance (`Access is denied. (os error 5)`), run the command with an isolated target directory and delete it afterward:
```powershell
cargo run --locked --target-dir target/shot-tmp
Remove-Item -Recurse -Force target/shot-tmp -ErrorAction SilentlyContinue
```

## Workflow
1. **Capture**: Run the PowerShell command above (using the locked-binary fallback if needed). Verify `<scene>.png` files exist in `target/ui-shots/`.
2. **Inspect every PNG**: Open and inspect every captured PNG in `target/ui-shots/` (e.g., via `read_file`). Never claim a visual change looks good without inspecting the rendered output.
3. **Report honestly**: Summarize what looks good vs. any visual flaws spotted, specifically checking:
   - **Clipping**: hard cutoffs on motifs, halos, particles, or rounded corners.
   - **Box edges**: unintended hard lines, flat rules, or rectangular borders around whisper glass or atmospheric washes.
   - **Contrast over bright backgrounds**: text legibility, tint neutrality, and glow washout.
   - **Text overlap**: collisions between glyphs, chevrons, buttons, title/artist rows, or the bottom bar.
   - **Idle fade**: uniform dimming across glass fill, rim, thumbnail, text, and controls (`bar_idle_dim.png`).
4. **Fix & re-capture**: If visual flaws are found, fix them, rebuild, and re-run capture + inspection to confirm before wrapping up.
