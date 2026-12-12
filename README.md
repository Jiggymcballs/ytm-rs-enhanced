> [!NOTE]
> **Community Fork of [`grapedjuice/ytm-rs`](https://github.com/grapedjuice/ytm-rs)**
>
> **ytm-rs enhanced** is a community fork of [ytm-rs](https://github.com/grapedjuice/ytm-rs) by [grapedjuice](https://github.com/grapedjuice) and its contributors, licensed under [GPL-3.0](LICENSE). All core YouTube Music playback, library, lyrics, themes, and desktop features belong to upstream `ytm-rs` — see the [upstream README](https://github.com/grapedjuice/ytm-rs#readme) for the full feature list.

<div align="center">
  <img src="assets/icon/icon.png" alt="ytm-rs enhanced icon" width="96">
  <h1>ytm-rs enhanced</h1>
  <p><strong>Native Rust YouTube Music desktop client — enhanced with Spotify Canvas, the Canvas Stage theme &amp; portrait mini player, and toggleable AI AutoMix.</strong></p>

  <p>
    <a href="https://github.com/Jiggymcballs/ytm-rs-enhanced/releases/latest"><img src="https://img.shields.io/github/v/release/Jiggymcballs/ytm-rs-enhanced?style=flat-square&color=ff4e45" alt="Latest release"></a>
    <a href="https://github.com/Jiggymcballs/ytm-rs-enhanced/releases"><img src="https://img.shields.io/github/downloads/Jiggymcballs/ytm-rs-enhanced/total?style=flat-square&color=ff4e45" alt="Downloads"></a>
    <img src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-333?style=flat-square" alt="Platforms">
    <a href="LICENSE"><img src="https://img.shields.io/github/license/Jiggymcballs/ytm-rs-enhanced?style=flat-square&color=333" alt="License: GPL-3.0"></a>
    <a href="https://github.com/grapedjuice/ytm-rs"><img src="https://img.shields.io/badge/upstream-grapedjuice%2Fytm--rs-24292e?style=flat-square&logo=github" alt="Upstream ytm-rs"></a>
  </p>

  <p>
    <a href="#what-this-fork-adds">What's Added</a> ·
    <a href="#new-settings">Settings</a> ·
    <a href="#installation">Download</a> ·
    <a href="#building-from-source">Build from source</a> ·
    <a href="https://github.com/grapedjuice/ytm-rs">Upstream ytm-rs</a>
  </p>
</div>

## What This Fork Adds

Built on upstream `ytm-rs` (`v0.4.2+`) while keeping its lightweight native footprint (**~130 MB RAM**, no Electron or embedded browser):

- **Spotify Canvas & Apple Music Animated Covers**
  - Plays looping vertical Spotify Canvas `.mp4` clips in Now Playing and the mini player alongside Apple Music animated covers (uses your signed-in Spotify session from *Transfer from Spotify*, decoded natively with pure Rust + OpenH264).
  - Bounded 50 MB LRU disk cache (`spotify_canvas/`), automatic pre-caching of the next track, and just-in-time frame pre-warming before track changes for seamless Canvas-to-Canvas transitions.
- **Canvas Stage Theme & Portrait Mini Player**
  - Dark full-bleed **Canvas Stage** theme (`assets/themes/presets/canvas-stage.json`) with a full-screen live blurred video backdrop, unclipped foreground Canvas, larger album-art fallback when no Canvas exists, and a smooth side-by-side split when opening lyrics (Canvas glides left, lyrics appear on the right).
  - Animated single-line karaoke lyrics bar at the bottom with character-level wipe, glow, float, and smooth pop-up background vocals underneath the active line.
  - Reworked **portrait mini player** (`270×430`, resizable) with hover-reveal controls and click-to-flip full scrollable karaoke lyrics.
- **Toggleable AI AutoMix & Organic Cover Bleed**
  - Optional on-demand neural transition planner using dynamically loaded ONNX Runtime (`ort` `load-dynamic`) — **zero DLL loaded and zero extra RAM while AutoMix is off**.
  - Downloads quantized `Beat This!` (beat/downbeat tracking) and `Open-Unmix UMX-HQ` (vocal mask estimation) models on demand, pairs them with Krumhansl-Schmuckler Camelot key detection, caches analyses on disk (~4 KB/track), and drops ONNX sessions immediately after each pass.
  - Plans per-pair beat-counted blends with **pitch-preserving beatmatch tempo ramping** (matches the incoming song's speed to the outgoing song's BPM during the blend, then smoothly glides back to its original BPM), incoming downbeat cueing, vocal-clash avoidance, live/spoken-word clean cuts, 24 dB/oct Butterworth filter sweeps, midpoint bass swap, and beat-synced tape echo-out tails.
  - Dual-deck **AutoMix preview card** (sparkle icon in the player bar) showing both current and upcoming BPM (including live tempo-ramp readouts), color-coded Camelot key pills, 3-band waveforms, beat ticks, blend window, centered duration pill, golden fade curves, and a seekbar blend-zone highlight.
  - **Organic cover/Canvas bleed** transitions active strictly during AutoMix blends (manual skips switch cleanly unless enabled).

## New Settings

- **Settings › Playback:**
  - *AutoMix (AI)* — enables neural beat/vocal transitions (automatically disables manual crossfade duration)
  - *AutoMix when skipping* — off by default so manual skips cut immediately
  - *Cover art transitions* & *Mini-player cover transitions* — organic cover/Canvas bleed during AutoMix
  - *AutoMix AI model* — download or delete models on demand, plus CPU budget (*Efficient* / *Balanced* / *Performance*)
- **Settings › Appearance:**
  - *Animated covers* & *Animated covers source* (*Spotify first*, *Apple Music first*, *Spotify only*, or *Apple Music only*)

## Installation

Download the installer or portable archive for Windows, macOS, or Linux from the [latest release](https://github.com/Jiggymcballs/ytm-rs-enhanced/releases/latest). Installed builds check `Jiggymcballs/ytm-rs-enhanced` for updates (configurable in **Settings › About › Updates**).

> [!NOTE]
> Fork builds are **unsigned**. On Windows SmartScreen, click **More info → Run anyway**; on macOS, allow the app in **System Settings → Privacy & Security**.

**Linux one-line installer:**
```sh
curl -fsSL https://raw.githubusercontent.com/Jiggymcballs/ytm-rs-enhanced/main/linux/install.sh | sh
```

## Building from Source

Requires the [Rust toolchain](https://rustup.rs/) (and MSVC C++ build tools on Windows):

```sh
git clone https://github.com/Jiggymcballs/ytm-rs-enhanced.git
cd ytm-rs-enhanced
cargo build --release --locked
```

Output binary: `target/release/ytm-rs.exe` (Windows) or `target/release/ytm-rs` (macOS/Linux).

## License & Credits

Licensed under [GPL-3.0](LICENSE).

Huge thanks to [grapedjuice](https://github.com/grapedjuice) and all [upstream ytm-rs contributors](https://github.com/grapedjuice/ytm-rs/graphs/contributors) for building `ytm-rs`.
