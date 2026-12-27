use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::task::JoinHandle;

use crate::api::{get_id_str, EpgListing, IptvClient, SeriesEpisode, SeriesInfo, Stream, VodInfo};
use crate::app::{App, CurrentScreen, Pane};
use crate::flex_id::FlexId;

const SETTLE: Duration = Duration::from_millis(500);
const HEALTH_SETTLE: Duration = Duration::from_millis(1500);
const EPG_TTL: Duration = Duration::from_secs(60);
const DETAIL_TTL: Duration = Duration::from_secs(120);
const HEALTH_TTL: Duration = Duration::from_secs(120);
const EMPTY_TTL: Duration = Duration::from_secs(30);
const RETRY_DELAY: Duration = Duration::from_secs(10);

type Fetch<T> = Result<Option<(T, Duration)>, ()>;

struct Entry<T> {
    value: Option<T>,
    until: Instant,
}

pub(crate) struct FocusCache<T, const LIMIT: usize = 32> {
    entries: HashMap<FlexId, Entry<T>>,
    focus: Option<(FlexId, Instant)>,
    request: Option<JoinHandle<Fetch<T>>>,
}

impl<T, const LIMIT: usize> Default for FocusCache<T, LIMIT> {
    fn default() -> Self {
        Self { entries: HashMap::new(), focus: None, request: None }
    }
}

impl<T, const LIMIT: usize> Drop for FocusCache<T, LIMIT> {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl<T, const LIMIT: usize> FocusCache<T, LIMIT> {
    fn cancel(&mut self) {
        if let Some(task) = self.request.take() {
            task.abort();
        }
    }

    fn entry(&self, id: &FlexId, now: Instant) -> Option<&Entry<T>> {
        self.entries.get(id).filter(|entry| now < entry.until)
    }

    pub(crate) fn get(&self, id: &FlexId) -> Option<&T> {
        self.entry(id, Instant::now())?.value.as_ref()
    }

    pub(crate) fn has_answer(&self, id: &FlexId) -> bool {
        self.entry(id, Instant::now()).is_some()
    }

    pub(crate) fn elapsed(&self, id: &FlexId) -> Option<Duration> {
        self.focus.as_ref().filter(|(focused, _)| focused == id).map(|(_, since)| since.elapsed())
    }

    fn store(&mut self, id: FlexId, answer: Fetch<T>, now: Instant) {
        let entry = match answer {
            Ok(Some((value, ttl))) => Entry { value: Some(value), until: now + ttl },
            Ok(None) => Entry { value: None, until: now + EMPTY_TTL },
            Err(()) => Entry { value: None, until: now + RETRY_DELAY },
        };
        self.entries.retain(|_, existing| now < existing.until);
        if self.entries.len() >= LIMIT && !self.entries.contains_key(&id) {
            if let Some(oldest) = self.entries.iter().min_by_key(|(_, entry)| entry.until)
                .map(|(id, _)| id.clone())
            {
                self.entries.remove(&oldest);
            }
        }
        self.entries.insert(id, entry);
    }

    async fn tick(
        &mut self,
        id: Option<&FlexId>,
        now: Instant,
        settle: Duration,
        fetch: impl FnOnce(&FlexId) -> Option<JoinHandle<Fetch<T>>>,
    ) {
        if self.focus.as_ref().map(|(id, _)| id) != id {
            self.cancel();
            self.focus = id.map(|id| (id.clone(), now));
        }
        let Some(id) = id else { return };
        if let Some(task) = self.request.take_if(|task| task.is_finished()) {
            self.store(id.clone(), task.await.unwrap_or(Err(())), now);
        }
        if self.request.is_none() && self.entry(id, now).is_none()
            && self.focus.as_ref().is_some_and(|(_, since)| now.duration_since(*since) >= settle)
        {
            self.request = fetch(id);
        }
    }
}

struct EpisodeLoad {
    started: Instant,
    task: JoinHandle<Result<EpisodeList, ()>>,
}

impl Drop for EpisodeLoad {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct EpisodeList {
    metadata: Option<Value>,
    episodes: Vec<SeriesEpisode>,
}

#[derive(Default)]
pub(crate) struct FocusedContent {
    pub(crate) epg: FocusCache<String>,
    pub(crate) health: FocusCache<u64>,
    pub(crate) movie: FocusCache<VodInfo>,
    series: FocusCache<Value, 8>,
    episode_load: Option<EpisodeLoad>,
    episode_metadata: Option<Value>,
}

impl FocusedContent {
    pub(crate) fn episode_load_elapsed(&self) -> Option<Duration> {
        self.episode_load.as_ref().map(|load| load.started.elapsed())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind { Live, Movie, Series }

fn selection(app: &App) -> Option<(Kind, &std::sync::Arc<Stream>)> {
    match (&app.current_screen, &app.active_pane) {
        (CurrentScreen::Streams, Pane::Streams) => app.streams.get(app.selected_stream_index)
            .map(|stream| (Kind::Live, stream)),
        (CurrentScreen::VodStreams, Pane::Streams) => app.vod_streams.get(app.selected_vod_stream_index)
            .map(|stream| (Kind::Movie, stream)),
        (CurrentScreen::GlobalSearch, _) => app.global_search_results.get(app.selected_stream_index)
            .map(|stream| (match stream.stream_type.as_str() {
                "movie" => Kind::Movie, "series" => Kind::Series, _ => Kind::Live,
            }, stream)),
        _ => None,
    }
}

pub(crate) fn playback_metadata(app: &App) -> Option<&Value> {
    match selection(app) {
        Some((Kind::Movie, stream)) => app.session.focused.movie.get(&stream.stream_id)?.info.as_ref(),
        Some((Kind::Series, stream)) => app.session.focused.series.get(&stream.stream_id),
        _ if app.current_screen == CurrentScreen::SeriesStreams && app.active_pane == Pane::Episodes => {
            app.session.focused.episode_metadata.as_ref()
        }
        _ => None,
    }
}

pub(super) fn open_episodes(app: &mut App) {
    let (Some(stream), Some(client)) = (
        app.series_streams.get(app.selected_series_stream_index), &app.session.current_client,
    ) else { return };
    let id = get_id_str(&stream.stream_id);
    let client = client.clone();
    let clean_titles = app.config.playlist_mode.is_merica_variant();
    app.current_screen = CurrentScreen::SeriesStreams;
    app.active_pane = Pane::Episodes;
    app.series_episodes.clear();
    app.selected_series_episode_index = 0;
    app.series_episode_list_state.select(None);
    app.session.focused.episode_metadata = None;
    app.session.focused.episode_load = Some(EpisodeLoad {
        started: Instant::now(),
        task: tokio::spawn(async move {
            let info = client.get_series_info(&id).await.map_err(|_| ())?;
            tokio::task::spawn_blocking(move || episodes(info, clean_titles)).await.map_err(|_| ())
        }),
    });
}

fn episodes(info: SeriesInfo, clean_titles: bool) -> EpisodeList {
    let mut episodes = Vec::new();
    if let Value::Object(seasons) = info.episodes {
        for (_, season) in seasons {
            if let Value::Array(entries) = season {
                episodes.extend(entries.into_iter().filter_map(|entry| {
                    let mut episode: SeriesEpisode = serde_json::from_value(entry).ok()?;
                    if clean_titles {
                        if let Some(title) = &mut episode.title {
                            *title = crate::parser::clean_american_name(title);
                        }
                    }
                    Some(episode)
                }));
            }
        }
    }
    episodes.sort_by_key(|episode| (episode.season, episode.episode_num));
    EpisodeList { metadata: info.info, episodes }
}

fn current_program(listings: Vec<EpgListing>, now: i64) -> Option<(String, Duration)> {
    listings.into_iter().filter_map(|listing| {
        let start = listing.start_timestamp?.as_i64()?;
        let end = listing.stop_timestamp?.as_i64()?;
        (start <= now && now < end && !listing.title.trim().is_empty()
            && !listing.title.trim().eq_ignore_ascii_case("null"))
            .then_some((start, end, listing.title))
    }).max_by_key(|(start, _, _)| *start).map(|(_, end, title)| {
        (title, EPG_TTL.min(Duration::from_secs((end - now) as u64)))
    })
}

/// One settled selection per endpoint. Scope pending work and all entries to the account session.
pub async fn update(app: &mut App, player_busy: impl FnOnce() -> bool) -> bool {
    let mut changed = false;
    let focused = &mut app.session.focused;
    if app.current_screen != CurrentScreen::SeriesStreams || app.active_pane != Pane::Episodes {
        focused.episode_load = None;
        focused.episode_metadata = None;
    } else if let Some(mut load) = focused.episode_load.take_if(|load| load.task.is_finished()) {
        match (&mut load.task).await {
            Ok(Ok(list)) => {
                app.series_episodes = list.episodes;
                app.series_episode_list_state.select((!app.series_episodes.is_empty()).then_some(0));
                focused.episode_metadata = list.metadata;
            }
            _ => app.login_error = Some("Could not load episodes from the provider. Press Esc to return and try again.".into()),
        }
        changed = true;
    }

    let selected = (!app.is_search_interacting())
        .then(|| selection(app)).flatten()
        .map(|(kind, stream)| (kind, std::sync::Arc::clone(stream)));
    let id_for = |kind| selected.as_ref().filter(|(k, _)| *k == kind)
        .map(|(_, stream)| &stream.stream_id).filter(|id| !id.is_null());
    let live = id_for(Kind::Live);
    let client = app.session.current_client.as_ref();
    let xtream = matches!(client, Some(IptvClient::Xtream(_)));
    let cache = &mut app.session.focused;
    let now = Instant::now();
    cache.epg.tick(live.filter(|_| xtream), now, SETTLE, |id| {
        let client = client?.clone();
        let id = get_id_str(id);
        Some(tokio::spawn(async move {
            let response = client.get_short_epg(&id).await.map_err(|_| ())?;
            Ok(current_program(response.epg_listings, chrono::Utc::now().timestamp()))
        }))
    }).await;
    // Never use a provider stream slot for a health probe during playback.
    cache.health.tick(live.filter(|_| !player_busy()), now, HEALTH_SETTLE, |id| {
        let ext = selected.as_ref()?.1.container_extension.as_deref().unwrap_or("ts");
        let url = client?.get_stream_url(&get_id_str(id), ext);
        Some(tokio::spawn(async move {
            static HTTP: std::sync::LazyLock<reqwest::Client> = std::sync::LazyLock::new(|| {
                reqwest::Client::builder()
                    .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36")
                    .timeout(Duration::from_secs(3)).build().unwrap_or_default()
            });
            let start = Instant::now();
            let response = HTTP.head(url).send().await.map_err(|_| ())?;
            Ok(response.status().is_success().then(|| (start.elapsed().as_millis() as u64, HEALTH_TTL)))
        }))
    }).await;
    cache.movie.tick(id_for(Kind::Movie).filter(|_| xtream), now, SETTLE, |id| {
        let client = client?.clone();
        let id = get_id_str(id);
        Some(tokio::spawn(async move {
            let info = client.get_vod_info(&id).await.map_err(|_| ())?;
            let has_metadata = info.info.as_ref().and_then(Value::as_object).is_some_and(|map| !map.is_empty());
            Ok(has_metadata.then_some((info, DETAIL_TTL)))
        }))
    }).await;
    cache.series.tick(id_for(Kind::Series).filter(|_| xtream), now, SETTLE, |id| {
        let client = client?.clone();
        let id = get_id_str(id);
        Some(tokio::spawn(async move {
            let info = client.get_series_info(&id).await.map_err(|_| ())?;
            Ok(info.info.filter(|value| value.as_object().is_some_and(|map| !map.is_empty()))
                .map(|value| (value, DETAIL_TTL)))
        }))
    }).await;
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guide_does_not_show_past_or_upcoming_programs() {
        fn listing(name: &str, start: i64, stop: i64) -> EpgListing {
            EpgListing {
                id: None, epg_id: None, title: name.into(), start: String::new(), end: String::new(),
                description: None, start_timestamp: Some(FlexId::Number(start)),
                stop_timestamp: Some(FlexId::Number(stop)),
            }
        }
        assert_eq!(
            current_program(vec![listing("Past", 0, 70), listing("Next", 90, 190),
                listing("Now", 70, 90)], 80),
            Some(("Now".into(), Duration::from_secs(10))),
        );
        assert_eq!(current_program(vec![listing("Now", 70, 90)], 90), None);
        assert_eq!(current_program(vec![listing("Long", 70, 300)], 80)
            .unwrap().1, EPG_TTL);
    }

    #[tokio::test]
    async fn revisits_use_fresh_data_then_revalidate_at_expiry() {
        let id = FlexId::Number(1);
        let now = Instant::now();
        let mut cache = FocusCache::<&str, 2>::default();
        cache.store(id.clone(), Ok(Some(("original", DETAIL_TTL))), now);
        cache.tick(Some(&id), now + Duration::from_secs(1), Duration::ZERO,
            |_| panic!("a warm revisit must not request the provider")).await;
        assert_eq!(cache.entry(&id, now + Duration::from_secs(1)).unwrap().value, Some("original"));

        let expired = now + DETAIL_TTL;
        assert!(cache.entry(&id, expired).is_none());
        cache.tick(Some(&id), expired, Duration::ZERO,
            |_| Some(tokio::spawn(async { Ok(Some(("updated", DETAIL_TTL))) }))).await;
        cache.tick(Some(&id), expired, Duration::ZERO,
            |_| panic!("a request already exists")).await;
        tokio::time::timeout(Duration::from_secs(2), async {
            while !cache.request.as_ref().is_some_and(JoinHandle::is_finished) {
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
        cache.tick(Some(&id), expired, Duration::ZERO,
            |_| panic!("a fresh completion must suppress another request")).await;
        assert_eq!(cache.entry(&id, expired).unwrap().value, Some("updated"));
    }

    #[tokio::test]
    async fn changing_selection_discards_its_old_request() {
        let old = FlexId::Number(1);
        let new = FlexId::Number(2);
        let now = Instant::now();
        let mut cache = FocusCache::<&str>::default();
        let (release, blocked) = tokio::sync::oneshot::channel::<()>();
        cache.tick(Some(&old), now, Duration::ZERO, |_| Some(tokio::spawn(async move {
            let _ = blocked.await;
            Ok(Some(("not selected", EPG_TTL)))
        }))).await;

        cache.tick(Some(&new), now, SETTLE,
            |_| panic!("navigation must settle before the next request")).await;
        let _ = release.send(());
        assert!(cache.entry(&old, now).is_none());
        assert!(cache.request.is_none());
    }

    #[test]
    fn empty_and_failed_results_have_short_distinct_lifetimes_and_capacity() {
        let now = Instant::now();
        let mut cache = FocusCache::<&str, 2>::default();
        let failed = FlexId::Number(1);
        let empty = FlexId::Number(2);
        cache.store(failed.clone(), Err(()), now);
        cache.store(empty.clone(), Ok(None), now);
        assert!(cache.entry(&failed, now + RETRY_DELAY).is_none());
        assert!(cache.entry(&empty, now + RETRY_DELAY).is_some());
        assert!(cache.entry(&empty, now + EMPTY_TTL).is_none());

        let fresh = FlexId::Number(3);
        cache.store(fresh.clone(), Ok(Some(("new", EPG_TTL))), now);
        assert!(cache.entry(&failed, now).is_none());
        assert_eq!(cache.get(&fresh), Some(&"new"));
    }
}
