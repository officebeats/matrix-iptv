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
fn parse_mpv_log_error(content: &str) -> Option<String> {
    // Scan the whole file (fatal startup errors sit at the top,
    // far above the last-15-lines window this used to check).
    let mut fallback = None;
    for line in content.lines().rev() {
        let lower = line.to_lowercase();
        // Skip capability/extension dumps (EGL_*/GL_* lines can contain
        // "error" or "wayland" substrings without being failures).
        if line.contains("EGL_") || line.contains("GL_") || lower.contains("extensions:") {
            continue;
        }
        if lower.contains("initializing the vo window")
            || lower.contains("suitable gpu context")
            || lower.contains("could not open display")
            || (lower.contains("[e]") || lower.contains("[f]"))
                && lower.contains("wayland")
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
        if fallback.is_none()
            && (lower.contains("error") || lower.contains("failed") || lower.contains("fatal"))
        {
            fallback = Some(line.split("]: ").last().unwrap_or(line));
        }
    }
    fallback.map(|s| s.to_string())
}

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
            if let Some(err) = parse_mpv_log_error(&content) {
                return Some(err);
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
    // Serialize playback replacement and supervisor retries so a stale
    // supervisor cannot launch another process after stop() returns.
    #[cfg(not(target_arch = "wasm32"))]
    session: Arc<Mutex<PlaybackSession>>,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct PlaybackSession {
    generation: u64,
    supervisor: Option<tokio::task::JoinHandle<()>>,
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
                session: Arc::new(Mutex::new(PlaybackSession::default())),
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

    #[cfg(not(target_arch = "wasm32"))]
    fn start_ipc_monitor(&self, path: PathBuf) {
        let player = self.clone();
        let handle = tokio::spawn(async move { player.monitor_mpv(path).await });
        if let Ok(mut task) = self.ipc_task.lock() {
            *task = Some(handle);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn monitor_mpv(&self, path: PathBuf) {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

        let mut stream = None;
        for _ in 0..50 {
            #[cfg(not(target_os = "windows"))]
            let connection = tokio::net::UnixStream::connect(&path).await;
            #[cfg(target_os = "windows")]
            let connection = tokio::net::windows::named_pipe::ClientOptions::new().open(&path);

            if let Ok(connection) = connection {
                stream = Some(connection);
                break;
            }
            sleep(Duration::from_millis(100)).await;
        }
        let Some(stream) = stream else {
            self.ipc_disconnected(&path, "mpv IPC unavailable");
            return;
        };

        let (read_half, mut write_half) = tokio::io::split(stream);
        for (id, property) in ["pause", "paused-for-cache", "core-idle", "media-title"]
            .into_iter()
            .enumerate()
        {
            let command = format!("{{\"command\":[\"observe_property\",{id},\"{property}\"]}}\n");
            if write_half.write_all(command.as_bytes()).await.is_err() {
                self.ipc_disconnected(&path, "mpv IPC disconnected during startup");
                return;
            }
        }

        let mut loaded = false;
        let mut playing = false;
        let mut paused = false;
        let mut buffering = false;
        let mut lines = BufReader::new(read_half).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let Ok(event) = serde_json::from_str::<serde_json::Value>(&line) else {
                continue;
            };
            // Hold the attempt guard while publishing: an aborted monitor may
            // still be processing an event after a replacement has begun.
            let Ok(attempt) = self.ipc_path.lock() else {
                return;
            };
            if attempt.as_ref() != Some(&path) {
                return;
            }
            match event["event"].as_str() {
                Some("start-file") => {
                    loaded = false;
                    playing = false;
                    buffering = false;
                    self.set_state(PlaybackState::Loading);
                }
                Some("file-loaded") => loaded = true,
                Some("playback-restart") => {
                    loaded = true;
                    playing = true;
                }
                Some("end-file") => {
                    loaded = false;
                    playing = false;
                    buffering = false;
                    self.set_state(match event["reason"].as_str() {
                        Some("error") => PlaybackState::Error(
                            event["file_error"].as_str().unwrap_or("playback error").into(),
                        ),
                        Some("quit") => PlaybackState::Idle,
                        Some("redirect") => PlaybackState::Loading,
                        _ => PlaybackState::Ended,
                    });
                }
                Some("property-change") => match event["name"].as_str() {
                    Some("pause") => paused = event["data"].as_bool().unwrap_or(false),
                    Some("paused-for-cache") => buffering = event["data"].as_bool().unwrap_or(false),
                    Some("core-idle") if event["data"].as_bool() == Some(false) => {
                        // Also handles an IPC connection made after playback-restart.
                        loaded = true;
                        playing = true;
                    }
                    Some("media-title") => {
                        if let Ok(mut title) = self.media_title.lock() {
                            *title = event["data"].as_str().map(str::to_owned);
                        }
                    }
                    _ => {}
                },
                _ => {}
            }

            // mpv initially reports pause=false and paused-for-cache=false,
            // even before opening the stream. Neither proves playback started.
            if loaded && paused {
                self.set_state(PlaybackState::Paused);
            } else if loaded && buffering {
                self.set_state(PlaybackState::Buffering);
            } else if playing {
                self.set_state(PlaybackState::Playing);
            }
        }
        self.ipc_disconnected(&path, "mpv exited during startup");
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn ipc_disconnected(&self, path: &PathBuf, startup_error: &str) {
        let Ok(attempt) = self.ipc_path.lock() else {
            return;
        };
        if attempt.as_ref() != Some(path) {
            return;
        }
        if let Ok(mut state) = self.state.lock() {
            match *state {
                PlaybackState::Launching | PlaybackState::Loading => {
                    *state = PlaybackState::Error(startup_error.into());
                }
                PlaybackState::Playing | PlaybackState::Paused | PlaybackState::Buffering => {
                    *state = PlaybackState::Ended;
                }
                // Keep a specific end-file error rather than masking it as EOF.
                _ => {}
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
        let mut session = self.session.lock().unwrap();
        self.stop_session(&mut session);

        let result = match engine {
            PlayerEngine::Mpv => {
                match self.start_supervised(&mut session, url, use_default_mpv, smooth_motion) {
                    Ok(()) => Ok(()),
                    Err(_) if crate::setup::get_vlc_path().is_some() => {
                        self.set_state(PlaybackState::Idle);
                        self.play_vlc(url, smooth_motion)
                    }
                    Err(e) => Err(e),
                }
            }
            PlayerEngine::Vlc => self.play_vlc(url, smooth_motion),
        };
        if let Err(e) = &result {
            self.set_state(PlaybackState::Error(e.to_string()));
        }
        result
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
        session: &mut PlaybackSession,
        url: &str,
        use_default_mpv: bool,
        smooth_motion: bool,
    ) -> Result<(), anyhow::Error> {
        self.spawn_mpv_attempt(url, use_default_mpv, smooth_motion, &[])?;

        let player = self.clone();
        let gen = session.generation;
        let url = url.to_owned();
        session.supervisor = Some(tokio::spawn(async move {
            player.supervise(gen, url, use_default_mpv, smooth_motion).await;
        }));
        Ok(())
    }

    /// Scan XDG_RUNTIME_DIR, /run/user/<loginuid>, then every /run/user/*
    /// directory for a live Wayland compositor socket.
    #[cfg(target_os = "linux")]
    fn find_wayland_socket() -> Option<(String, String)> {
        let mut candidates: Vec<String> = Vec::new();
        if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
            candidates.push(dir.to_string_lossy().into_owned());
        }
        if let Ok(uid) = std::fs::read_to_string("/proc/self/loginuid") {
            let uid = uid.trim();
            if !uid.is_empty() && uid != "4294967295" {
                candidates.push(format!("/run/user/{}", uid));
            }
        }
        if let Ok(dirs) = std::fs::read_dir("/run/user") {
            for entry in dirs.flatten() {
                let p = entry.path().to_string_lossy().into_owned();
                if !candidates.contains(&p) {
                    candidates.push(p);
                }
            }
        }
        for dir in candidates {
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if name.starts_with("wayland-") && !name.ends_with(".lock") {
                        use std::os::unix::fs::FileTypeExt;
                        if entry.file_type().map(|t| t.is_socket()).unwrap_or(false) {
                            return Some((dir, name));
                        }
                    }
                }
            }
        }
        None
    }

    /// Fallback X11 display discovery from /tmp/.X11-unix/X*.
    #[cfg(target_os = "linux")]
    fn find_x11_display() -> Option<String> {
        let entries = std::fs::read_dir("/tmp/.X11-unix").ok()?;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(num) = name.strip_prefix('X') {
                if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
                    return Some(format!(":{}", num));
                }
            }
        }
        None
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
        use tokio::time::Instant;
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
                if self.session.lock().unwrap().generation != gen {
                    return;
                }
                match self.playback_state() {
                    PlaybackState::Playing
                    | PlaybackState::Buffering
                    | PlaybackState::Paused => return, // success; IPC keeps state live
                    PlaybackState::Error(e) => {
                        failure = Some(mpv_log_error().unwrap_or(e));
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
            let session = self.session.lock().unwrap();
            if session.generation != gen {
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

            // No remedy left: stop this attempt and keep its diagnosis visible.
            self.kill_current();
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

        // Truncate before each launch: mpv appends to --log-file, so a
        // previous failed run's "Failed initializing GPU context" stayed
        // in the file and made later failures misclassify as VO errors.
        let log_path = std::env::temp_dir().join("matrix-iptv-mpv.log");
        let _ = std::fs::File::create(&log_path);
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

        // Linux display auto-discovery: sessions started via su/ssh/root
        // shells lose WAYLAND_DISPLAY even though the user's compositor
        // socket exists. The old code only checked a single runtime dir
        // derived from /proc/self/loginuid — under `su`/root that resolves
        // to /run/user/0, which has no socket, so discovery silently failed
        // and every VO attempt died. Now scan every /run/user/* session dir
        // for a wayland socket, then fall back to X11 sockets.
        #[cfg(target_os = "linux")]
        {
            if std::env::var_os("WAYLAND_DISPLAY").is_none()
                && std::env::var_os("DISPLAY").is_none()
            {
                if let Some((runtime, socket)) = Self::find_wayland_socket() {
                    cmd.env("XDG_RUNTIME_DIR", &runtime);
                    cmd.env("WAYLAND_DISPLAY", &socket);
                } else if let Some(display) = Self::find_x11_display() {
                    cmd.env("DISPLAY", &display);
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

    /// Wait for IPC readiness or final startup failure. While the supervisor
    /// owns startup, a failed attempt is not yet a failed playback request.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn wait_for_playback(&self, timeout_ms: u64) -> Result<bool, anyhow::Error> {
        use tokio::time::{sleep_until, Instant};

        let generation = self.session.lock().unwrap().generation;
        let start = Instant::now();
        let deadline = start + Duration::from_millis(timeout_ms);

        loop {
            {
                let session = self.session.lock().unwrap();
                if session.generation != generation {
                    return Ok(false);
                }

                if let Some(supervisor) = &session.supervisor {
                    let starting = !supervisor.is_finished();
                    match self.playback_state() {
                        PlaybackState::Playing | PlaybackState::Buffering | PlaybackState::Paused => {
                            return Ok(true);
                        }
                        PlaybackState::Error(e) if !starting => {
                            self.set_last_error(Some(e.clone()));
                            return Err(anyhow::anyhow!("Playback failed: {}", e));
                        }
                        PlaybackState::Idle | PlaybackState::Ended if !starting => return Ok(false),
                        _ => {}
                    }
                } else {
                    // VLC has no IPC monitor. Give an immediate startup exit
                    // time to surface before treating the launch as successful.
                    if !self.is_running() {
                        return Ok(false);
                    }
                    if start.elapsed() >= Duration::from_secs(3) {
                        return Ok(true);
                    }
                }

                if Instant::now() >= deadline {
                    // Release the UI if the process is still loading. The
                    // footer continues to show the real state from IPC.
                    return Ok(self.is_running());
                }
            }
            sleep_until((Instant::now() + Duration::from_millis(100)).min(deadline)).await;
        }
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
        let _path = self.ipc_path.lock().ok().and_then(|mut path| path.take());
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
        #[cfg(not(target_os = "windows"))]
        if let Some(path) = _path {
            let _ = std::fs::remove_file(path);
        }
        if let Ok(mut title) = self.media_title.lock() {
            *title = None;
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn stop_session(&self, session: &mut PlaybackSession) {
        session.generation += 1;
        if let Some(task) = session.supervisor.take() {
            task.abort();
        }
        self.kill_current();
        self.set_state(PlaybackState::Idle);
        self.set_last_error(None);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn stop(&self) {
        self.stop_session(&mut self.session.lock().unwrap());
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

// NOTE: Player is Clone (all-Arc fields) and clones are handed to async
// tasks (play handler, supervisor). A Drop impl that called stop() meant
// EVERY clone drop killed shared playback — the supervisor succeeding was
// itself a kill trigger. Playback lifetime is explicit instead: play()
// stops the previous stream, stop keys call stop(), and main stops the
// player when the app exits.

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn vo_failure_log_yields_display_diagnosis() {
        let log = "[0.012][e][vo/gpu] Failed initializing any suitable GPU context!\n\
                   [0.015][f][cplayer] Error opening/initializing the VO window.\n";
        let err = parse_mpv_log_error(log).expect("log error should be extracted");
        assert!(err.contains("video window"), "got: {}", err);
        assert!(Player::failure_is_vo(&err));
    }

    #[test]
    fn log_error_ignores_egl_extension_lines() {
        let log = "[0.100][v][vo/gpu] GL_KHR_no_error EGL_EXT_wayland_failed_fake\n\
                   [0.200][v][vo/gpu] Extensions: GL_EXT_error_handling\n";
        assert!(parse_mpv_log_error(log).is_none());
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
