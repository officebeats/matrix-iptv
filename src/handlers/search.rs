use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::time::{Duration, Instant};

use crate::app::{App, CurrentScreen, Pane};

pub(crate) const TYPEAHEAD_IDLE: Duration = Duration::from_millis(900);

pub(crate) fn words(query: &str) -> Vec<&str> {
    query.split(|ch: char| !ch.is_alphanumeric()).filter(|word| !word.is_empty()).collect()
}

pub(crate) fn title_rank(title: &str, query: &str, words: &[&str]) -> Option<u8> {
    if title == query {
        Some(0)
    } else if title.starts_with(query) {
        Some(1)
    } else if title.contains(query) {
        Some(2)
    } else if words.len() > 1 && words.iter().all(|word| title.contains(word)) {
        Some(3)
    } else {
        None
    }
}

fn best_match<'a>(names: impl Iterator<Item = &'a str>, query: &str) -> Option<usize> {
    let words = words(query);
    let mut best = None;
    for (idx, name) in names.enumerate() {
        if let Some(rank) = title_rank(name, query, &words) {
            if rank == 0 {
                return Some(idx);
            }
            if best.is_none_or(|(_, current)| rank < current) {
                best = Some((idx, rank));
            }
        }
    }
    best.map(|(idx, _)| idx)
}

fn best_unindexed<'a>(names: impl Iterator<Item = &'a str>, query: &str) -> Option<usize> {
    let words = words(query);
    names.enumerate()
        .filter_map(|(idx, name)| title_rank(&name.to_lowercase(), query, &words).map(|rank| (rank, idx)))
        .min().map(|(_, idx)| idx)
}

/// Move only a selection. Category loading remains an explicit Enter action.
pub(super) fn handle_typeahead(app: &mut App, key: KeyEvent) -> bool {
    use CurrentScreen::*;
    let shortcuts = match (&app.current_screen, app.active_pane) {
        (Home, _) => "nedxsSjk",
        (Categories | Streams, Pane::Categories | Pane::Streams) => "fjkhlgGvxC",
        (VodCategories | SeriesCategories, _) => "fjkhlgG",
        (VodStreams, _) => "afjkhlgG",
        (SeriesStreams, Pane::Categories | Pane::Streams | Pane::Episodes) => "fjkhl",
        (GlobalSearch, _) => "fjk",
        (SportsDashboard, Pane::Streams) => "hjkl",
        _ => {
            app.typeahead.clear();
            return false;
        }
    };

    let continuing = !app.typeahead.is_empty()
        && app.typeahead_last_key.is_some_and(|at| at.elapsed() < TYPEAHEAD_IDLE);
    let exclusive = key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER);
    let ch = match key.code {
        KeyCode::Char(ch) if !exclusive && (ch.is_alphabetic() || (continuing && !ch.is_control() && ch != '/')) => ch,
        KeyCode::Esc if continuing => {
            app.typeahead.clear();
            return true;
        }
        _ => {
            app.typeahead.clear();
            return false;
        }
    };
    if !continuing {
        app.typeahead.clear();
        if shortcuts.contains(ch) || "qQrRmM".contains(ch) {
            return false;
        }
    }
    app.typeahead.extend(ch.to_lowercase());
    app.typeahead_last_key = Some(Instant::now());
    // Owned: arms pop dead chars off the buffer below, which needs a
    // mutable borrow the old &str view into the buffer would block.
    // Buffer only ever holds lowercase (see extend above).
    let query: String = app.typeahead.trim_end().to_owned();
    let query = query.as_str();

    // Vimium rule: a keystroke that matches nothing is dropped from the
    // buffer instead of accumulating on a dead prefix. Selection keeps
    // its last good position; the buffer self-heals on the next key.
    macro_rules! jump_or_drop {
        ($pick:expr, $go:expr) => {
            if let Some(idx) = $pick {
                $go(idx);
            } else {
                app.typeahead.pop();
            }
        };
    }

    match (&app.current_screen, app.active_pane) {
        (Home, _) => {
            jump_or_drop!(
                best_unindexed(app.config.accounts.iter().map(|a| a.name.as_str()), query),
                |idx: usize| {
                    app.session.selected_account_index = idx;
                    app.account_list_state.select(Some(idx));
                }
            );
        }
        (Categories | Streams, Pane::Categories) => {
            jump_or_drop!(
                best_match(app.categories.iter().map(|c| c.search_name.as_str()), query),
                |idx: usize| {
                    app.selected_category_index = idx;
                    app.category_list_state.select(Some(idx));
                }
            );
        }
        (VodCategories, _) => {
            jump_or_drop!(
                best_match(app.vod_categories.iter().map(|c| c.search_name.as_str()), query),
                |idx: usize| {
                    app.selected_vod_category_index = idx;
                    app.vod_category_list_state.select(Some(idx));
                }
            );
        }
        (SeriesCategories, _) | (SeriesStreams, Pane::Categories) => {
            jump_or_drop!(
                best_match(app.series_categories.iter().map(|c| c.search_name.as_str()), query),
                |idx: usize| {
                    app.selected_series_category_index = idx;
                    app.series_category_list_state.select(Some(idx));
                }
            );
        }
        (Categories | Streams, Pane::Streams) => {
            jump_or_drop!(
                best_match(app.streams.iter().map(|s| s.search_name.as_str()), query),
                |idx: usize| app.jump_to_stream(idx)
            );
        }
        (VodStreams, _) => {
            jump_or_drop!(
                best_match(app.vod_streams.iter().map(|s| s.search_name.as_str()), query),
                |idx: usize| app.jump_to_vod_stream(idx)
            );
        }
        (SeriesStreams, Pane::Streams) => {
            jump_or_drop!(
                best_match(app.series_streams.iter().map(|s| s.search_name.as_str()), query),
                |idx: usize| app.jump_to_series_stream(idx)
            );
        }
        (SeriesStreams, Pane::Episodes) => {
            jump_or_drop!(
                best_unindexed(app.series_episodes.iter().map(|ep| ep.title.as_deref().unwrap_or_default()), query),
                |idx: usize| {
                    app.selected_series_episode_index = idx;
                    app.series_episode_list_state.select(Some(idx));
                }
            );
        }
        (GlobalSearch, _) => {
            jump_or_drop!(
                best_match(app.global_search_results.iter().map(|s| s.search_name.as_str()), query),
                |idx: usize| app.jump_to_global_search_result(idx)
            );
        }
        (SportsDashboard, Pane::Streams) => {
            let found = best_unindexed(app.sports_matches.iter().map(|entry| entry.title.as_str()), query);
            if let Some(idx) = found.filter(|idx| app.sports_list_state.selected() != Some(*idx)) {
                app.sports_list_state.select(Some(idx));
                app.current_sports_streams.clear();
            } else if found.is_none() {
                app.typeahead.pop();
            }
        }
        _ => unreachable!(),
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::Category;
    use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyEventState, KeyModifiers};
    use std::sync::Arc;

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent {
            code,
            modifiers: KeyModifiers::empty(),
            kind: KeyEventKind::Press,
            state: KeyEventState::empty(),
        }
    }

    fn test_app_with_categories() -> App {
        let mut app = App::new();
        app.current_screen = CurrentScreen::Categories;
        app.active_pane = Pane::Categories;
        let mk = |name: &str, search: &str| {
            Arc::new(Category {
                category_id: name.to_string(),
                category_name: name.to_string(),
                search_name: search.to_string(),
                ..Default::default()
            })
        };
        app.all_categories = vec![mk("Sports", "sports"), mk("News", "news")];
        app.categories = app.all_categories.clone();
        app
    }

    #[test]
    fn typeahead_moves_selection_on_match() {
        let mut app = test_app_with_categories();
        assert!(handle_typeahead(&mut app, press(KeyCode::Char('n'))));
        assert_eq!(app.typeahead, "n");
        assert_eq!(app.selected_category_index, 1);
    }

    #[test]
    fn typeahead_drops_char_that_matches_nothing() {
        let mut app = test_app_with_categories();
        assert!(handle_typeahead(&mut app, press(KeyCode::Char('s'))));
        assert_eq!(app.typeahead, "s");
        assert_eq!(app.selected_category_index, 0);
        // "sz" matches neither category: the dead char is dropped,
        // selection keeps its last good position.
        assert!(handle_typeahead(&mut app, press(KeyCode::Char('z'))));
        assert_eq!(app.typeahead, "s");
        assert_eq!(app.selected_category_index, 0);
    }

    #[test]
    fn typeahead_esc_clears_buffer() {
        let mut app = test_app_with_categories();
        assert!(handle_typeahead(&mut app, press(KeyCode::Char('s'))));
        assert_eq!(app.typeahead, "s");
        assert!(handle_typeahead(&mut app, press(KeyCode::Esc)));
        assert!(app.typeahead.is_empty());
    }
}
