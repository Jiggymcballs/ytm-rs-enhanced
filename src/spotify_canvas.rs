//! Spotify Canvas: short looping vertical `.mp4` videos attached to tracks on Spotify,
//! played inside Now playing's cover slot by [`crate::video::Loop`].
//!
//! Requires a signed-in Spotify session (`sp_dc` cookie in the vault, shared with Transfer
//! from Spotify). Lookups are indexed on disk (hits for 30 days, misses for 3 days) and
//! downloaded `.mp4` clips are kept in a bounded 50 MB LRU disk cache under
//! `data_dir/spotify_canvas/`.
//!
//! Dev hook: `YTM_SPOTIFY_CANVAS=<path or URL>` serves that `.mp4` for every song without
//! contacting Spotify.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use anyhow::{Context, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::canvas::{clean_title, compilation, normalize, same_album, same_artists, same_title, split_artists};
use crate::model::Track;
use crate::transfer::spotify::{self, SearchHit};

/// Subdirectory inside `data_dir` where downloaded `.mp4` clips live (cleared by Settings › Storage).
pub const CACHE_DIR: &str = "spotify_canvas";

const VAULT_KEY: &str = "spotify sp_dc";
const DAY: u64 = 86_400;
const SESSION_TTL: u64 = 45 * 60;
const RETRY_BACKOFF: u64 = 10 * 60;
const MAX_INDEX_ENTRIES: usize = 3000;
const MAX_CACHE_BYTES: u64 = 50 * 1024 * 1024;
const MAX_CLIP_BYTES: usize = 20 * 1024 * 1024;
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";

// ---------------------------------------------------------------------------- protobuf wire

fn encode_varint(mut value: u64, out: &mut Vec<u8>) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            break;
        }
    }
}

fn read_varint(bytes: &[u8], pos: &mut usize) -> Option<u64> {
    let mut result = 0u64;
    let mut shift = 0u32;
    while *pos < bytes.len() && shift < 64 {
        let b = bytes[*pos];
        *pos += 1;
        result |= u64::from(b & 0x7f) << shift;
        if b & 0x80 == 0 {
            return Some(result);
        }
        shift += 7;
    }
    None
}

fn read_bytes<'a>(bytes: &'a [u8], pos: &mut usize) -> Option<&'a [u8]> {
    let len = usize::try_from(read_varint(bytes, pos)?).ok()?;
    let end = pos.checked_add(len)?;
    let slice = bytes.get(*pos..end)?;
    *pos = end;
    Some(slice)
}

fn skip_field(wire_type: u64, bytes: &[u8], pos: &mut usize) -> Option<()> {
    match wire_type {
        0 => {
            read_varint(bytes, pos)?;
        }
        1 => {
            let end = pos.checked_add(8)?;
            bytes.get(*pos..end)?;
            *pos = end;
        }
        2 => {
            read_bytes(bytes, pos)?;
        }
        5 => {
            let end = pos.checked_add(4)?;
            bytes.get(*pos..end)?;
            *pos = end;
        }
        _ => return None,
    }
    Some(())
}

/// Encodes `EntityCanvazRequest { repeated Entity entities = 1; }` for a single `spotify:track:<id>`.
pub(crate) fn encode_canvaz_request(track_uri: &str) -> Vec<u8> {
    let uri = track_uri.as_bytes();
    let mut entity = Vec::with_capacity(uri.len() + 4);
    entity.push(0x0a); // field 1, wire type 2 (string entity_uri)
    encode_varint(uri.len() as u64, &mut entity);
    entity.extend_from_slice(uri);

    let mut req = Vec::with_capacity(entity.len() + 4);
    req.push(0x0a); // field 1, wire type 2 (repeated Entity entities)
    encode_varint(entity.len() as u64, &mut req);
    req.extend_from_slice(&entity);
    req
}

struct CanvazItem {
    url: String,
    kind: u64,
    entity_uri: String,
}

fn parse_canvaz_item(bytes: &[u8]) -> Option<CanvazItem> {
    let mut pos = 0;
    let mut url = String::new();
    let mut kind = 2u64; // default VIDEO_LOOPING if omitted
    let mut entity_uri = String::new();
    while pos < bytes.len() {
        let tag = read_varint(bytes, &mut pos)?;
        let field = tag >> 3;
        let wire = tag & 0x07;
        match (field, wire) {
            (2, 2) => {
                if let Ok(s) = std::str::from_utf8(read_bytes(bytes, &mut pos)?) {
                    url = s.trim().to_owned();
                }
            }
            (4, 0) => {
                kind = read_varint(bytes, &mut pos)?;
            }
            (5, 2) => {
                if let Ok(s) = std::str::from_utf8(read_bytes(bytes, &mut pos)?) {
                    entity_uri = s.trim().to_owned();
                }
            }
            _ => skip_field(wire, bytes, &mut pos)?,
        }
    }
    (!url.is_empty()).then_some(CanvazItem { url, kind, entity_uri })
}

/// Decodes `EntityCanvazResponse` and returns the `.mp4` Canvas URL matching `wanted_uri`.
pub(crate) fn decode_canvaz_response(bytes: &[u8], wanted_uri: &str) -> Option<String> {
    let mut pos = 0;
    let mut items = Vec::new();
    while pos < bytes.len() {
        let tag = read_varint(bytes, &mut pos)?;
        let field = tag >> 3;
        let wire = tag & 0x07;
        match (field, wire) {
            (1, 2) => {
                let msg = read_bytes(bytes, &mut pos)?;
                if let Some(item) = parse_canvaz_item(msg) {
                    items.push(item);
                }
            }
            _ => skip_field(wire, bytes, &mut pos)?,
        }
    }
    // Prefer looping MP4 video entries (Canvas types 1..=3 or URLs ending in .mp4), skipping static images.
    let is_video = |c: &CanvazItem| {
        let lower = c.url.split('?').next().unwrap_or(&c.url).to_ascii_lowercase();
        lower.ends_with(".mp4") || matches!(c.kind, 1..=3)
    };
    let structured = items
        .iter()
        .find(|c| is_video(c) && c.entity_uri == wanted_uri)
        .or_else(|| items.iter().find(|c| is_video(c) && c.entity_uri.is_empty()))
        .or_else(|| items.iter().find(|c| is_video(c)))
        .map(|c| c.url.clone());
    structured.or_else(|| extract_cnvs_mp4_url(bytes))
}

/// Fallback scan for a plain `https://...cnvs.mp4` URL in raw response bytes, in case
/// Spotify shifts a protobuf field number.
fn extract_cnvs_mp4_url(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    let mut rest = text.as_ref();
    while let Some(at) = rest.find("https://") {
        let cand = &rest[at..];
        let end = cand
            .find(|c: char| c.is_control() || c.is_whitespace() || matches!(c, '"' | '\''))
            .unwrap_or(cand.len());
        let url = &cand[..end];
        if url.to_ascii_lowercase().ends_with(".cnvs.mp4") {
            return Some(url.to_owned());
        }
        rest = &cand[8..];
    }
    None
}

// ---------------------------------------------------------------------------- track matching

/// Picks the best Spotify track URI matching `track` from search results.
///
/// Requires normalized title and all credited artists to match, then ranks hits by
/// album similarity, duration proximity, exact normalized title, and non-compilation status.
pub(crate) fn pick_match(track: &Track, hits: &[SearchHit]) -> Option<String> {
    let artist_line = track.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ");
    let wanted_artists = split_artists(&artist_line);
    if wanted_artists.is_empty() {
        return None;
    }
    let cleaned_title = clean_title(&track.title);
    let full_norm_title = normalize(&track.title);
    let album = track.album.as_ref().map(|a| a.name.as_str()).filter(|a| !a.is_empty());

    let mut best: Option<(i32, &str)> = None;
    for hit in hits {
        let credited = hit.artists.join(", ");
        if !same_title(&hit.name, &cleaned_title) || !same_artists(&wanted_artists, &credited) {
            continue;
        }
        let mut score = 0i32;
        if normalize(&hit.name) == full_norm_title {
            score += 2;
        }
        if let Some(album) = album
            && !hit.album.is_empty()
            && same_album(&hit.album, album)
        {
            score += 4;
        }
        if let (Some(want), Some(got)) = (track.duration, hit.duration_secs) {
            let diff = want.abs_diff(got);
            if diff <= 3 {
                score += 3;
            } else if diff <= 10 {
                score += 2;
            } else if diff > 30 {
                score -= 2;
            }
        }
        if !hit.album.is_empty() && !compilation(&hit.album) {
            score += 1;
        }
        if best.is_none_or(|(best_score, _)| score > best_score) {
            best = Some((score, hit.uri.as_str()));
        }
    }
    best.map(|(_, uri)| uri.to_owned())
}

// ---------------------------------------------------------------------------- session

struct Session {
    cookie: Option<String>,
    client: Option<Arc<spotify::Client>>,
    expires_at: u64,
    retry_after: u64,
}

static SESSION: std::sync::LazyLock<tokio::sync::Mutex<Session>> = std::sync::LazyLock::new(|| {
    tokio::sync::Mutex::new(Session { cookie: None, client: None, expires_at: 0, retry_after: 0 })
});

/// Clears the cached Spotify client (called when the user signs in or out of Spotify).
pub fn invalidate_session() {
    if let Ok(mut s) = SESSION.try_lock() {
        s.cookie = None;
        s.client = None;
        s.expires_at = 0;
        s.retry_after = 0;
    } else if let Ok(rt) = tokio::runtime::Handle::try_current() {
        rt.spawn(async {
            let mut s = SESSION.lock().await;
            s.cookie = None;
            s.client = None;
            s.expires_at = 0;
            s.retry_after = 0;
        });
    }
}

fn read_sp_dc(data_dir: &Path) -> Option<String> {
    crate::vault::get(VAULT_KEY, data_dir)
        .and_then(|b| String::from_utf8(b).ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

async fn connect_session(data_dir: &Path, force_refresh: bool) -> Option<Arc<spotify::Client>> {
    let cookie = read_sp_dc(data_dir)?;
    let now = crate::unix_secs();
    let mut s = SESSION.lock().await;
    if !force_refresh
        && s.cookie.as_deref() == Some(cookie.as_str())
        && let Some(client) = s.client.as_ref().filter(|_| now < s.expires_at)
    {
        return Some(client.clone());
    }
    if !force_refresh && s.cookie.as_deref() == Some(cookie.as_str()) && now < s.retry_after {
        return None;
    }
    match spotify::Client::connect(Some(&cookie), data_dir).await {
        Ok(client) => {
            let client = Arc::new(client);
            s.cookie = Some(cookie);
            s.client = Some(client.clone());
            s.expires_at = now + SESSION_TTL;
            s.retry_after = 0;
            Some(client)
        }
        Err(e) => {
            log::warn!("spotify canvas session: {e:#}");
            s.cookie = Some(cookie);
            s.client = None;
            s.expires_at = 0;
            s.retry_after = now + RETRY_BACKOFF;
            None
        }
    }
}

fn is_unauthorized(err: &anyhow::Error) -> bool {
    err.downcast_ref::<reqwest::Error>().is_some_and(|e| e.status().is_some_and(|s| s.as_u16() == 401))
}

async fn lookup_remote(data_dir: &Path, track: &Track) -> anyhow::Result<Option<String>> {
    let title = clean_title(&track.title);
    let artist = track.artists.first().map(|a| a.name.as_str()).unwrap_or("").trim();
    if title.is_empty() || artist.is_empty() {
        return Ok(None);
    }
    let query = format!("{title} {artist}");
    for attempt in 0..2 {
        let Some(client) = connect_session(data_dir, attempt == 1).await else {
            bail!("Spotify session unavailable");
        };
        let hits = match client.search_tracks(&query, 10).await {
            Ok(h) => h,
            Err(e) if attempt == 0 && is_unauthorized(&e) => continue,
            Err(e) => return Err(e),
        };
        let Some(uri) = pick_match(track, &hits) else {
            return Ok(None);
        };
        match client.canvas_url(&uri).await {
            Ok(url) => return Ok(url),
            Err(e) if attempt == 0 && is_unauthorized(&e) => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(None)
}

// ---------------------------------------------------------------------------- lookup index

#[derive(Serialize, Deserialize, Clone)]
struct IndexEntry {
    clip: Option<String>,
    at: u64,
}

impl IndexEntry {
    fn fresh(&self, now: u64) -> bool {
        now.saturating_sub(self.at) < if self.clip.is_some() { 30 * DAY } else { 3 * DAY }
    }
}

struct Index {
    path: PathBuf,
    songs: HashMap<String, IndexEntry>,
}

static INDEX: Mutex<Option<Index>> = Mutex::new(None);

fn with_index<R>(data_dir: &Path, f: impl FnOnce(&mut Index) -> R) -> R {
    let mut g = INDEX.lock().unwrap();
    let index = g.get_or_insert_with(|| {
        let path = data_dir.join("spotify_canvas_index.json");
        let songs = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Index { path, songs }
    });
    f(index)
}

/// Finds a Spotify Canvas `.mp4` URL (or local override path) for `track`.
///
/// Returns `None` immediately if the user is not signed in to Spotify (`sp_dc` absent).
pub async fn find(data_dir: &Path, track: &Track) -> Option<String> {
    if let Ok(override_src) = std::env::var("YTM_SPOTIFY_CANVAS") {
        let s = override_src.trim();
        if !s.is_empty() {
            return Some(s.to_owned());
        }
    }
    read_sp_dc(data_dir)?;
    let now = crate::unix_secs();
    if let Some(entry) = with_index(data_dir, |i| i.songs.get(&track.id).filter(|e| e.fresh(now)).cloned()) {
        return entry.clip;
    }
    let found = match lookup_remote(data_dir, track).await {
        Ok(clip) => clip,
        Err(e) => {
            // Do not cache transient network or auth errors as misses.
            log::warn!("spotify canvas for {}: {e:#}", track.id);
            return with_index(data_dir, |i| i.songs.get(&track.id).and_then(|e| e.clip.clone()));
        }
    };
    log::info!("spotify canvas of {}: {}", track.id, if found.is_some() { "found" } else { "none" });
    let snapshot = with_index(data_dir, |i| {
        if found.is_some() || i.songs.get(&track.id).is_none_or(|e| e.clip.is_none()) {
            i.songs.insert(track.id.clone(), IndexEntry { clip: found.clone(), at: now });
        }
        if i.songs.len() > MAX_INDEX_ENTRIES {
            let mut by_age: Vec<(u64, String)> = i.songs.iter().map(|(k, e)| (e.at, k.clone())).collect();
            by_age.sort();
            for (_, k) in by_age.into_iter().take(i.songs.len() - MAX_INDEX_ENTRIES) {
                i.songs.remove(&k);
            }
        }
        serde_json::to_vec(&i.songs).ok().map(|b| (i.path.clone(), b))
    });
    if let Some((path, bytes)) = snapshot {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
    found.or_else(|| with_index(data_dir, |i| i.songs.get(&track.id).and_then(|e| e.clip.clone())))
}

// ---------------------------------------------------------------------------- bounded LRU .mp4 cache

fn cache_filename(url: &str) -> String {
    let hash = Sha256::digest(url.as_bytes());
    let mut hex = String::with_capacity(36);
    for b in &hash[..16] {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex.push_str(".mp4");
    hex
}

fn evict_cache(dir: &Path, max_bytes: u64) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
    let mut total = 0u64;
    for entry in rd.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("mp4") {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let len = meta.len();
        let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        total += len;
        files.push((mtime, len, path));
    }
    if total <= max_bytes {
        return;
    }
    // Oldest accessed/modified first.
    files.sort_by_key(|(mtime, _, _)| *mtime);
    for (_, len, path) in files {
        if total <= max_bytes {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

/// Loads a Spotify Canvas `.mp4` from disk cache, downloading and caching it (<= 50 MB LRU)
/// on a miss. Also accepts a local file path for the `YTM_SPOTIFY_CANVAS` dev hook.
pub async fn load_mp4(http: &reqwest::Client, data_dir: &Path, source: &str) -> anyhow::Result<Vec<u8>> {
    if !source.starts_with("http://") && !source.starts_with("https://") {
        let bytes = std::fs::read(source).with_context(|| format!("reading local canvas {source}"))?;
        ensure!(!bytes.is_empty() && bytes.len() <= MAX_CLIP_BYTES, "local canvas size out of bounds");
        return Ok(bytes);
    }
    let dir = data_dir.join(CACHE_DIR);
    let path = dir.join(cache_filename(source));
    if let Ok(bytes) = std::fs::read(&path)
        && !bytes.is_empty()
    {
        if let Ok(file) = std::fs::OpenOptions::new().write(true).open(&path) {
            let _ = file.set_modified(SystemTime::now());
        }
        return Ok(bytes);
    }
    let resp = http.get(source).header("User-Agent", UA).timeout(Duration::from_secs(30)).send().await?.error_for_status()?;
    if let Some(len) = resp.content_length() {
        ensure!(len <= MAX_CLIP_BYTES as u64, "canvas clip too large ({len} bytes)");
    }
    let bytes = resp.bytes().await?.to_vec();
    ensure!(!bytes.is_empty() && bytes.len() <= MAX_CLIP_BYTES, "canvas clip size out of bounds");
    if std::fs::create_dir_all(&dir).is_ok() {
        static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = path.with_extension(format!("tmp.{}.{seq}", std::process::id()));
        if std::fs::write(&tmp, &bytes).is_ok() {
            if std::fs::rename(&tmp, &path).is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
            evict_cache(&dir, MAX_CACHE_BYTES);
        }
    }
    log::info!("spotify canvas: downloaded {} KB", bytes.len() / 1024);
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Link;

    fn pb_string(field: u64, s: &str, out: &mut Vec<u8>) {
        encode_varint((field << 3) | 2, out);
        encode_varint(s.len() as u64, out);
        out.extend_from_slice(s.as_bytes());
    }

    fn pb_varint(field: u64, v: u64, out: &mut Vec<u8>) {
        encode_varint(field << 3, out);
        encode_varint(v, out);
    }

    #[test]
    fn canvaz_request_encodes_expected_protobuf_wire_bytes() {
        let uri = "spotify:track:4cOdK2wGLETKBW3PvgPWqT";
        let req = encode_canvaz_request(uri);
        // Outer field 1 (len 38) -> inner field 1 (len 36) -> utf8 bytes
        assert_eq!(req[0], 0x0a);
        assert_eq!(req[1] as usize, uri.len() + 2);
        assert_eq!(req[2], 0x0a);
        assert_eq!(req[3] as usize, uri.len());
        assert_eq!(&req[4..], uri.as_bytes());
    }

    #[test]
    fn canvaz_response_decodes_matching_video_and_skips_unknown_fields() {
        let mut image_item = Vec::new();
        pb_string(1, "img-id", &mut image_item);
        pb_string(2, "https://canvaz.scdn.co/img.jpg", &mut image_item);
        pb_varint(4, 0, &mut image_item); // IMAGE
        pb_string(5, "spotify:track:wanted", &mut image_item);

        let mut video_item = Vec::new();
        pb_string(1, "vid-id", &mut video_item);
        pb_string(2, "https://canvaz.scdn.co/upload/clip.cnvs.mp4", &mut video_item);
        pb_string(3, "file123", &mut video_item);
        pb_varint(4, 2, &mut video_item); // VIDEO_LOOPING
        pb_string(5, "spotify:track:wanted", &mut video_item);
        // Unknown fixed64 (field 9, wire 1) and fixed32 (field 10, wire 5)
        encode_varint((9 << 3) | 1, &mut video_item);
        video_item.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        encode_varint((10 << 3) | 5, &mut video_item);
        video_item.extend_from_slice(&[1, 2, 3, 4]);

        let mut resp = Vec::new();
        encode_varint((1 << 3) | 2, &mut resp);
        encode_varint(image_item.len() as u64, &mut resp);
        resp.extend_from_slice(&image_item);
        encode_varint((1 << 3) | 2, &mut resp);
        encode_varint(video_item.len() as u64, &mut resp);
        resp.extend_from_slice(&video_item);
        pb_varint(2, 86400, &mut resp); // ttl_in_seconds

        assert_eq!(
            decode_canvaz_response(&resp, "spotify:track:wanted").as_deref(),
            Some("https://canvaz.scdn.co/upload/clip.cnvs.mp4"),
        );
        // Truncated input returns None without panicking.
        assert_eq!(decode_canvaz_response(&resp[..5], "spotify:track:wanted"), None);
    }

    #[test]
    fn track_matching_handles_missing_album_and_ranks_best_hit() {
        let track = Track {
            id: "yt1".into(),
            title: "Blinding Lights".into(),
            artists: vec![Link { name: "The Weeknd".into(), id: None }],
            album: Some(Link { name: "After Hours".into(), id: None }),
            duration: Some(200),
            ..Default::default()
        };
        let hits = vec![
            SearchHit {
                uri: "spotify:track:wrong_artist".into(),
                name: "Blinding Lights".into(),
                artists: vec!["Cover Band".into()],
                album: "After Hours".into(),
                duration_secs: Some(200),
            },
            SearchHit {
                uri: "spotify:track:compilation".into(),
                name: "Blinding Lights".into(),
                artists: vec!["The Weeknd".into()],
                album: "Today's Hits Playlist".into(),
                duration_secs: Some(201),
            },
            SearchHit {
                uri: "spotify:track:exact".into(),
                name: "Blinding Lights".into(),
                artists: vec!["The Weeknd".into()],
                album: "After Hours (Deluxe)".into(),
                duration_secs: Some(200),
            },
        ];
        assert_eq!(pick_match(&track, &hits).as_deref(), Some("spotify:track:exact"));

        // Missing album still matches by title + artist + duration.
        let single = Track { album: None, ..track };
        assert_eq!(pick_match(&single, &hits[..2]).as_deref(), Some("spotify:track:compilation"));
    }

    #[test]
    fn lru_cache_evicts_oldest_mp4_files_past_cap() {
        let dir = std::env::temp_dir().join(format!("ytm-spotify-canvas-lru-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let now = SystemTime::now();
        for (name, age_secs) in [("old.mp4", 300u64), ("mid.mp4", 150), ("new.mp4", 10)] {
            let p = dir.join(name);
            std::fs::write(&p, vec![0u8; 100]).unwrap();
            let f = std::fs::OpenOptions::new().write(true).open(&p).unwrap();
            let _ = f.set_modified(now - Duration::from_secs(age_secs));
        }
        evict_cache(&dir, 200);
        assert!(!dir.join("old.mp4").exists(), "oldest clip should be evicted");
        assert!(dir.join("mid.mp4").exists());
        assert!(dir.join("new.mp4").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Live end-to-end check using the saved Spotify sign-in in the user's vault:
    /// `cargo test -- --ignored spotify_canvas_live --nocapture`
    #[tokio::test]
    #[ignore]
    async fn spotify_canvas_live() {
        let dir = directories::ProjectDirs::from("", "", "ytm-rs").unwrap().data_dir().to_path_buf();
        let http = reqwest::Client::new();
        let songs = [
            ("Blinding Lights", "The Weeknd", Some("After Hours")),
            ("Espresso", "Sabrina Carpenter", Some("Short n' Sweet")),
            ("BIRDS OF A FEATHER", "Billie Eilish", Some("HIT ME HARD AND SOFT")),
            ("Die With A Smile", "Lady Gaga", Some("Die With A Smile")),
            ("Anti-Hero", "Taylor Swift", Some("Midnights")),
        ];
        let mut found = 0;
        for (i, (title, artist, album)) in songs.iter().enumerate() {
            let track = Track {
                id: format!("live_sp_{i}"),
                title: (*title).into(),
                artists: vec![Link { name: (*artist).into(), id: None }],
                album: album.map(|a| Link { name: a.into(), id: None }),
                ..Default::default()
            };
            let url = lookup_remote(&dir, &track).await.unwrap();
            println!("{title:22} {artist:18} -> {url:?}");
            if let Some(u) = url {
                found += 1;
                if found == 1 {
                    let bytes = load_mp4(&http, &dir, &u).await.unwrap();
                    println!("downloaded {} KB from {u}", bytes.len() / 1024);
                    assert!(bytes.len() > 10_000);
                    let mut player = crate::video::Loop::start(
                        crate::video::LoopSource::SpotifyMp4 { source: u.clone(), data_dir: dir.clone() },
                        http.clone(),
                        400,
                    );
                    let mut decoded = 0;
                    let mut t = 0.0;
                    for _ in 0..80 {
                        assert!(!player.failed(), "video::Loop failed to decode real Spotify Canvas MP4");
                        if let Some(frame) = player.take_due(t, true) {
                            if decoded == 0 {
                                println!("decoded first frame: {}x{} @ {:.3}s", frame.image.size[0], frame.image.size[1], frame.pts);
                            }
                            decoded += 1;
                            if decoded >= 5 {
                                break;
                            }
                        }
                        t += 0.04;
                        tokio::time::sleep(Duration::from_millis(25)).await;
                    }
                    assert!(decoded >= 5, "expected >= 5 decoded frames, got {decoded}");
                }
            }
        }
        assert!(found > 0, "expected at least one Spotify Canvas hit");
    }
}
