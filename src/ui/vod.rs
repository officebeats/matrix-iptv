use crate::app::{App, Pane};
use crate::ui::colors::{DARK_GREEN, SOFT_GREEN, TEXT_DIM, TEXT_PRIMARY, TEXT_SECONDARY};
use crate::ui::utils::visible_window;
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;
use ratatui::{
    layout::{Alignment, Constraint, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Cell, Paragraph, Row, Table, TableState, Wrap},
    Frame,
};

/// Strip provider-prefixed country/region codes from a title.
/// e.g.  "EN| The Arborist"        → "The Arborist"
///        "MULTI-LANG| Iron Man"   → "Iron Man"
///        "No prefix"              → "No prefix"  (unchanged)
fn strip_provider_prefix(title: &str) -> &str {
    if let Some(idx) = title.find('|') {
        // Only strip if the prefix is ≤ 15 chars (avoid stripping mid-title pipes)
        if idx <= 15 {
            return title[idx + 1..].trim();
        }
    }
    title
}

/// Truncate a string to `max_chars` code-units, appending `…` when truncated.
fn truncate_to(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else if max_chars > 1 {
        let truncated: String = s.chars().take(max_chars - 1).collect();
        format!("{}…", truncated)
    } else {
        "…".to_string()
    }
}

// A delimited year is not the same as a bare number in a title ("Blade Runner 2049").
static MOVIE_YEAR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\s+(?:[-–—]\s*(?P<dash>(?:18|19|20)[0-9]{2})|\((?P<paren>(?:18|19|20)[0-9]{2})\)|\[(?P<bracket>(?:18|19|20)[0-9]{2})\])(?P<tags>(?:\s+\[[^\]\r\n]+\])*)\s*$").unwrap()
});

fn movie_title_parts(title: &str) -> (&str, &str, Option<&str>) {
    if let Some(parts) = MOVIE_YEAR.captures(title) {
        let marker = parts.get(0).unwrap();
        let year = ["dash", "paren", "bracket"]
            .into_iter()
            .find_map(|name| parts.name(name).map(|year| year.as_str()));
        let tags = parts.name("tags").map_or("", |tags| tags.as_str());
        (&title[..marker.start()], tags, year)
    } else {
        (title, "", None)
    }
}

fn release_date(info: &Value) -> Option<&str> {
    ["releasedate", "releaseDate", "release_date"].into_iter()
        .filter_map(|key| info.get(key).and_then(Value::as_str))
        .map(str::trim)
        .find(|date| !date.is_empty())
}

fn append_cast<'a>(lines: &mut Vec<Line<'a>>, info: &'a Value) {
    for field in ["cast", "actors"] {
        let values = match info.get(field) {
            Some(value @ Value::String(_)) => std::slice::from_ref(value),
            Some(Value::Array(values)) => values.as_slice(),
            _ => continue,
        };
        let mut names = values.iter().filter_map(Value::as_str)
            .flat_map(|name| name.split([',', ';', '\n']))
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .peekable();
        if names.peek().is_some() {
            lines.push(Line::styled("cast", Style::default().fg(TEXT_SECONDARY)));
            lines.extend(names.map(|name| Line::from(vec![
                Span::styled("• ", Style::default().fg(TEXT_SECONDARY)),
                Span::styled(name, Style::default().fg(TEXT_PRIMARY)),
            ])));
            break;
        }
    }
}

pub fn render_vod_view(f: &mut Frame, app: &mut App, area: Rect) {
    if app.active_pane == Pane::Categories {
        app.vod_details_scroll = None;
        // Categories stage: Full screen categories (Grid or List)
        crate::ui::panes::render_categories_pane(f, app, area, SOFT_GREEN);
    } else {
        // Streams stage: Master-Detail view (Streams | Details)
        let show_detail = area.width >= 80;

        if show_detail {
            let detail_width = 40u16.min(area.width / 2);
            let streams_width = area.width.saturating_sub(detail_width);

            let h_chunks = ratatui::layout::Layout::default()
                .direction(ratatui::layout::Direction::Horizontal)
                .constraints([
                    ratatui::layout::Constraint::Length(streams_width),
                    ratatui::layout::Constraint::Length(detail_width),
                ])
                .split(area);

            render_vod_streams_pane(f, app, h_chunks[0]);
            render_vod_details_pane(f, app, h_chunks[1]);
        } else {
            render_vod_streams_pane(f, app, area);
        }
    }
}

pub fn render_vod_streams_pane(f: &mut Frame, app: &mut App, area: Rect) {
    app.area_streams = area;
    let visible_height = area.height.saturating_sub(3) as usize;
    let (start, end) = visible_window(
        app.selected_vod_stream_index,
        app.vod_streams.len(),
        visible_height,
    );
    let selected = app.selected_vod_stream_index;
    let show_added = area.width >= 55;

    let items: Vec<Row> = app
        .vod_streams
        .iter()
        .enumerate()
        .skip(start)
        .take(end - start)
        .map(|(idx, s)| {
            let parsed_owned;
            let parsed = if let Some(cached) = &s.cached_parsed {
                cached.as_ref()
            } else {
                parsed_owned =
                    crate::parser::parse_stream(&s.name, app.session.provider_timezone.as_deref());
                &parsed_owned
            };
            let (name, tags, named_year) = movie_title_parts(&parsed.display_name);

            // 0. Index Number
            let num_cell = Cell::from(format!("{:>3}", idx + 1)).style(Style::default().fg(TEXT_DIM));

            // 1. Quality Badge
            let (quality_text, quality_color) = match parsed.quality {
                Some(crate::parser::Quality::UHD4K) => ("[4K] ", Color::Rgb(255, 0, 255)),
                Some(crate::parser::Quality::FHD) => ("[FHD]", Color::Rgb(255, 215, 0)),
                Some(crate::parser::Quality::HD) => ("[HD] ", Color::Rgb(0, 255, 255)),
                Some(crate::parser::Quality::SD) => ("[SD] ", Color::White),
                None => ("     ", Color::White),
            };
            let quality_cell = Cell::from(quality_text).style(Style::default().fg(quality_color).add_modifier(Modifier::BOLD));

            // 2. Movie Title
            let is_watched = app
                .config
                .recently_watched
                .iter()
                .any(|(id, _)| id == &s.stream_id.to_string());
            let mut title_spans = Vec::new();
            if is_watched {
                title_spans.push(Span::styled("✓ ", Style::default().fg(crate::ui::colors::SOFT_GREEN)));
            }
            let title_style = Style::default().fg(TEXT_PRIMARY);
            let title = if tags.is_empty() { name.to_owned() } else { format!("{name}{tags}") };
            title_spans.push(Span::styled(title, title_style));
            let title_cell = Cell::from(Line::from(title_spans));

            // Only use metadata already fetched for a focused movie; never fetch per row.
            let year = named_year.or(parsed.year.as_deref()).or_else(|| {
                // The generic stream parser can strip a bracketed year while cleaning the name.
                (parsed.display_name != s.name).then(|| movie_title_parts(&s.name).2).flatten()
            }).or_else(|| {
                let info = app.session.focused.movie.get(&s.stream_id)?.info.as_ref()?;
                let date = release_date(info)?;
                let (year, suffix) = date.split_at_checked(4)?;
                ((suffix.is_empty() || suffix.starts_with('-'))
                    && year.parse::<u16>().is_ok_and(|y| (1800..2100).contains(&y)))
                    .then_some(year)
            });
            let year_cell = Cell::from(year.unwrap_or_default().to_owned())
                .style(Style::default().fg(Color::LightBlue));

            // 4. Rating
            let rating_str = if let Some(rating_f) = s.rating {
                if rating_f > 0.0 {
                    format!("★ {:.1}", rating_f)
                } else {
                    String::new()
                }
            } else {
                String::new()
            };
            let rating_cell = Cell::from(rating_str).style(Style::default().fg(Color::Rgb(255, 200, 80)));

            let mut row = vec![num_cell, quality_cell, title_cell, year_cell, rating_cell];
            if show_added {
                let added = s.added_at().map(|date| date.format("%Y-%m-%d").to_string()).unwrap_or_default();
                row.push(Cell::from(added).style(Style::default().fg(TEXT_SECONDARY)));
            }
            Row::new(row)
        })
        .collect();

    let title = format!(
        "movies · {} / {} · a sort added",
        crate::ui::panes::fmt_count(selected + 1),
        crate::ui::panes::fmt_count(app.vod_streams.len())
    );
    let title = title.as_str();
    let is_active = app.active_pane == Pane::Streams;
    let border_color = if is_active { SOFT_GREEN } else { DARK_GREEN };
    let inner_area =
        crate::ui::common::render_matrix_box_active(f, area, title, border_color, is_active);

    if app.vod_streams.is_empty() {
        let empty_msg = Paragraph::new("No movies found")
            .style(Style::default().fg(TEXT_DIM))
            .alignment(Alignment::Center);
        f.render_widget(empty_msg, inner_area);
        return;
    }

    let mut constraints = vec![
        Constraint::Length(4), // #
        Constraint::Length(6), // QUAL
        Constraint::Fill(3),   // MOVIE TITLE
        Constraint::Length(8), // YEAR
        Constraint::Length(8), // RATING
    ];
    let header_style = Style::default().fg(TEXT_SECONDARY).add_modifier(Modifier::BOLD);
    let mut headers = vec![
        Cell::from("  #").style(header_style),
        Cell::from("QUAL").style(header_style),
        Cell::from("MOVIE TITLE").style(header_style),
        Cell::from("YEAR").style(header_style),
        Cell::from("RATING").style(header_style),
    ];
    if show_added {
        constraints.push(Constraint::Length(10));
        let label = if app.vod_added_newest_first { "ADDED ↓" } else { "ADDED ↑" };
        headers.push(Cell::from(label).style(header_style));
    }
    let header = Row::new(headers).height(1).style(Style::default().fg(TEXT_DIM));

    let table = Table::new(items, constraints)
        .header(header)
        .column_spacing(1)
        .row_highlight_style(crate::ui::panes::list_highlight_style())
        .highlight_symbol("❯ ");

    let mut table_state = TableState::default();
    table_state.select(Some(selected - start));
    f.render_stateful_widget(table, inner_area, &mut table_state);
    crate::ui::panes::render_list_scrollbar(f, inner_area, app.vod_streams.len(), selected);
}

pub fn render_vod_details_pane(f: &mut Frame, app: &mut App, area: Rect) {
    let inner_area = crate::ui::common::render_matrix_box(f, area, "details · shift ↑/↓ scroll", SOFT_GREEN);
    let panel_w = inner_area.width.saturating_sub(1) as usize;

    let mut details_text: Vec<Line> = Vec::new();
    let current_selection = app.vod_streams.get(app.selected_vod_stream_index);
    let selected_id = current_selection.map(|stream| &stream.stream_id);
    if app.vod_details_scroll.as_ref().map(|(id, _)| id) != selected_id {
        app.vod_details_scroll = selected_id.map(|id| (id.clone(), 0));
    }

    if let Some(vod_info) = current_selection
        .and_then(|stream| app.session.focused.movie.get(&stream.stream_id))
    {
        if let Some(info) = &vod_info.info {
            // ── Title ──────────────────────────────────────────────
            let raw_title = info
                .get("name")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or_else(|| vod_info.movie_data.as_ref().and_then(|m| m.name.clone()))
                .unwrap_or_else(|| {
                    current_selection
                        .map(|s| s.name.clone())
                        .unwrap_or_default()
                });

            let mut title = strip_provider_prefix(&raw_title).to_string();

            // Append year from stream name or cache if not already present
            if !title.contains('(') && !title.contains('[') {
                if let Some(stream) = current_selection {
                    if let Some(ref parsed) = stream.cached_parsed {
                        if let Some(ref y) = parsed.year {
                            title.push_str(&format!(" ({})", y));
                        }
                    } else {
                        let re_year = regex::Regex::new(r"[\(\[](19|20)\d{2}[\)\]]").unwrap();
                        if let Some(mat) = re_year.find(&stream.name) {
                            title.push(' ');
                            title.push_str(mat.as_str());
                        }
                    }
                }
            }

            if !title.is_empty() {
                details_text.push(Line::from(vec![ratatui::text::Span::styled(
                    truncate_to(&title, panel_w),
                    Style::default()
                        .fg(TEXT_PRIMARY)
                        .add_modifier(Modifier::BOLD),
                )]));
                details_text.push(Line::from(""));
            }

            // ── Rating ─────────────────────────────────────────────
            if let Some(rating_raw) = info
                .get("rating")
                .and_then(|v| match v {
                    serde_json::Value::String(s) if !s.is_empty() => Some(s.clone()),
                    serde_json::Value::Number(n) => Some(n.to_string()),
                    _ => None,
                })
                .or_else(|| current_selection.and_then(|s| s.rating.map(|r| r.to_string())))
            {
                let rating_val: f64 = rating_raw.parse().unwrap_or(0.0);
                if rating_val > 0.0 {
                    let rating_color = crate::ui::utils::get_rating_color(&rating_raw);
                    let filled = ((rating_val / 2.0).round() as usize).min(5);
                    let empty = 5usize.saturating_sub(filled);
                    let stars = format!("{}{}", "*".repeat(filled), "-".repeat(empty));
                    details_text.push(Line::from(vec![
                        ratatui::text::Span::styled(
                            "rating  ",
                            Style::default().fg(TEXT_SECONDARY),
                        ),
                        ratatui::text::Span::styled(
                            format!("{}/10  {}", rating_raw, stars),
                            Style::default().fg(rating_color),
                        ),
                    ]));
                }
            }

            // ── Runtime ────────────────────────────────────────────
            if let Some(runtime) = info.get("runtime").and_then(|v| match v {
                serde_json::Value::String(s) if !s.is_empty() => Some(s.clone()),
                serde_json::Value::Number(n) => Some(n.to_string()),
                _ => None,
            }) {
                if !runtime.is_empty() && runtime != "0" {
                    details_text.push(Line::from(vec![
                        ratatui::text::Span::styled(
                            "runtime ",
                            Style::default().fg(TEXT_SECONDARY),
                        ),
                        ratatui::text::Span::styled(
                            format!("{} min", runtime),
                            Style::default().fg(TEXT_PRIMARY),
                        ),
                    ]));
                }
            }

            // ── Release date ───────────────────────────────────────
            if let Some(date) = release_date(info) {
                details_text.push(Line::from(vec![
                    Span::styled("released ", Style::default().fg(TEXT_SECONDARY)),
                    Span::styled(date, Style::default().fg(TEXT_PRIMARY)),
                ]));
            }

            // ── Genre ──────────────────────────────────────────────
            if let Some(genre) = info.get("genre").and_then(|v| v.as_str()) {
                if !genre.is_empty() {
                    details_text.push(Line::from(vec![
                        ratatui::text::Span::styled(
                            "genre   ",
                            Style::default().fg(TEXT_SECONDARY),
                        ),
                        ratatui::text::Span::styled(genre, Style::default().fg(TEXT_PRIMARY)),
                    ]));
                }
            }

            // ── Plot ───────────────────────────────────────────────
            if let Some(plot) = info
                .get("plot")
                .and_then(|v| v.as_str())
                .or_else(|| info.get("description").and_then(|v| v.as_str()))
            {
                if !plot.is_empty() {
                    details_text.push(Line::from(""));
                    details_text.push(Line::from(ratatui::text::Span::styled(
                        plot,
                        Style::default().fg(TEXT_SECONDARY),
                    )));
                    details_text.push(Line::from(""));
                }
            }

            append_cast(&mut details_text, info);
        }
    } else if let Some(stream) = current_selection {
        // SNAPPY FALLBACK: Show basic info from cache while loading detailed info
        let (display_name, _) = if let Some(ref parsed) = stream.cached_parsed {
            (parsed.display_name.clone(), parsed.quality)
        } else {
            let p =
                crate::parser::parse_stream(&stream.name, app.session.provider_timezone.as_deref());
            (p.display_name, p.quality)
        };

        details_text.push(Line::from(vec![ratatui::text::Span::styled(
            truncate_to(&display_name, panel_w),
            Style::default()
                .fg(TEXT_PRIMARY)
                .add_modifier(Modifier::BOLD),
        )]));

        if let Some(rating_f) = stream.rating {
            if rating_f > 0.0 {
                let rating_str = format!("{:.1}", rating_f);
                let rating_color = crate::ui::utils::get_rating_color(&rating_str);
                details_text.push(Line::from(vec![
                    ratatui::text::Span::styled("rating  ", Style::default().fg(TEXT_SECONDARY)),
                    ratatui::text::Span::styled(
                        format!("{}/10 (cached)", rating_str),
                        Style::default().fg(rating_color),
                    ),
                ]));
            }
        }

        details_text.push(Line::from(""));
        let status = if app.session.focused.movie.has_answer(&stream.stream_id)
            || !matches!(app.session.current_client, Some(crate::api::IptvClient::Xtream(_)))
            || stream.stream_id.is_null()
        {
            "Extended details unavailable".to_string()
        } else {
            let elapsed = app.session.focused.movie.elapsed(&stream.stream_id).unwrap_or_default();
            format!("Loading extended details · {} elapsed", super::loading::format_duration(elapsed.as_secs()))
        };
        details_text.push(Line::from(ratatui::text::Span::styled(
            status,
            Style::default().fg(TEXT_DIM).add_modifier(Modifier::ITALIC),
        )));
    } else {
        // Empty state: centered prompt
        let empty_y = inner_area.height / 2;
        let empty_area = Rect {
            x: inner_area.x,
            y: inner_area.y + empty_y,
            width: inner_area.width,
            height: 1,
        };
        f.render_widget(
            Paragraph::new("← select a category, then pick a movie")
                .alignment(Alignment::Center)
                .style(Style::default().fg(TEXT_DIM)),
            empty_area,
        );
        return;
    }

    let paragraph = Paragraph::new(details_text).wrap(Wrap { trim: true });
    if let Some((_, offset)) = app.vod_details_scroll.as_mut().filter(|(_, offset)| *offset > 0) {
        let max = paragraph.line_count(inner_area.width).saturating_sub(inner_area.height.into());
        *offset = (*offset).min(u16::try_from(max).unwrap_or(u16::MAX));
        f.render_widget(paragraph.scroll((*offset, 0)), inner_area);
    } else {
        f.render_widget(paragraph, inner_area);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vod_cast_uses_all_names_and_falls_back_to_actors() {
        for (info, expected) in [
            (serde_json::json!({"cast": "Alexis Knapp, Ritchie Coster; Paul Sample\n , Pat Actor"}),
             vec!["cast", "• Alexis Knapp", "• Ritchie Coster", "• Paul Sample", "• Pat Actor"]),
            (serde_json::json!({"cast": " , ", "actors": ["First Actor", "", "Last Actor"]}),
             vec!["cast", "• First Actor", "• Last Actor"]),
        ] {
            let mut lines = Vec::new();
            append_cast(&mut lines, &info);
            assert_eq!(lines.iter().map(|line| line.to_string()).collect::<Vec<_>>(), expected);
        }
    }
}
