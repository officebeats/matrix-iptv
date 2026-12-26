#![allow(dead_code)]
use crate::config::PlayerEngine;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;

#[cfg(not(target_arch = "wasm32"))]
use std::process::{Child, Command, Stdio};

#[cfg(not(target_arch = "wasm32"))]
use tokio::time::{sleep, Duration};

#[cfg(not(target_arch = "wasm32"))]
#[cfg(not(target_arch = "wasm32"))]
#[cfg(target_arch = "wasm32")]
use web_sys::window;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum StreamFormat {
    Ts,
    M3u8,
    Mp4,
    Json,
}

impl StreamFormat {
    pub fn extension(&self) -> &str {
        match self {
            Self::Ts => "ts",
            Self::M3u8 => "m3u8",
            Self::Mp4 => "mp4",
            Self::Json => "json",
        }
    }
}

/// Extract the most useful line from the mpv log, with a human diagnosis
/// for the common display/GPU startup failure (mpv exits before the stream
/// is even fetched, which used to surface as "Player exited unexpectedly").
#[cfg(not(target_arch = "wasm32"))]
pub fn mpv_log_error() -> Option<String> {
    let tmp_log = std::env::temp_dir().join("matrix-iptv-mpv.log");
    let logs = [
        tmp_log.to_string_lossy().to_string(),
        "mpv_playback.log".to_string(),
        "vlc_playback.log".to_string(),
    ];
    for log_file in &logs {
        if let Ok(content) = std::fs::read_to_string(log_file) {
            // Scan the whole file (fatal startup errors sit at the top,
            // far above the last-15-lines window this used to check).
            for line in content.lines().rev() {
                let lower = line.to_lowercase();
                if lower.contains("initializing the vo window")
                    || lower.contains("suitable gpu context")
                    || lower.contains("could not open display")
                    || lower.contains("wayland")
                        && (lower.contains("error") || lower.contains("failed"))
                {
                    return Some(
                        "mpv could not open a video window (no display/GPU context). \
                         Start the app from your normal desktop terminal — not via \
                         su/ssh sessions that lack WAYLAND_DISPLAY/DISPLAY."
                            .to_string(),
                    );
                }
                if lower.contains("404") && lower.contains("http") {
                    return Some("Stream not found (HTTP 404) — provider rejected this channel/format.".into());
                }
                if lower.contains("403") && lower.contains("http") {
                    return Some("Provider refused the stream (HTTP 403) — account limit or blocked client.".into());
                }
                if lower.contains("error") || lower.contains("failed") || lower.contains("fatal") {
                    let cleaned = line.split("]: ").last().unwrap_or(line);
                    return Some(cleaned.to_string());
                }
            }
        }
    }
    None
}

/// Real-time playback state, driven by mpv IPC events (not process liveness).
#[derive(Clone, Debug, PartialEq, Default)]
pub enum PlaybackState {
    #[default]
    Idle,
    Launching,
    Loading,
    Buffering,
    Playing,
    Paused,
    Ended,
    Error(String),
}

impl PlaybackState {
    pub fn label(&self) -> String {
        match self {
            PlaybackState::Idle => "idle".to_string(),
            PlaybackState::Launching => "launching".to_string(),
            PlaybackState::Loading => "loading".to_string(),
            PlaybackState::Buffering => "buffering".to_string(),
            PlaybackState::Playing => "playing".to_string(),
            PlaybackState::Paused => "paused".to_string(),
            PlaybackState::Ended => "ended".to_string(),
            PlaybackState::Error(e) => format!("error: {}", e),
        }
    }
    pub fn is_active(&self) -> bool {
        !matches!(self, PlaybackState::Idle | PlaybackState::Ended)
    }
}

#[derive(Clone)]
pub struct Player {
    #[cfg(not(target_arch = "wasm32"))]
    process: Arc<Mutex<Option<Child>>>,
    #[cfg(not(target_arch = "wasm32"))]
    ipc_path: Arc<Mutex<Option<PathBuf>>>,
    #[cfg(not(target_arch = "wasm32"))]
    last_error: Arc<Mutex<Option<String>>>,
    #[cfg(not(target_arch = "wasm32"))]
    state: Arc<Mutex<PlaybackState>>,
    #[cfg(not(target_arch = "wasm32"))]
    media_title: Arc<Mutex<Option<String>>>,
    #[cfg(not(target_arch = "wasm32"))]
    ipc_task: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    /// Bumped on every play/stop; a stale supervisor from a previous
    /// play() can never touch the current playback.
    #[cfg(not(target_arch = "wasm32"))]
    generation: Arc<Mutex<u64>>,
    #[cfg(not(target_arch = "wasm32"))]
    supervisor: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlaybackError {
    pub error_type: PlaybackErrorType,
    pub message: String,
    pub hint: Option<String>,
    pub recoverable: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum PlaybackErrorType {
    MpvNotFound,
    StreamUnreachable,
    InvalidFormat,
    NetworkTimeout,
    AuthExpired,
    ProviderBlocked,
    Unknown,
}

impl PlaybackError {
    pub fn new(error_type: PlaybackErrorType, message: String) -> Self {
        let (hint, recoverable) = match &error_type {
            PlaybackErrorType::MpvNotFound => (
                Some("Please install MPV: winget install mpv (Windows), brew install mpv (Mac), or sudo apt install mpv (Linux)".to_string()),
                false
            ),
            PlaybackErrorType::StreamUnreachable => (
                Some("Try a different stream format or check your internet connection. The stream may be offline.".to_string()),
                true
            ),
            PlaybackErrorType::InvalidFormat => (
                Some("Trying different stream format (m3u8/ts/mp4)...".to_string()),
                true
            ),
            PlaybackErrorType::NetworkTimeout => (
                Some("Network timeout. Trying with increased buffer settings...".to_string()),
                true
            ),
            PlaybackErrorType::AuthExpired => (
                Some("Your IPTV subscription may have expired. Please check your account.".to_string()),
                false
            ),
            PlaybackErrorType::ProviderBlocked => (
                Some("Provider may be blocking the connection. Try enabling VPN or contact your provider.".to_string()),
                true
            ),
            PlaybackErrorType::Unknown => (None, true),
        };

        Self {
            error_type,
            message,
            hint,
            recoverable,
        }
    }
}

impl Default for Player {
    fn default() -> Self {
        Self::new()
    }
}

impl Player {
    pub fn new() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        {
            Self {
                process: Arc::new(Mutex::new(None)),
                ipc_path: Arc::new(Mutex::new(None)),
                last_error: Arc::new(Mutex::new(None)),
                state: Arc::new(Mutex::new(PlaybackState::Idle)),
                media_title: Arc::new(Mutex::new(None)),
                ipc_task: Arc::new(Mutex::new(None)),
                generation: Arc::new(Mutex::new(0)),
                supervisor: Arc::new(Mutex::new(None)),
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            Self {}
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn playback_state(&self) -> PlaybackState {
        self.state
            .lock()
            .map(|g| g.clone())
            .unwrap_or(PlaybackState::Idle)
    }

    #[cfg(target_arch = "wasm32")]
    pub fn playback_state(&self) -> PlaybackState {
        PlaybackState::Idle
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn set_state(&self, s: PlaybackState) {
        if let Ok(mut g) = self.state.lock() {
            *g = s;
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn media_title(&self) -> Option<String> {
        self.media_title.lock().ok().and_then(|g| g.clone())
    }

    /// Parse `mpv --version`; returns (major, minor, patch) if detectable.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn mpv_version() -> Option<(u32, u32, u32)> {
        let path = crate::setup::get_mpv_path()?;
        let out = Command::new(&path).arg("--version").output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let first = text.lines().next()?;
        // "mpv v0.42.0 Copyright ..." / "mpv 0.42.0 ..."
        let tok = first.split_whitespace().nth(1)?;
        let ver = tok.trim_start_matches('v');
        let mut parts = ver.split('.');
        Some((
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
            parts.next().and_then(|p| p.parse().ok()).unwrap_or(0),
        ))
    }

    /// Minimum mpv this build's flag set is verified against.
    pub const MIN_MPV: (u32, u32, u32) = (0, 37, 0);

    #[cfg(not(target_arch = "wasm32"))]
    pub fn mpv_meets_minimum() -> bool {
        Self::mpv_version()
            .map(|v| v >= Self::MIN_MPV)
            .unwrap_or(false)
    }

    /// Start the mpv JSON-IPC monitor: observes pause / paused-for-cache /
    /// core-idle / eof-reached and file lifecycle events, keeping
    /// `playback_state()` truthful in real time.
    #[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
    fn start_ipc_monitor(&self, path: PathBuf) {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        use tokio::net::UnixStream;

        let state = self.state.clone();
        let title = self.media_title.clone();
        let handle = tokio::spawn(async move {
            // mpv creates the socket shortly after spawn; retry briefly.
            let mut stream = None;
            for _ in 0..50 {
                if let Ok(s) = UnixStream::connect(&path).await {
                    stream = Some(s);
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            let Some(stream) = stream else {
                if let Ok(mut g) = state.lock() {
                    if matches!(*g, PlaybackState::Launching | PlaybackState::Loading) {
                        *g = PlaybackState::Error("mpv IPC unavailable".into());
                    }
                }
                return;
            };
            let (read_half, mut write_half) = stream.into_split();
            for (id, prop) in [
                (1, "pause"),
                (2, "paused-for-cache"),
                (3, "core-idle"),
                (4, "eof-reached"),
                (5, "media-title"),
            ] {
                let cmd = format!(
                    "{{\"command\":[\"observe_property\",{},\"{}\"]}}\n",
                    id, prop
                );
                if write_half.write_all(cmd.as_bytes()).await.is_err() {
                    return;
                }
            }
            let mut lines = BufReader::new(read_half).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else {
                    continue;
                };
                let set = |s: PlaybackState| {
                    if let Ok(mut g) = state.lock() {
                        *g = s;
                    }
                };
                match v.get("event").and_then(|e| e.as_str()) {
                    Some("file-loaded") => set(PlaybackState::Loading),
                    Some("playback-restart") => set(PlaybackState::Playing),
                    Some("end-file") => {
                        match v.get("reason").and_then(|r| r.as_str()) {
                            Some("error") => set(PlaybackState::Error(
                                v.get("file_error")
                                    .and_then(|e| e.as_str())
                                    .unwrap_or("playback error")
                                    .to_string(),
                            )),
                            Some("quit") => set(PlaybackState::Idle),
                            _ => set(PlaybackState::Ended),
                        }
                    }
                    Some("property-change") => {
                        let name = v.get("name").and_then(|n| n.as_str()).unwrap_or("");
                        let data = &v["data"];
                        match name {
                            "pause" if data.as_bool() == Some(true) => set(PlaybackState::Paused),
                            "pause" if data.as_bool() == Some(false) => set(PlaybackState::Playing),
                            "paused-for-cache" if data.as_bool() == Some(true) => {
                                set(PlaybackState::Buffering)
                            }
                            "paused-for-cache" if data.as_bool() == Some(false) => {
                                set(PlaybackState::Playing)
                            }
                            "core-idle" if data.as_bool() == Some(true) => {
                                let cur = state
                                    .lock()
                                    .map(|g| g.clone())
                                    .unwrap_or(PlaybackState::Idle);
                                if matches!(cur, PlaybackState::Launching) {
                                    set(PlaybackState::Loading);
                                }
                            }
                            "eof-reached" if data.as_bool() == Some(true) => {
                                set(PlaybackState::Ended)
                            }
                            "media-title" => {
                                if let Some(t) = data.as_str() {
                                    if let Ok(mut g) = title.lock() {
                                        *g = Some(t.to_string());
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
            // Socket closed: mpv exited on its own. If it died while still
            // launching/loading, surface the log reason instead of a
            // generic Ended (e.g. no-display VO failures).
            if let Ok(mut g) = state.lock() {
                if matches!(*g, PlaybackState::Launching | PlaybackState::Loading) {
                    *g = PlaybackState::Error(
                        mpv_log_error().unwrap_or_else(|| "mpv exited during startup".into()),
                    );
                } else if g.is_active() {
                    *g = PlaybackState::Ended;
                }
            }
        });
        if let Ok(mut g) = self.ipc_task.lock() {
            if let Some(old) = g.replace(handle) {
                old.abort();
            }
        }
    }

    /// Windows: same mpv JSON-IPC protocol over a named pipe.
    #[cfg(all(not(target_arch = "wasm32"), target_os = "windows"))]
    fn start_ipc_monitor(&self, path: PathBuf) {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        use tokio::net::windows::named_pipe::ClientOptions;

        let state = self.state.clone();
        let title = self.media_title.clone();
        let pipe = path.to_string_lossy().to_string();
        let handle = tokio::spawn(async move {
            let mut stream = None;
            for _ in 0..50 {
                if let Ok(s) = ClientOptions::new().open(&pipe) {
                    stream = Some(s);
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            let Some(stream) = stream else {
                if let Ok(mut g) = state.lock() {
                    if matches!(*g, PlaybackState::Launching | PlaybackState::Loading) {
                        *g = PlaybackState::Error("mpv IPC unavailable".into());
                    }
                }
                return;
            };
            let (read_half, mut write_half) = tokio::io::split(stream);
            for (id, prop) in [
                (1, "pause"),
                (2, "paused-for-cache"),
                (3, "core-idle"),
                (4, "eof-reached"),
                (5, "media-title"),
            ] {
                let cmd = format!(
                    "{{\"command\":[\"observe_property\",{},\"{}\"]}}\n",
                    id, prop
                );
                if write_half.write_all(cmd.as_bytes()).await.is_err() {
                    return;
                }
            }
            let mut lines = BufReader::new(read_half).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else {
                    continue;
                };
                let set = |s: PlaybackState| {
                    if let Ok(mut g) = state.lock() {
                        *g = s;
                    }
                };
                match v.get("event").and_then(|e| e.as_str()) {
                    Some("file-loaded") => set(PlaybackState::Loading),
                    Some("playback-restart") => set(PlaybackState::Playing),
                    Some("end-file") => match v.get("reason").and_then(|r| r.as_str()) {
                        Some("error") => set(PlaybackState::Error(
                            v.get("file_error")
                                .and_then(|e| e.as_str())
                                .unwrap_or("playback error")
                                .to_string(),
                        )),
                        Some("quit") => set(PlaybackState::Idle),
                        _ => set(PlaybackState::Ended),
                    },
                    Some("property-change") => {
                        let name = v.get("name").and_then(|n| n.as_str()).unwrap_or("");
                        let data = &v["data"];
                        match name {
                            "pause" if data.as_bool() == Some(true) => set(PlaybackState::Paused),
                            "pause" if data.as_bool() == Some(false) => set(PlaybackState::Playing),
                            "paused-for-cache" if data.as_bool() == Some(true) => {
                                set(PlaybackState::Buffering)
                            }
                            "paused-for-cache" if data.as_bool() == Some(false) => {
                                set(PlaybackState::Playing)
                            }
                            "eof-reached" if data.as_bool() == Some(true) => {
                                set(PlaybackState::Ended)
                            }
                            "media-title" => {
                                if let Some(t) = data.as_str() {
                                    if let Ok(mut g) = title.lock() {
                                        *g = Some(t.to_string());
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
            if let Ok(mut g) = state.lock() {
                if matches!(*g, PlaybackState::Launching | PlaybackState::Loading) {
                    *g = PlaybackState::Error(
                        mpv_log_error().unwrap_or_else(|| "mpv exited during startup".into()),
                    );
                } else if g.is_active() {
                    *g = PlaybackState::Ended;
                }
            }
        });
        if let Ok(mut g) = self.ipc_task.lock() {
            if let Some(old) = g.replace(handle) {
                old.abort();
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_last_error(&self, error: Option<String>) {
        if let Ok(mut guard) = self.last_error.lock() {
            *guard = error;
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn get_last_error(&self) -> Option<String> {
        self.last_error.lock().ok().and_then(|g| g.clone())
    }

    #[cfg(target_arch = "wasm32")]
    pub fn get_last_error(&self) -> Option<String> {
        None
    }

    /// Start the selected player engine with automatic retry and fallback
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn play(
        &self,
        url: &str,
        engine: PlayerEngine,
        use_default_mpv: bool,
        smooth_motion: bool,
    ) -> Result<(), anyhow::Error> {
        self.stop();

        match engine {
            PlayerEngine::Mpv => {
                match self.start_supervised(url, use_default_mpv, smooth_motion) {
                    Ok(_) => Ok(()),
                    Err(e) => {
                        // mpv missing/broken at spawn: fall back to VLC
                        // when available instead of failing outright.
                        if crate::setup::get_vlc_path().is_some() {
                            self.play_vlc(url, smooth_motion)
                        } else {
                            Err(e)
                        }
                    }
                }
            }
            PlayerEngine::Vlc => self.play_vlc(url, smooth_motion),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn generation(&self) -> u64 {
        self.generation.lock().map(|g| *g).unwrap_or(0)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn bump_generation(&self) -> u64 {
        if let Ok(mut g) = self.generation.lock() {
            *g += 1;
            *g
        } else {
            0
        }
    }

    /// Per-OS video-output fallback ladder, tried in order when mpv dies
    /// with a VO/GPU-context failure at startup.
    #[cfg(not(target_arch = "wasm32"))]
    fn vo_ladder() -> Vec<Vec<&'static str>> {
        #[cfg(target_os = "linux")]
        {
            vec![
                vec!["--vo=gpu-next"],
                vec!["--vo=gpu", "--gpu-api=opengl"],
                vec!["--vo=x11"],
                vec!["--vo=wayland"],
            ]
        }
        #[cfg(target_os = "macos")]
        {
            vec![vec!["--vo=gpu-next"], vec!["--vo=gpu"]]
        }
        #[cfg(target_os = "windows")]
        {
            vec![vec!["--vo=gpu-next"], vec!["--vo=direct3d"]]
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            vec![vec!["--vo=gpu-next"]]
        }
    }

    /// Spawn attempt #0 and hand over to the supervisor task, which
    /// classifies any startup failure and retries with the next remedy
    /// (VO ladder, alternate stream extension) without user input.
    #[cfg(not(target_arch = "wasm32"))]
    fn start_supervised(
        &self,
        url: &str,
        use_default_mpv: bool,
        smooth_motion: bool,
    ) -> Result<(), anyhow::Error> {
        let gen = self.bump_generation();
        self.spawn_mpv_attempt(url, use_default_mpv, smooth_motion, &[])?;

        let player = self.clone();
        let url_owned = url.to_string();
        let handle = tokio::spawn(async move {
            player.supervise(gen, url_owned, use_default_mpv, smooth_motion).await;
        });
        if let Ok(mut g) = self.supervisor.lock() {
            if let Some(old) = g.replace(handle) {
                old.abort();
            }
        }
        Ok(())
    }

    /// True when the mpv log shows a video-output/display startup failure.
    #[cfg(not(target_arch = "wasm32"))]
    fn failure_is_vo(fail: &str) -> bool {
        let l = fail.to_lowercase();
        if l.contains("video window") || l.contains("gpu context") || l.contains("no display") {
            return true;
        }
        // The IPC file_error can be terse; check the log markers too.
        if let Ok(content) = std::fs::read_to_string(
            std::env::temp_dir().join("matrix-iptv-mpv.log"),
        ) {
            let c = content.to_lowercase();
            return c.contains("initializing the vo window")
                || c.contains("suitable gpu context");
        }
        false
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn supervise(&self, gen: u64, url: String, use_default_mpv: bool, smooth_motion: bool) {
        use tokio::time::{sleep, Duration, Instant};
        let ladder = Self::vo_ladder();
        let mut vo_idx = 0usize;
        let mut current_url = url;
        let mut tried_alt_format = false;
        let mut current_vo: Vec<String> = Vec::new();

        loop {
            // Startup window: reach a stable state or fail within 12s.
            let deadline = Instant::now() + Duration::from_secs(12);
            let mut failure: Option<String> = None;
            while Instant::now() < deadline {
                if self.generation() != gen {
                    return; // superseded by a newer play()/stop()
                }
                match self.playback_state() {
                    PlaybackState::Playing
                    | PlaybackState::Buffering
                    | PlaybackState::Paused => return, // success; IPC keeps state live
                    PlaybackState::Error(e) => {
                        failure = Some(e);
                        break;
                    }
                    PlaybackState::Ended => {
                        failure = Some(
                            mpv_log_error()
                                .unwrap_or_else(|| "mpv ended during startup".into()),
                        );
                        break;
                    }
                    _ => {}
                }
                if !self.is_running() {
                    failure = Some(
                        mpv_log_error()
                            .unwrap_or_else(|| "mpv exited during startup".into()),
                    );
                    break;
                }
                sleep(Duration::from_millis(250)).await;
            }
            let Some(fail) = failure else {
                return; // still loading after 12s: leave it to mpv/IPC
            };
            if self.generation() != gen {
                return;
            }

            // Remedy 1: video-output ladder on VO/GPU/display failures.
            if Self::failure_is_vo(&fail) && vo_idx < ladder.len() {
                current_vo = ladder[vo_idx].iter().map(|s| s.to_string()).collect();
                vo_idx += 1;
                self.kill_current();
                self.set_state(PlaybackState::Loading);
                match self.spawn_mpv_attempt(&current_url, use_default_mpv, smooth_motion, &current_vo) {
                    Ok(()) => continue,
                    Err(e) => {
                        self.set_state(PlaybackState::Error(e.to_string()));
                        return;
                    }
                }
            }

            // Remedy 2: alternate container extension on HTTP 404
            // (some providers 404 .m3u8 but serve .ts, or vice versa).
            let lower = fail.to_lowercase();
            if (lower.contains("404") || lower.contains("not found")) && !tried_alt_format {
                if let Some(alt) = self.alt_format_url(&current_url) {
                    tried_alt_format = true;
                    current_url = alt;
                    self.kill_current();
                    self.set_state(PlaybackState::Loading);
                    match self.spawn_mpv_attempt(&current_url, use_default_mpv, smooth_motion, &current_vo) {
                        Ok(()) => continue,
                        Err(e) => {
                            self.set_state(PlaybackState::Error(e.to_string()));
                            return;
                        }
                    }
                }
            }

            // No remedy left: keep the classified diagnosis visible.
            self.set_state(PlaybackState::Error(fail));
            return;
        }
    }

    /// Alternate-extension variant of a stream URL (.m3u8 <-> .ts).
    #[cfg(not(target_arch = "wasm32"))]
    fn alt_format_url(&self, url: &str) -> Option<String> {
        let base = self.extract_stream_base_url(url)?;
        if url.contains(".m3u8") {
            Some(format!("{}.ts", base))
        } else if url.contains(".ts") {
            Some(format!("{}.m3u8", base))
        } else {
            None
        }
    }

    /// Extract base URL without extension for format fallback
    #[cfg(not(target_arch = "wasm32"))]
    fn extract_stream_base_url(&self, url: &str) -> Option<String> {
        // NOTE: rsplit().next_back() yields the LEFTMOST segment ("http:"),
        // so this used to never match and format fallback never fired.
        let base = url.rsplit('.').next()?;
        let formats = ["ts", "m3u8", "mp4", "json"];
        if formats.contains(&base) {
            let pos = url.len() - base.len() - 1;
            Some(url[..pos].to_string())
        } else {
            None
        }
    }

    /// Diagnose playback failure and return helpful error message
    pub fn diagnose_playback_failure(&self, error: &str) -> PlaybackError {
        let error_lower = error.to_lowercase();

        if error_lower.contains("mpv not found") || error_lower.contains("cannot find") {
            return PlaybackError::new(PlaybackErrorType::MpvNotFound, error.to_string());
        }

        if error_lower.contains("connection")
            || error_lower.contains("refused")
            || error_lower.contains("unreachable")
        {
            return PlaybackError::new(PlaybackErrorType::StreamUnreachable, error.to_string());
        }

        if error_lower.contains("timeout") || error_lower.contains("timed out") {
            return PlaybackError::new(PlaybackErrorType::NetworkTimeout, error.to_string());
        }

        if error_lower.contains("403")
            || error_lower.contains("forbidden")
            || error_lower.contains("blocked")
        {
            return PlaybackError::new(PlaybackErrorType::ProviderBlocked, error.to_string());
        }

        if error_lower.contains("401")
            || error_lower.contains("unauthorized")
            || error_lower.contains("expired")
        {
            return PlaybackError::new(PlaybackErrorType::AuthExpired, error.to_string());
        }

        if error_lower.contains("format")
            || error_lower.contains("invalid")
            || error_lower.contains("unsupported")
        {
            return PlaybackError::new(PlaybackErrorType::InvalidFormat, error.to_string());
        }

        PlaybackError::new(PlaybackErrorType::Unknown, error.to_string())
    }

    async fn check_stream_health(&self, url: &str) -> Result<(), anyhow::Error> {
        // Build a client that mimics the player's behavior (Chrome UA)
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36")
            .danger_accept_invalid_certs(true)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        // We use a stream request but abort immediately to check connectivity/headers.
        // HEAD often fails on some IPTV servers, so a started GET is safer logic-wise.
        let mut result = client.get(url).send().await;

        // Resilience: Fallback to DoH if DNS fails for the stream health check
        if let Err(ref e) = result {
            if crate::doh::is_dns_error(e) {
                if let Some(resp) = crate::doh::try_doh_fallback(&client, url).await {
                    result = Ok(resp);
                }
            }
        }

        match result {
            Ok(resp) => {
                if resp.status().is_success() || resp.status().is_redirection() {
                    Ok(())
                } else {
                    Err(anyhow::anyhow!(
                        "Stream returned error status: {} (Server might be offline/blocking)",
                        resp.status()
                    ))
                }
            }
            Err(e) => {
                // Provide a user-friendly error description using shared DNS detection
                if crate::doh::is_dns_error(&e) {
                    Err(anyhow::anyhow!("Stream Server Unreachable. The host likely does not exist or is blocked (DNS Error). Details: {}", e))
                } else if e.is_connect() || e.is_timeout() {
                    Err(anyhow::anyhow!(
                        "Stream Connection Failed. Server may be slow or offline. Details: {}",
                        e
                    ))
                } else {
                    Err(anyhow::anyhow!("Stream Check Failed: {}", e))
                }
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn spawn_mpv_attempt(
        &self,
        url: &str,
        use_default_mpv: bool,
        smooth_motion: bool,
        extra_args: &[String],
    ) -> Result<(), anyhow::Error> {
        // Old mpv (< verified minimum): drop interpolation/display-resample
        // flags it may not know instead of risking a startup exit.
        let smooth_motion = smooth_motion && Self::mpv_meets_minimum();
        // Find mpv executable, checking PATH and common installation locations
        let mpv_path = crate::setup::get_mpv_path().ok_or_else(|| {
            let hint = if cfg!(target_os = "macos") {
                "\n\nHint: On macOS with Homebrew:\n\
                 - Apple Silicon: mpv is typically at /opt/homebrew/bin/mpv\n\
                 - Intel Mac: mpv is typically at /usr/local/bin/mpv\n\n\
                 To fix, add Homebrew to your PATH:\n\
                   export PATH=\"/opt/homebrew/bin:$PATH\"\n\
                 (Add this line to ~/.zshrc or ~/.bash_profile)"
            } else {
                ""
            };
            anyhow::anyhow!(
                "mpv not found. Please install mpv and ensure it's in your PATH.{}",
                hint
            )
        })?;

        self.set_state(PlaybackState::Launching);
        // Unique IPC path per play (pid alone collides after a crash leaves
        // a stale socket behind, which makes mpv fail to bind).
        let pipe_name = if cfg!(target_os = "windows") {
            format!("\\\\.\\pipe\\mpv_ipc_{}_{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0))
        } else {
            format!("/tmp/mpv_ipc_{}_{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0))
        };
        #[cfg(not(target_os = "windows"))]
        let _ = std::fs::remove_file(&pipe_name);

        let mut cmd = Command::new(&mpv_path);

        // Add Referrer validation (Common anti-scraping measure)
        if let Some(scheme_end) = url.find("://") {
            let rest = &url[scheme_end + 3..];
            if let Some(path_start) = rest.find('/') {
                let host = &rest[..path_start];
                let base = format!("{}://{}/", &url[..scheme_end], host);
                cmd.arg(format!("--referrer={}", base));
            }
        }

        let _is_live = url.contains("/live/") || url.contains(".m3u8");

        cmd.arg(url)
           .arg("--force-window=immediate")
           .arg("--no-fs")
           .arg("--osc=yes")
           .arg("--user-agent=Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36");

        // Exactly one video-sync mode: display-resample is required for
        // interpolation; the optimized block used to also pass
        // --video-sync=audio, silently cancelling smooth motion.
        if smooth_motion {
            cmd.arg("--video-sync=display-resample")
                .arg("--interpolation=yes")
                .arg("--tscale=linear")
                .arg("--tscale-clamp=0.0");
        } else if !use_default_mpv {
            cmd.arg("--video-sync=audio");
        }

        // Only apply optimizations if not using default MPV settings
        // Safe defaults that work across platforms (macOS, Windows, Linux)
        if !use_default_mpv {
            cmd.arg("--cache=yes")
               .arg("--demuxer-max-bytes=128MiB") // Increased cache size
               .arg("--demuxer-max-back-bytes=50MiB") // Keep backward buffer
               .arg("--demuxer-readahead-secs=20") // Read more ahead
               .arg("--demuxer-thread=yes")
               .arg("--cache-pause=yes") // Let MPV buffer gracefully instead of stuttering
               .arg("--network-timeout=60")
               .arg("--stream-lavf-o=reconnect=1,reconnect_at_eof=1,reconnect_streamed=1,reconnect_delay_max=5,multiple_requests=1")
               .arg("--demuxer-lavf-o=analyzeduration=3000000,probesize=3000000,fflags=+genpts+igndts")
               .arg("--ytdl=no")
               .arg("--tls-verify=no")
               .arg("--hwdec=auto-safe"); // Enable hardware decoding to reduce CPU stuttering

            if cfg!(target_os = "windows") {
                cmd.arg("--d3d11-flip=yes").arg("--gpu-api=d3d11");
            } else if cfg!(target_os = "macos") {
                // Don't force gpu-api on macOS - let mpv auto-detect
                // Some mpv builds don't support explicit opengl
            }
        }

        // Common settings for both modes (one UA, one keep-open, log in temp dir)
        let log_path = std::env::temp_dir().join("matrix-iptv-mpv.log");
        cmd.arg("--msg-level=all=no")
           .arg("--term-status-msg=no")
           .arg("--input-terminal=no")
           .arg("--terminal=no")
           .arg("--keep-open=no")
           .arg(format!("--log-file={}", log_path.display()))
           .arg(format!("--input-ipc-server={}", pipe_name));

        // Disconnect from terminal input/output to prevent hotkey conflicts
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        // Linux display auto-discovery: sessions started via su/ssh often
        // lose WAYLAND_DISPLAY even though the user's compositor socket
        // exists. Point the child at the real socket when we can find it.
        #[cfg(target_os = "linux")]
        {
            if std::env::var_os("WAYLAND_DISPLAY").is_none()
                && std::env::var_os("DISPLAY").is_none()
            {
                let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| {
                    let uid = std::fs::read_to_string("/proc/self/loginuid")
                        .map(|s| s.trim().to_string())
                        .unwrap_or_else(|_| "1000".into());
                    format!("/run/user/{}", uid)
                });
                if let Ok(entries) = std::fs::read_dir(&runtime) {
                    for e in entries.flatten() {
                        let name = e.file_name().to_string_lossy().to_string();
                        if name.starts_with("wayland-") && !name.ends_with(".lock") {
                            cmd.env("XDG_RUNTIME_DIR", &runtime);
                            cmd.env("WAYLAND_DISPLAY", &name);
                            break;
                        }
                    }
                }
            }
        }
        cmd.args(extra_args);

        let child = cmd.spawn();

        match child {
            Ok(child) => {
                {
                    let mut guard = self
                        .process
                        .lock()
                        .map_err(|e| anyhow::anyhow!("Failed to lock process mutex: {}", e))?;
                    *guard = Some(child);
                }
                {
                    let mut ipc_guard = self
                        .ipc_path
                        .lock()
                        .map_err(|e| anyhow::anyhow!("Failed to lock IPC path mutex: {}", e))?;
                    *ipc_guard = Some(PathBuf::from(&pipe_name));
                }
                self.set_state(PlaybackState::Loading);
                self.start_ipc_monitor(PathBuf::from(&pipe_name));
                Ok(())
            }
            Err(e) => {
                let hint = if cfg!(target_os = "macos") {
                    format!(
                        "\n\nSearched for mpv at: {}\n\
                        Hint: On Apple Silicon, Homebrew installs to /opt/homebrew/bin.\n\
                        Add this to your ~/.zshrc: export PATH=\"/opt/homebrew/bin:$PATH\"",
                        mpv_path
                    )
                } else {
                    String::new()
                };
                Err(anyhow::anyhow!("Failed to start mpv: {}.{}", e, hint))
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn play_vlc(&self, url: &str, smooth_motion: bool) -> Result<(), anyhow::Error> {
        // Find vlc executable
        let vlc_path = crate::setup::get_vlc_path()
            .ok_or_else(|| anyhow::anyhow!("VLC not found. Please install VLC."))?;

        let mut cmd = Command::new(&vlc_path);

        // Add Referrer validation (Common anti-scraping measure)
        // Manual parsing to avoid adding 'url' crate dependency
        if let Some(scheme_end) = url.find("://") {
            let rest = &url[scheme_end + 3..];
            if let Some(path_start) = rest.find('/') {
                let host = &rest[..path_start];
                let base = format!("{}://{}/", &url[..scheme_end], host);
                cmd.arg(format!("--http-referrer={}", base));
            }
        }

        cmd.arg(url)
           .arg("--no-video-title-show") 
           .arg("--http-user-agent=Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36")
           .arg("--http-reconnect")
           .arg("--http-continuous")
           .arg("--clock-jitter=500")           // Allow more jitter in stream clock
           .arg("--network-caching=15000")      // 15 second buffer for TS streams
           .arg("--gnutls-verify-trust-ee=no"); // For VLC HTTPS stability

        // Apply smooth motion (deinterlacing) if enabled
        if smooth_motion {
            cmd.arg("--video-filter=deinterlace")
                .arg("--deinterlace-mode=bob");
        }
        // DISCONNECT from terminal
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const DETACHED_PROCESS: u32 = 0x00000008;
            cmd.creation_flags(DETACHED_PROCESS);
        }

        let child = cmd.spawn()?;

        {
            let mut guard = self
                .process
                .lock()
                .map_err(|e| anyhow::anyhow!("Failed to lock process mutex: {}", e))?;
            *guard = Some(child);
        }

        Ok(())
    }

    /// Read the last few lines of the player logs to find errors
    pub fn get_last_error_from_log(&self) -> Option<String> {
        mpv_log_error()
    }

    /// Check if MPV is still running (process alive)
    #[cfg(not(target_arch = "wasm32"))]
    pub fn is_running(&self) -> bool {
        if let Ok(mut guard) = self.process.lock() {
            if let Some(ref mut child) = *guard {
                // try_wait returns Ok(Some(status)) if exited, Ok(None) if still running
                match child.try_wait() {
                    Ok(Some(_)) => false, // Process has exited
                    Ok(None) => true,     // Still running
                    Err(_) => false,      // Error, assume not running
                }
            } else {
                false
            }
        } else {
            false // Mutex poisoned, assume not running
        }
    }

    /// Wait until mpv reports it is actually playing (IPC state), the
    /// process dies, or an IPC error arrives. Process liveness alone used
    /// to count as "playing" after 2s even when mpv was stuck buffering.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn wait_for_playback(&self, timeout_ms: u64) -> Result<bool, anyhow::Error> {
        use tokio::time::{sleep, Duration, Instant};

        let start = Instant::now();
        let timeout = Duration::from_millis(timeout_ms);

        while start.elapsed() < timeout {
            match self.playback_state() {
                PlaybackState::Playing | PlaybackState::Buffering | PlaybackState::Paused => {
                    return Ok(true)
                }
                PlaybackState::Error(e) => {
                    self.set_last_error(Some(e.clone()));
                    return Err(anyhow::anyhow!("Playback failed: {}", e));
                }
                PlaybackState::Ended => return Ok(false),
                _ => {}
            }
            if !self.is_running() {
                if let Some(log_error) = self.get_last_error_from_log() {
                    self.set_last_error(Some(log_error));
                }
                return Ok(false);
            }
            sleep(Duration::from_millis(150)).await;
        }

        // Still loading at timeout but process alive: caller may proceed;
        // the footer keeps showing the live Loading/Buffering state.
        Ok(self.is_running())
    }

    /// Monitor MPV IPC socket for error events
    /// This provides real-time error detection during playback
    #[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
    pub async fn monitor_ipc_errors(&self, duration_ms: u64) -> Option<String> {
        let ipc_path = self.ipc_path.lock().ok()?.clone()?;
        let duration = Duration::from_millis(duration_ms);
        let start = std::time::Instant::now();

        while start.elapsed() < duration {
            if !self.is_running() {
                return self.get_last_error_from_log();
            }

            // Try to read from IPC socket
            if let Ok(ipc_data) = self.read_ipc_socket(&ipc_path).await {
                if let Some(error) = self.parse_ipc_error(&ipc_data) {
                    return Some(error);
                }
            }

            sleep(Duration::from_millis(500)).await;
        }
        None
    }

    /// Read from MPV IPC socket
    #[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
    async fn read_ipc_socket(&self, path: &PathBuf) -> Result<String, std::io::Error> {
        use tokio::io::AsyncReadExt;
        use tokio::net::UnixStream;

        let mut stream = match UnixStream::connect(path).await {
            Ok(s) => s,
            Err(_) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::NotConnected,
                    "IPC not ready",
                ))
            }
        };

        let mut buf = [0u8; 4096];
        match stream.read(&mut buf).await {
            Ok(0) => Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "IPC closed",
            )),
            Ok(n) => Ok(String::from_utf8_lossy(&buf[..n]).to_string()),
            Err(e) => Err(e),
        }
    }

    /// Windows stub for read_ipc_socket
    #[cfg(all(not(target_arch = "wasm32"), target_os = "windows"))]
    async fn read_ipc_socket(&self, _path: &PathBuf) -> Result<String, std::io::Error> {
        Err(std::io::Error::other(
            "Unix sockets not available on Windows",
        ))
    }

    /// Windows stub for monitor_ipc_errors
    #[cfg(all(not(target_arch = "wasm32"), target_os = "windows"))]
    pub async fn monitor_ipc_errors(&self, _duration_ms: u64) -> Option<String> {
        None
    }

    /// Parse IPC data for error messages
    #[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
    fn parse_ipc_error(&self, data: &str) -> Option<String> {
        let error_patterns = ["error", "failed", "abort", "network"];
        let lower = data.to_lowercase();

        for pattern in error_patterns {
            if lower.contains(pattern) {
                if let Some(line) = data.lines().find(|l| l.to_lowercase().contains(pattern)) {
                    return Some(line.to_string());
                }
            }
        }
        None
    }

    #[cfg(all(not(target_arch = "wasm32"), target_os = "windows"))]
    fn parse_ipc_error(&self, _data: &str) -> Option<String> {
        None
    }

    /// Enhanced playback check with IPC error monitoring
    #[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
    pub async fn wait_for_playback_with_monitoring(
        &self,
        timeout_ms: u64,
    ) -> Result<bool, anyhow::Error> {
        let start = std::time::Instant::now();
        let timeout = Duration::from_millis(timeout_ms);

        sleep(Duration::from_millis(500)).await;

        while start.elapsed() < timeout {
            // Check if process died
            if !self.is_running() {
                // Try to get error from logs
                if let Some(log_error) = self.get_last_error_from_log() {
                    self.set_last_error(Some(log_error.clone()));
                    return Err(anyhow::anyhow!("Playback failed: {}", log_error));
                }
                return Ok(false);
            }

            // Check for IPC errors after initial startup
            if start.elapsed() > Duration::from_millis(3000) {
                if let Some(ipc_error) = self.monitor_ipc_errors(2000).await {
                    self.set_last_error(Some(ipc_error.clone()));
                    return Err(anyhow::anyhow!("Playback error: {}", ipc_error));
                }

                return Ok(true);
            }

            sleep(Duration::from_millis(200)).await;
        }

        Ok(self.is_running())
    }

    /// Simplified playback check for Windows (no IPC monitoring)
    #[cfg(all(not(target_arch = "wasm32"), target_os = "windows"))]
    pub async fn wait_for_playback_with_monitoring(
        &self,
        timeout_ms: u64,
    ) -> Result<bool, anyhow::Error> {
        let start = std::time::Instant::now();
        let timeout = Duration::from_millis(timeout_ms);

        sleep(Duration::from_millis(500)).await;

        while start.elapsed() < timeout {
            if !self.is_running() {
                if let Some(log_error) = self.get_last_error_from_log() {
                    return Err(anyhow::anyhow!("Playback failed: {}", log_error));
                }
                return Ok(false);
            }

            if start.elapsed() > Duration::from_millis(3000) {
                return Ok(true);
            }

            sleep(Duration::from_millis(200)).await;
        }

        Ok(self.is_running())
    }

    #[cfg(target_arch = "wasm32")]
    pub fn play(
        &self,
        url: &str,
        _engine: PlayerEngine,
        _use_default_mpv: bool,
        _smooth_motion: bool,
    ) -> Result<(), anyhow::Error> {
        self.stop();
        if let Some(win) = window() {
            let _ = win.alert_with_message(&format!("Play stream: {}", url));
        }
        Ok(())
    }

    /// Kill the current mpv + IPC monitor without touching the
    /// generation/supervisor (used by supervisor retries).
    #[cfg(not(target_arch = "wasm32"))]
    fn kill_current(&self) {
        if let Ok(mut g) = self.ipc_task.lock() {
            if let Some(t) = g.take() {
                t.abort();
            }
        }
        if let Ok(mut guard) = self.process.lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        if let Ok(mut ipc_guard) = self.ipc_path.lock() {
            if let Some(p) = ipc_guard.take() {
                #[cfg(not(target_os = "windows"))]
                let _ = std::fs::remove_file(p);
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn stop(&self) {
        self.bump_generation();
        if let Ok(mut g) = self.supervisor.lock() {
            if let Some(t) = g.take() {
                t.abort();
            }
        }
        self.kill_current();
        self.set_state(PlaybackState::Idle);
        if let Ok(mut g) = self.media_title.lock() {
            *g = None;
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn stop(&self) {
        if let Some(_win) = window() {
            web_sys::console::log_1(&"Stopping stream".into());
        }
    }

    /// Check for common playback issues and return self-healing suggestions
    #[cfg(not(target_arch = "wasm32"))]
    pub fn check_and_suggest_fixes(&self) -> Vec<String> {
        let mut suggestions = Vec::new();

        // Check if mpv is installed
        if crate::setup::get_mpv_path().is_none() {
            suggestions.push("MPV not found. Install with: winget install mpv (Windows), brew install mpv (Mac), or sudo apt install mpv (Linux)".to_string());
        }

        // Check if old log files exist and are large (might indicate recurring issues)
        if let Ok(meta) = std::fs::metadata("mpv_playback.log") {
            if meta.len() > 1_000_000 {
                suggestions.push(
                    "Large log file detected. Consider deleting mpv_playback.log to free space"
                        .to_string(),
                );
            }
        }

        // Check player config
        if let Ok(config) = crate::config::AppConfig::load() {
            if config.preferred_player == PlayerEngine::Mpv && config.use_default_mpv {
                suggestions.push("Using default MPV settings. Try enabling custom settings for better stream compatibility".to_string());
            }
        }

        suggestions
    }

    /// Auto-detect stream URL issues and suggest fixes
    pub fn analyze_stream_url(url: &str) -> Vec<String> {
        let mut issues = Vec::new();

        // Check for http vs https
        if url.starts_with("http://") {
            issues.push("Stream URL uses HTTP (insecure). Trying HTTPS may help".to_string());
        }

        // Check for missing referrer
        if !url.contains("/live/") && !url.contains(".m3u8") {
            issues.push(
                "Non-standard URL format detected. Stream may require special player settings"
                    .to_string(),
            );
        }

        // Check for query parameters that might indicate auth issues
        if url.contains("&token=") || url.contains("?token=") {
            issues.push("URL contains token - ensure it hasn't expired".to_string());
        }

        issues
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        self.stop();
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn vo_failure_log_yields_display_diagnosis() {
        let p = std::env::temp_dir().join("matrix-iptv-mpv.log");
        std::fs::write(
            &p,
            "[0.012][e][vo/gpu] Failed initializing any suitable GPU context!\n\
             [0.015][f][cplayer] Error opening/initializing the VO window.\n",
        )
        .unwrap();
        let err = mpv_log_error().expect("log error should be extracted");
        assert!(err.contains("video window"), "got: {}", err);
        assert!(Player::failure_is_vo(&err));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn alt_format_swaps_m3u8_and_ts() {
        let player = Player::new();
        assert_eq!(
            player.alt_format_url("http://h/live/u/p/123.m3u8"),
            Some("http://h/live/u/p/123.ts".to_string())
        );
        assert_eq!(
            player.alt_format_url("http://h/live/u/p/123.ts"),
            Some("http://h/live/u/p/123.m3u8".to_string())
        );
        assert_eq!(player.alt_format_url("http://h/live/u/p/123"), None);
    }
}
