use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyEventState, KeyModifiers};
use matrix_iptv_lib::api::{Category, Stream};
use matrix_iptv_lib::app::{App, CurrentScreen, Pane};
use matrix_iptv_lib::flex_id::FlexId;
use std::sync::Arc;

fn make_key(code: KeyCode) -> KeyEvent {
    KeyEvent {
        code,
        modifiers: KeyModifiers::empty(),
        kind: KeyEventKind::Press,
        state: KeyEventState::empty(),
    }
}

fn make_key_with_mod(code: KeyCode, mods: KeyModifiers) -> KeyEvent {
    KeyEvent {
        code,
        modifiers: mods,
        kind: KeyEventKind::Press,
        state: KeyEventState::empty(),
    }
}

fn make_stream(id: u64, name: &str) -> Arc<Stream> {
    Arc::new(Stream {
        name: name.to_string(),
        stream_id: FlexId::Number(id as i64),
        search_name: name.to_lowercase(),
        ..Default::default()
    })
}

fn make_category(id: &str, name: &str) -> Arc<Category> {
    Arc::new(Category {
        category_id: id.to_string(),
        category_name: name.to_string(),
        search_name: name.to_lowercase(),
        parent_id: FlexId::Number(0),
        ..Default::default()
    })
}

fn ensure_areas(app: &mut App) {
    if app.area_streams.height == 0 {
        app.area_streams = ratatui::layout::Rect::new(30, 2, 90, 34);
    }
    if app.area_categories.height == 0 {
        app.area_categories = ratatui::layout::Rect::new(0, 2, 30, 34);
    }
    if app.area_episodes.height == 0 {
        app.area_episodes = ratatui::layout::Rect::new(90, 2, 30, 34);
    }
}

async fn handle_key(app: &mut App, key: KeyEvent) {
    let (tx, _rx) = tokio::sync::mpsc::channel(32);
    let player = matrix_iptv_lib::player::Player::new();
    let _ = matrix_iptv_lib::handlers::input::handle_key_event(app, key, &tx, &player).await;
}

#[tokio::test]
async fn test_series_search_fast_edits_and_capped_results() {
    let mut app = App::new();
    app.current_screen = CurrentScreen::SeriesStreams;
    app.active_pane = Pane::Streams;
    app.all_series_streams = (0..1100).map(|id| make_stream(id, &format!("The Channel {id}"))).collect();
    app.all_series_streams.push(make_stream(1100, "Prime | The-Chosen (2019)"));
    for stream in &mut app.all_series_streams {
        Arc::make_mut(stream).is_english = true;
    }
    app.update_search();

    handle_key(&mut app, make_key(KeyCode::Char('/'))).await;
    for ch in "the".chars() {
        handle_key(&mut app, make_key(KeyCode::Char(ch))).await;
    }
    app.search_state.debounce_timer = Some(std::time::Instant::now() - std::time::Duration::from_secs(1));
    assert!(app.flush_search_if_due());
    assert_eq!(app.series_streams.len(), 1000);

    for ch in " chosen".chars() {
        handle_key(&mut app, make_key(KeyCode::Char(ch))).await;
    }
    handle_key(&mut app, make_key(KeyCode::Enter)).await;
    assert!(!app.search_mode);
    assert_eq!(app.series_streams[0].name, "Prime | The-Chosen (2019)");
}

#[tokio::test]
async fn test_movie_typeahead_moves_selection_without_filtering() {
    let mut app = App::new();
    app.current_screen = CurrentScreen::VodStreams;
    app.active_pane = Pane::Streams;
    app.vod_streams = vec![make_stream(1, "Alpha"), make_stream(2, "The Matrix"), make_stream(3, "Theme")];
    for ch in "the m".chars() {
        handle_key(&mut app, make_key(KeyCode::Char(ch))).await;
    }
    assert_eq!(app.selected_vod_stream_index, 1);
    assert_eq!(app.vod_streams.len(), 3);
    assert!(!app.search_mode);
    handle_key(&mut app, make_key(KeyCode::Esc)).await;
    assert_eq!(app.current_screen, CurrentScreen::VodStreams);
}

fn setup_live_screen(app: &mut App, stream_count: usize) {
    app.current_screen = CurrentScreen::Streams;
    app.active_pane = Pane::Streams;
    for i in 0..stream_count {
        app.streams
            .push(make_stream(i as u64, &format!("CH {}", i)));
    }
    app.all_streams = app.streams.clone();
    app.selected_stream_index = 0;
    app.stream_list_state.select(Some(0));

    app.categories.push(make_category("ALL", "All"));
    app.selected_category_index = 0;
    app.category_list_state.select(Some(0));
    ensure_areas(app);
}

fn setup_vod_screen(app: &mut App, stream_count: usize) {
    app.current_screen = CurrentScreen::VodStreams;
    app.active_pane = Pane::Streams;
    for i in 0..stream_count {
        app.vod_streams.push(Arc::new(Stream {
            name: format!("Movie {}", i),
            stream_id: FlexId::Number(i as i64),
            stream_type: "movie".to_string(),
            search_name: format!("movie {}", i),
            ..Default::default()
        }));
    }
    app.all_vod_streams = app.vod_streams.clone();
    app.selected_vod_stream_index = 0;
    app.vod_stream_list_state.select(Some(0));
    ensure_areas(app);
}

fn setup_series_screen(app: &mut App, stream_count: usize) {
    app.current_screen = CurrentScreen::SeriesStreams;
    app.active_pane = Pane::Streams;
    for i in 0..stream_count {
        app.series_streams.push(Arc::new(Stream {
            name: format!("Series {}", i),
            stream_id: FlexId::Number(i as i64),
            stream_type: "series".to_string(),
            search_name: format!("series {}", i),
            ..Default::default()
        }));
    }
    app.all_series_streams = app.series_streams.clone();
    app.selected_series_stream_index = 0;
    app.series_stream_list_state.select(Some(0));
    ensure_areas(app);
}

fn setup_global_search(app: &mut App, result_count: usize) {
    app.current_screen = CurrentScreen::GlobalSearch;
    for i in 0..result_count {
        app.global_search_results
            .push(make_stream(i as u64, &format!("Result {}", i)));
    }
    app.selected_stream_index = 0;
    app.global_search_list_state.select(Some(0));
    app.search_mode = false;
    ensure_areas(app);
}

#[tokio::test]
async fn test_pageup_pagedown_live_streams() {
    let mut app = App::new();
    setup_live_screen(&mut app, 100);

    handle_key(&mut app, make_key(KeyCode::PageDown)).await;
    assert!(
        app.selected_stream_index > 1,
        "PageDown should advance selection significantly"
    );

    let after_page_down = app.selected_stream_index;
    handle_key(&mut app, make_key(KeyCode::PageUp)).await;
    assert!(
        app.selected_stream_index < after_page_down,
        "PageUp should move selection backward"
    );
}

#[tokio::test]
async fn test_home_end_live_streams() {
    let mut app = App::new();
    setup_live_screen(&mut app, 100);

    handle_key(&mut app, make_key(KeyCode::End)).await;
    assert_eq!(
        app.selected_stream_index, 99,
        "End should jump to last item"
    );

    handle_key(&mut app, make_key(KeyCode::Home)).await;
    assert_eq!(
        app.selected_stream_index, 0,
        "Home should jump to first item"
    );
}

#[tokio::test]
async fn test_ctrl_d_ctrl_u_live_streams() {
    let mut app = App::new();
    setup_live_screen(&mut app, 100);

    handle_key(
        &mut app,
        make_key_with_mod(KeyCode::Char('d'), KeyModifiers::CONTROL),
    )
    .await;
    let after_ctrl_d = app.selected_stream_index;
    assert!(after_ctrl_d > 0, "Ctrl+D should move down by half page");

    handle_key(
        &mut app,
        make_key_with_mod(KeyCode::Char('u'), KeyModifiers::CONTROL),
    )
    .await;
    assert_eq!(
        app.selected_stream_index, 0,
        "Ctrl+U from position 0 should stay at 0"
    );

    handle_key(
        &mut app,
        make_key_with_mod(KeyCode::Char('d'), KeyModifiers::CONTROL),
    )
    .await;
    let pos1 = app.selected_stream_index;
    handle_key(
        &mut app,
        make_key_with_mod(KeyCode::Char('d'), KeyModifiers::CONTROL),
    )
    .await;
    let pos2 = app.selected_stream_index;
    assert!(pos2 > pos1, "Second Ctrl+D should advance further");

    handle_key(
        &mut app,
        make_key_with_mod(KeyCode::Char('u'), KeyModifiers::CONTROL),
    )
    .await;
    assert!(
        app.selected_stream_index < pos2,
        "Ctrl+U should move back up"
    );
}

#[tokio::test]
async fn test_pageup_pagedown_vod_streams() {
    let mut app = App::new();
    setup_vod_screen(&mut app, 80);

    handle_key(&mut app, make_key(KeyCode::PageDown)).await;
    assert!(
        app.selected_vod_stream_index > 1,
        "PageDown on VOD should advance"
    );

    handle_key(&mut app, make_key(KeyCode::End)).await;
    assert_eq!(
        app.selected_vod_stream_index, 79,
        "End on VOD should jump to last"
    );

    handle_key(&mut app, make_key(KeyCode::Home)).await;
    assert_eq!(
        app.selected_vod_stream_index, 0,
        "Home on VOD should jump to first"
    );
}

#[tokio::test]
async fn test_pageup_pagedown_series_streams() {
    let mut app = App::new();
    setup_series_screen(&mut app, 60);

    handle_key(&mut app, make_key(KeyCode::PageDown)).await;
    assert!(
        app.selected_series_stream_index > 1,
        "PageDown on Series should advance"
    );

    handle_key(&mut app, make_key(KeyCode::End)).await;
    assert_eq!(
        app.selected_series_stream_index, 59,
        "End on Series should jump to last"
    );

    handle_key(&mut app, make_key(KeyCode::Home)).await;
    assert_eq!(
        app.selected_series_stream_index, 0,
        "Home on Series should jump to first"
    );
}

#[tokio::test]
async fn test_pageup_pagedown_global_search() {
    let mut app = App::new();
    setup_global_search(&mut app, 50);

    handle_key(&mut app, make_key(KeyCode::PageDown)).await;
    assert!(
        app.selected_stream_index > 1,
        "PageDown in global search should advance"
    );

    handle_key(&mut app, make_key(KeyCode::Home)).await;
    assert_eq!(
        app.selected_stream_index, 0,
        "Home in global search should jump to first"
    );

    handle_key(&mut app, make_key(KeyCode::End)).await;
    assert_eq!(
        app.selected_stream_index, 49,
        "End in global search should jump to last"
    );
}

#[tokio::test]
async fn test_g_g_vim_style_vod_streams() {
    let mut app = App::new();
    setup_vod_screen(&mut app, 50);

    handle_key(&mut app, make_key(KeyCode::Char('g'))).await;
    assert_eq!(
        app.selected_vod_stream_index, 0,
        "g on VOD streams should jump to top"
    );

    handle_key(&mut app, make_key(KeyCode::Char('j'))).await;
    assert_eq!(app.selected_vod_stream_index, 1, "j should move down one");

    handle_key(&mut app, make_key(KeyCode::Char('G'))).await;
    assert_eq!(
        app.selected_vod_stream_index, 49,
        "G on VOD streams should jump to bottom"
    );
}

#[tokio::test]
async fn test_category_page_navigation_live() {
    let mut app = App::new();
    app.current_screen = CurrentScreen::Categories;
    app.active_pane = Pane::Categories;
    app.grid_cols = 1;
    for i in 0..40 {
        app.categories
            .push(make_category(&i.to_string(), &format!("Cat {}", i)));
    }
    app.selected_category_index = 0;
    app.category_list_state.select(Some(0));
    ensure_areas(&mut app);

    handle_key(&mut app, make_key(KeyCode::PageDown)).await;
    assert!(
        app.selected_category_index > 1,
        "PageDown in categories should advance"
    );

    handle_key(&mut app, make_key(KeyCode::End)).await;
    assert_eq!(
        app.selected_category_index, 39,
        "End in categories should jump to last"
    );

    handle_key(&mut app, make_key(KeyCode::Home)).await;
    assert_eq!(
        app.selected_category_index, 0,
        "Home in categories should jump to first"
    );
}

#[tokio::test]
async fn test_series_episodes_page_navigation() {
    let mut app = App::new();
    app.current_screen = CurrentScreen::SeriesStreams;
    app.active_pane = Pane::Episodes;
    for i in 0..30 {
        app.series_episodes
            .push(matrix_iptv_lib::api::SeriesEpisode {
                id: Some(FlexId::from_number(i as i64)),
                episode_num: i,
                title: Some(format!("Episode {}", i)),
                container_extension: Some("mp4".to_string()),
                info: None,
                season: 1,
                direct_source: String::new(),
            });
    }
    app.selected_series_episode_index = 0;
    app.series_episode_list_state.select(Some(0));
    ensure_areas(&mut app);

    handle_key(&mut app, make_key(KeyCode::PageDown)).await;
    assert!(
        app.selected_series_episode_index > 1,
        "PageDown in episodes should advance"
    );

    handle_key(&mut app, make_key(KeyCode::End)).await;
    assert_eq!(
        app.selected_series_episode_index, 29,
        "End in episodes should jump to last"
    );

    handle_key(&mut app, make_key(KeyCode::Home)).await;
    assert_eq!(
        app.selected_series_episode_index, 0,
        "Home in episodes should jump to first"
    );
}

#[tokio::test]
async fn test_movie_category_loading_cancel_retry_and_error() {
    use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    use matrix_iptv_lib::api::{IptvClient, XtreamClient};
    use matrix_iptv_lib::handlers::{async_actions::finish_movie_load, mouse::handle_mouse_event};
    use ratatui::{backend::TestBackend, Terminal};
    use tokio::{
        io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
        net::{TcpListener, TcpStream},
        time::{timeout, Duration},
    };

    async fn accept(listener: &TcpListener, category: &str) -> TcpStream {
        let (stream, _) = timeout(Duration::from_secs(2), listener.accept()).await.unwrap().unwrap();
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).await.unwrap();
        assert!(line.contains(&format!("action=get_vod_streams&category_id={category}")), "{line}");
        loop {
            line.clear();
            assert_ne!(reader.read_line(&mut line).await.unwrap(), 0);
            if line == "\r\n" {
                return reader.into_inner();
            }
        }
    }

    async fn respond(mut stream: TcpStream, status: &str, body: &str) {
        let response = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()
        );
        stream.write_all(response.as_bytes()).await.unwrap();
    }

    async fn finish(app: &mut App) {
        timeout(Duration::from_secs(2), async {
            while !finish_movie_load(app).await {
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
    }

    let provider = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut app = App::new();
    app.config.processing_modes.clear();
    app.config.playlist_mode = matrix_iptv_lib::config::PlaylistMode::Default;
    app.current_screen = CurrentScreen::VodCategories;
    app.active_pane = Pane::Categories;
    app.category_grid_view = true;
    app.vod_categories = vec![make_category("4", "Movies 4K"), make_category("7", "New Releases")];
    app.all_vod_categories = app.vod_categories.clone();
    app.session.current_client = Some(IptvClient::Xtream(XtreamClient::new(
        format!("http://{}", provider.local_addr().unwrap()), "fixture".into(), "fixture".into(),
    )));
    let mut terminal = Terminal::new(TestBackend::new(120, 28)).unwrap();
    terminal.draw(|f| {
        matrix_iptv_lib::ui::panes::render_categories_pane(
            f, &mut app, f.area(), ratatui::style::Color::Green,
        );
    }).unwrap();
    let buffer = terminal.backend().buffer();
    let (column, row) = (0..28).find_map(|y| {
        (0..=108).find(|&x| {
            (x..x + 12).map(|cell| buffer[(cell, y)].symbol()).collect::<String>()
                .eq_ignore_ascii_case("New Releases")
        }).map(|x| (x, y))
    }).expect("New Releases in the rendered second card");

    let (tx, _rx) = tokio::sync::mpsc::channel(8);
    handle_mouse_event(&mut app, MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: KeyModifiers::empty(),
    }, &tx);
    let canceled = accept(&provider, "7").await;
    handle_key(&mut app, make_key(KeyCode::Enter)).await;
    assert!(timeout(Duration::from_millis(40), provider.accept()).await.is_err());
    assert_eq!(app.current_screen, CurrentScreen::VodCategories);
    assert!(app.session.is_loading_movies());
    terminal.draw(|f| matrix_iptv_lib::ui::ui(f, &mut app)).unwrap();
    let rendered = terminal.backend().buffer().content.iter().map(|cell| cell.symbol()).collect::<String>();
    assert!(rendered.contains("Fetching movies from provider"));

    handle_key(&mut app, make_key(KeyCode::Esc)).await;
    assert!(!app.session.is_loading_movies());
    handle_key(&mut app, make_key(KeyCode::Enter)).await;
    let retry = accept(&provider, "7").await;
    drop(canceled);
    respond(retry, "200 OK", r#"[{"stream_id":1,"name":"Fixture Premiere","category_id":"7"}]"#).await;
    finish(&mut app).await;
    assert_eq!(app.current_screen, CurrentScreen::VodStreams);
    assert_eq!(app.vod_streams[0].name, "Fixture Premiere");
    assert!(app.login_error.is_none());

    handle_key(&mut app, make_key(KeyCode::Esc)).await;
    handle_key(&mut app, make_key(KeyCode::Enter)).await;
    assert_eq!(app.current_screen, CurrentScreen::VodStreams);
    assert_eq!(app.vod_streams[0].name, "Fixture Premiere");
    assert!(timeout(Duration::from_millis(40), provider.accept()).await.is_err());

    handle_key(&mut app, make_key(KeyCode::Esc)).await;
    handle_key(&mut app, make_key(KeyCode::Home)).await;
    handle_key(&mut app, make_key(KeyCode::Enter)).await;
    let failure = accept(&provider, "4").await;
    respond(failure, "503 Service Unavailable", "[]").await;
    finish(&mut app).await;
    assert_eq!(app.current_screen, CurrentScreen::VodCategories);
    let error = app.login_error.as_deref().unwrap();
    assert!(error.contains("Movies 4K") && error.contains("HTTP 503"), "{error}");
}

#[tokio::test]
async fn test_pagedown_does_not_wrap() {
    let mut app = App::new();
    setup_live_screen(&mut app, 100);

    handle_key(&mut app, make_key(KeyCode::End)).await;
    assert_eq!(app.selected_stream_index, 99);

    handle_key(&mut app, make_key(KeyCode::PageDown)).await;
    assert_eq!(
        app.selected_stream_index, 99,
        "PageDown at bottom should not wrap around"
    );

    handle_key(&mut app, make_key(KeyCode::Home)).await;
    handle_key(&mut app, make_key(KeyCode::PageUp)).await;
    assert_eq!(
        app.selected_stream_index, 0,
        "PageUp at top should not wrap around"
    );
}
