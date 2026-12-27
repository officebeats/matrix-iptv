//! End-to-end search UX flows through the real key handler.
//! No terminal needed: drives `handle_key_event` against an `App` with
//! synthetic data and asserts what the user would see.
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyEventState, KeyModifiers};
use matrix_iptv_lib::api::{Category, Stream};
use matrix_iptv_lib::app::{App, CurrentScreen, Pane};
use matrix_iptv_lib::config::PlaylistMode;
use matrix_iptv_lib::flex_id::FlexId;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn make_key(code: KeyCode) -> KeyEvent {
    KeyEvent {
        code,
        modifiers: KeyModifiers::empty(),
        kind: KeyEventKind::Press,
        state: KeyEventState::empty(),
    }
}

fn make_stream(id: u64, name: &str) -> Arc<Stream> {
    Arc::new(Stream {
        name: name.to_string(),
        stream_id: FlexId::Number(id as i64),
        search_name: name.to_lowercase(),
        is_american: true,
        ..Default::default()
    })
}

fn make_category(id: &str, name: &str) -> Arc<Category> {
    Arc::new(Category {
        category_id: id.to_string(),
        category_name: name.to_string(),
        search_name: name.to_lowercase(),
        parent_id: FlexId::Number(0),
        is_american: true,
        ..Default::default()
    })
}

async fn handle_key(app: &mut App, key: KeyEvent) {
    let (tx, _rx) = tokio::sync::mpsc::channel(32);
    let player = matrix_iptv_lib::player::Player::new();
    let _ = matrix_iptv_lib::handlers::input::handle_key_event(app, key, &tx, &player).await;
}

fn expire_debounce(app: &mut App) {
    app.search_state.debounce_timer = Some(Instant::now() - Duration::from_secs(1));
}

/// Typing letters in a list jumps the selection without filtering,
/// dead keys are dropped, Esc clears the buffer.
#[tokio::test]
async fn test_typeahead_jump_flow() {
    let mut app = App::new();
    app.config.playlist_mode = PlaylistMode::Default;
    app.all_categories = vec![
        make_category("1", "Sports"),
        make_category("2", "News"),
        make_category("3", "Movies"),
    ];
    app.categories = app.all_categories.clone();
    app.current_screen = CurrentScreen::Categories;
    app.active_pane = Pane::Categories;

    // 'n' jumps to News, list untouched, buffer visible for the header.
    handle_key(&mut app, make_key(KeyCode::Char('n'))).await;
    assert_eq!(app.selected_category_index, 1);
    assert_eq!(app.categories.len(), 3);
    assert_eq!(app.typeahead, "n");

    // 'z' matches nothing: dropped, selection keeps last good position.
    handle_key(&mut app, make_key(KeyCode::Char('z'))).await;
    assert_eq!(app.typeahead, "n");
    assert_eq!(app.selected_category_index, 1);

    // Esc clears the buffer.
    handle_key(&mut app, make_key(KeyCode::Esc)).await;
    assert!(app.typeahead.is_empty());
}

/// `/` filters with a debounce, Enter keeps the filter, `/` restores.
#[tokio::test]
async fn test_slash_filter_debounce_flow() {
    let mut app = App::new();
    app.config.playlist_mode = PlaylistMode::Default;
    app.all_streams = vec![
        make_stream(1, "ESPN US"),
        make_stream(2, "CNN"),
        make_stream(3, "BBC World"),
    ];
    app.current_screen = CurrentScreen::Streams;
    app.active_pane = Pane::Streams;
    app.update_search();
    assert_eq!(app.streams.len(), 3);

    // '/' opens scoped filter mode.
    handle_key(&mut app, make_key(KeyCode::Char('/'))).await;
    assert!(app.search_mode);

    // Typing only arms the debounce timer; nothing filters yet.
    for ch in "espn".chars() {
        handle_key(&mut app, make_key(KeyCode::Char(ch))).await;
    }
    assert_eq!(app.streams.len(), 3);

    // Debounce expiry applies the filter.
    expire_debounce(&mut app);
    assert!(app.flush_search_if_due());
    assert_eq!(app.streams.len(), 1);
    assert_eq!(app.streams[0].name, "ESPN US");

    // Enter confirms: input mode exits, filter persists.
    handle_key(&mut app, make_key(KeyCode::Enter)).await;
    assert!(!app.search_mode);
    assert_eq!(app.streams.len(), 1);

    // '/' reopens filter mode with a cleared query: full list returns.
    handle_key(&mut app, make_key(KeyCode::Char('/'))).await;
    assert!(app.search_mode);
    assert_eq!(app.streams.len(), 3);

    // Esc clears the query and restores the list.
    for ch in "cnn".chars() {
        handle_key(&mut app, make_key(KeyCode::Char(ch))).await;
    }
    expire_debounce(&mut app);
    assert!(app.flush_search_if_due());
    assert_eq!(app.streams.len(), 1);
    handle_key(&mut app, make_key(KeyCode::Esc)).await;
    assert!(!app.search_mode);
    assert_eq!(app.streams.len(), 3);
}

/// A query in the Categories pane previews whole-library matches.
#[tokio::test]
async fn test_categories_cross_pane_preview_flow() {
    let mut app = App::new();
    app.config.playlist_mode = PlaylistMode::Default;
    app.global_all_streams = vec![make_stream(1, "ESPN US"), make_stream(2, "CNN")];
    app.all_streams = app.global_all_streams.clone();
    app.all_categories = vec![make_category("ALL", "All Channels")];
    app.categories = app.all_categories.clone();
    app.current_screen = CurrentScreen::Categories;
    app.active_pane = Pane::Categories;

    // Empty query mirrors the selected category's streams.
    app.update_search();
    assert_eq!(app.streams.len(), 2);

    // A query searches the whole library from the Categories pane.
    app.search_mode = true;
    app.search_state.query = "espn".to_string();
    app.update_search();
    assert_eq!(app.streams.len(), 1);
    assert_eq!(app.streams[0].name, "ESPN US");
}
