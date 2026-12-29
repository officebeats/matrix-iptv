# IPTV App Changes Summary

## v4.3.25

- Release pipeline is GitHub-only: the legacy npm publish job was removed, so a release needs just the version tag and no registry secrets.

## Unreleased (search)

- Typeahead jump: typing letters moves the selection to the best match (exact > prefix > substring > multi-word) instead of filtering. Reserved navigation keys never start it; a keystroke that matches nothing is dropped; the buffer clears after ~1s idle or Esc. The header shows the live buffer with its scope.
- `/` is now a debounced scoped filter (120ms): Categories filters categories while previewing matching streams from the whole library; F3 searches loaded titles globally. Empty states tell you which scope you're in and where to look next.
- Search no longer resets your cursor on every background load — selection resets only when the query itself changes. Query result lists stay capped at 1000 with the pane title showing position; base lists remain fully navigable.
- Series "ALL" loads the full series catalog and rebuilds per-category indices; All-Series HTTP errors surface instead of parsing as empty.

## Unreleased (TUI animation and input)

- The animated border redraws on an idle timer instead of waiting for terminal input.
- Home has a first-class `+ add playlist` row (Enter or `n`); the footer already listed `n add`.
- First-time setup accepts pasted credentials; `t` and `T` remain literal password characters, and `Ctrl+T` toggles password visibility. Account login fields also accept paste.
- The add-playlist form has an explicit Xtream vs M3U choice; M3U hides username/password and uses the full playlist URL.

## Unreleased (mpv reliability)

- Playback recovers when the app is started without display variables (su/ssh/root shells): the desktop compositor socket is found across all login sessions with an X11 fallback, and video outputs are retried per OS before any error is shown.
- Error messages now report the actual failure cause; the startup log resets per attempt so a previous run's error can no longer misclassify a retry, and capability-dump lines are ignored during classification.

## v4.3.20

- The focused live channel’s program information refreshes at the program boundary or after one minute; missing data and network errors get short retry delays instead of being cached for the session. Health checks never run during playback.
- Recently opened movie categories reopen instantly for up to five minutes. Focused movie and search details are reused for up to two minutes, then refreshed; opening a series fetches its current episode list without scanning the library.

- Foreground loads show the current stage and elapsed time, plus a progress bar when the app knows how much work is left. Movie category loads can be canceled with Esc, and a failed load leaves the category list ready to retry.
- Movie catalogs take less CPU to organize: each load processes titles once and reuses compiled title patterns.

## Date: 2026-12-26 (v4.3.19)

- Playback uses the same mpv status for the loading screen and footer. Startup retries no longer show a failure before they finish, playback continues after the loading screen closes, and quitting the app closes mpv.
- GitHub Releases publish the Linux, macOS, and Windows binaries together. npm publishing is optional and does not delay GitHub downloads.

---

## Date: 2026-12-26 (v4.3.18)

### Changes Implemented

#### 1. Self-Healing MPV Playback Supervisor
- Playback is now supervised at runtime: startup failures are classified (video-output/display, HTTP 404/403, process exit) and retried automatically — per-OS video-output ladder (Linux: gpu-next → gpu/opengl → x11 → wayland; macOS: gpu-next; Windows: gpu-next → direct3d), one alternate container extension (.m3u8 ↔ .ts), then a classified diagnosis instead of "Player exited unexpectedly".
- Linux display auto-discovery: when WAYLAND_DISPLAY/DISPLAY are missing (su/ssh sessions), the compositor socket under XDG_RUNTIME_DIR is found and passed to mpv.
- Windows gets the same JSON-IPC real-time player state via named pipe (was process-liveness only).
- Fixed extension extraction (`rsplit().next_back()` returned the leftmost segment), which had silently disabled format fallback since it was written.
- Old mpv versions (< 0.37) now degrade gracefully (interpolation/display-resample flags dropped) instead of risking unknown-option exits; missing mpv falls back to VLC when present.
- Supervisor is generation-guarded: retries from a previous play/stop can never touch current playback.

#### 2. Ambient Animation
- Event-driven rendering now includes a 10fps ambient tick so the wall-clock matrix border, LIVE blink, and clocks animate without mouse/keyboard input (input still wakes instantly; loading/rain keep ~30fps).

---

## Date: 2026-12-26 (v4.3.17)

### Changes Implemented

#### 1. Navigation Reliability (three long-standing bugs fixed)
- Arrow/vim navigation could appear dead in the Live list: `update_search()` reset the selection to row 0 on every call (including background ingestion). Selection now resets only when the query changes.
- PageDown/PageUp and Ctrl+D/U half-page jumps moved exactly 1 row because pane areas were only ever set in tests. Panes now record their real areas during rendering.
- Selection desync after Esc/reload (widget state `None`) reset every keypress to row 0. Navigation now derives position from the authoritative index.

#### 2. Event-Driven Rendering & Table Polish
- The main loop now redraws only when state changes (input, async results, player state, animation ticks). A static screen costs ~0% CPU instead of redrawing at 30-60fps.
- Stream/VOD/Series/Search panes gained thin scrollbars and numeric position readouts (`streams · 34 / 28,741`).
- Removed the 1000-item cap on base lists — the full catalog is navigable.
- Per-row render cost cut: borrowed parse metadata, single score lookup per row, char-boundary-safe title truncation (byte slicing could panic on international titles).

#### 3. Real-Time MPV Status
- New mpv JSON-IPC monitor drives a live `PlaybackState` (Launching / Loading / Buffering / Playing / Paused / Ended / Error) shown as a footer chip. "Playing" is no longer inferred from process liveness after 2s.
- mpv version is parsed at startup with a verified minimum (0.37); per-play unique IPC socket; conflicting flags removed (`keep-open`, duplicate `video-sync`/UA); log file moved to the temp dir.

#### 4. Provider-Friendly Request Behavior
- EPG prefetch reduced from up to 40 requests per scroll stop to one focused, cached request per settled selection.
- Stream health probes no longer run while mpv is playing, are cached per stream, and send a browser User-Agent (some providers reset UA-less connections, faking 5000ms latency).
- Category scan concurrency reduced 8 -> 4; stale VOD/Series info responses can no longer overwrite the current selection.

#### 5. Build
- openssl updated (0.10.83 / openssl-sys 0.9.119) so the project builds against OpenSSL 4.

---

## Date: 2026-08-24 (v4.3.16)

### Changes Implemented

#### ✅ 1. Zero-Latency Navigation & Event Draining
- Eliminated keyboard scrolling latency and overshoot when holding down navigation keys (Up/Down/j/k).
- Replaced blocking render sleep with non-blocking event queue batch draining (up to 64 events per frame).
- Guaranteed instantaneous stop on key release with sub-millisecond responsiveness.

#### ✅ 2. Modern Structured CLI Table Views
- Upgraded Live TV, Movies (VOD), TV Series, and Search views to high-density structured tables with clean column alignment (`#`, `QUAL`, `TITLE/NAME`, `YEAR/STATUS/EPG`, `RATING`).
- Added dedicated `QUAL` column with color-coded badges (`[4K]` magenta, `[FHD]` gold, `[HD]` cyan, `[SD]` white).
- Displays 34+ channels above the fold with zero wasted horizontal gutter.

#### ✅ 3. Stream Health, Latency & EPG Progress Metadata
- Integrated Direct Connect stream health and latency indicators (`▰▰▰ Ultra Fast <100ms`).
- Added video resolution, frame rate profile (`60fps Fluid Sports`), audio profile (`Dolby 5.1/Stereo`), and live EPG progress bars (`[████████░░░░] 65%`).

#### ✅ 4. Dead-Simple Category & Country Isolation Filter
- Added one-touch country isolate hotkey `[o]`: instantly hides all international categories and leaves only matching country channels active.
- Added bulk show all (`[c]`), bulk toggle matching (`[a]`), and instant library switching (`[tab]` / `[1-3]`).
- Displays active search query and visible/hidden category count (`Showing 24/142 · 118 Hidden`).

#### ✅ 5. Strict USA / 'Merica Mode by Default & Parser Fixes
- Enabled USA/'merica mode by default across fresh configs.
- Expanded foreign country and region blocklist covering 60+ countries across Canada, Latin America, Europe, Asia, and MENA.
- Fixed word-boundary matching for `USA` to prevent false matches on words like `ULUSAL`.
- Fixed prefix stripping bug where `AM | ESPN` or `US: ESPN` was over-sanitized into blank channel names.
- Incremented cache version (`CACHE_VERSION = 2`) to automatically purge stale unfiltered cache files.

---
## Date: 2026-03-22 (v4.0.19)

### Changes Implemented

#### ✅ 1. Fixed MPV Crash on macOS (Critical Fix)

- Removed `--geometry` option that caused MPV crashes when combined with other options
- Removed `--demuxer-lavf-o=analyzeduration,probesize,fflags` that caused aggressive probing crashes
- Removed `--gpu-api=opengl` on macOS (not supported in all Homebrew builds)
- Changed `--force-window` to `--force-window=immediate` for safer audio stream handling
- MPV now stable on both macOS and Windows

#### ✅ 2. Self-Healing Playback System

- Added automatic format fallback (ts → m3u8 → mp4)
- Added VLC auto-fallback when MPV fails
- Added error diagnostics with user-friendly hints
- Added IPC-based error monitoring for real-time playback detection

#### ✅ 3. New Testing Infrastructure

- Added `test-matrix-iptv` command for easy testing from anywhere
- Added playback diagnostic tool (`cargo run --bin test_playback`)
- Added `test-playback` binary for CI/CD testing

---

## Date: 2026-01-18 (v3.3.1)

### Changes Implemented

#### ✅ 1. Restored Detailed Help Guides

- Re-implemented the technical and instructional depth for "The TUI Edge", "Playlist Acquisition", and "IPTV Protocol".
- Guides now feature rich formatting and specific advice (Marketplaces, Providers, Technical Specs).

#### ✅ 2. UI/UX Refinement

- Moved version identifier to the bottom-left of the footer for better visibility during testing.
- Updated Home Screen labels to be more descriptive ("The TUI Edge", "Understanding the Protocol").
- Fixed the "Gray Icon" issue caused by leftover sports league fallbacks.
- Simplified Category view to use a clean folder icon system.

#### ✅ 3. Improved MPV Isolation

- Detached MPV from terminal input/output to prevent keyboard shortcut conflicts.
- On Windows, MPV now runs in a detached process to ensure CLI focus remains on the app.

#### ✅ 4. Infrastructure & Test Sync

- Updated global `test-matrix-iptv` command and PowerShell profile to point to the current (OneDrive) workspace.
- Fixed a version mismatch where tests were running older cached binaries.
- Established a new `update_and_test` workflow to ensure builds are synced to the Node wrapper's `bin/` directory.

---

## Date: 2025-12-27 (v3.0.8)

### Changes Implemented

#### ✅ 1. Fixed Critical Out-of-Bounds Panic

**Issue:** Application crashed with `index outside of buffer` error on Mac/Windows when the terminal window was small (e.g., 80 columns).
**Files Modified:**

- `src/matrix_rain.rs`
- `src/ui/loading.rs`
- `src/ui/groups.rs`

**Changes:**

- Updated Matrix logo width to correct value (103).
- Added defensive bounds checking and clipping to all manual coordinate drawing.
- Clamped popup heights to terminal height.
- Implemented `intersection` clipping for large UI elements.

**Rationale:** Ensures application stability across all terminal sizes and operating systems.

---

## Date: 2025-12-21

### Changes Implemented

#### ✅ 1. Renamed "ARCHIVE_DATA" to "MOVIE_DATA"

**Files Modified:**

- `src/ui.rs`

**Changes:**

- **Line 167-169**: Changed header tab from `ARCHIVE_ACCESS` to `MOVIE_ACCESS`
- **Line 799-801**: Changed VOD streams pane title from `ARCHIVE_DATA` to `MOVIE_DATA`

**Rationale:** Better reflects the content type (movies/VOD) instead of generic "archive" terminology.

---

#### ✅ 2. Added "All Movies" Category for VOD

**Files Modified:**

- `src/main.rs`

**Changes:**

- **Line 237-253**: Injected "All Movies" category at index 0 of VOD categories list
  - Category ID: "ALL"
  - Category Name: "All Movies"
  - Similar to how "All Channels" works for live TV

**Rationale:** Allows users to browse all VOD content across all categories without having to select individual categories.

---

#### ✅ 3. Implemented "All Movies" Stream Loading

**Files Modified:**

- `src/main.rs`

**Changes:**

- **Line 1362-1403**: Modified VOD stream loading logic to handle "ALL" category
  - When "ALL" category is selected, calls `client.get_vod_streams_all().await`
  - Otherwise, calls `client.get_vod_streams(&cat_id).await` for specific category
  - Properly formatted with consistent indentation and error handling

**Code Structure:**

```rust
tokio::spawn(async move {
    // Handle "All Movies" category
    if cat_id == "ALL" {
        match client.get_vod_streams_all().await {
            Ok(streams) => { /* Load all streams */ }
            Err(e) => { /* Handle error */ }
        }
    } else {
        match client.get_vod_streams(&cat_id).await {
            Ok(streams) => { /* Load category streams */ }
            Err(e) => { /* Handle error */ }
        }
    }
});
```

---

### Performance Considerations

**Existing Optimizations:**

- Windowed rendering is already implemented in `src/ui.rs` (lines 608-702)
- Only visible items are parsed and rendered, not the entire list
- This should provide good scrolling performance even with large datasets

**Potential Performance Issues:**

1. Network latency when loading large "All Movies" list
2. Parsing overhead in `parse_movie()` and `parse_stream()` functions
3. The windowed rendering uses a half-window buffer which should be optimal

**Recommendation:**

- Monitor performance with real-world data
- If issues persist, consider:
  - Caching parsed results
  - Implementing lazy loading/pagination
  - Optimizing the parsing functions

---

### Testing

**Status:** ✅ App compiles and runs successfully

**Test Command:**

```bash
cargo run --bin matrix-iptv
```

**Expected Behavior:**

1. Navigate to VOD section (press 'v' from live channels)
2. "All Movies" should appear as the first category
3. Selecting "All Movies" should load all VOD streams across all categories
4. Header should show "MOVIE_ACCESS" instead of "ARCHIVE_ACCESS"
5. Stream list should show "MOVIE_DATA" instead of "ARCHIVE_DATA"

---

### Files Created During Implementation

- `fix_vod.py` - Python script used to fix malformed code
- `fix_main.ps1` - PowerShell script (not used in final solution)
- `update_vod.ps1` - PowerShell script (not used in final solution)
- `vod_all_movies.patch` - Patch file (reference only)

**Note:** These helper files can be deleted after verification.

---

### Next Steps

1. ✅ Test with actual IPTV playlist to verify "All Movies" functionality
2. Monitor scrolling performance with large datasets
3. Consider adding loading indicators for "All Movies" (can take longer)
4. Optional: Add a count indicator showing total movies in "All Movies" category
