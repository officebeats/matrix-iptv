use crate::app::App;
use crate::ui::colors::{MATRIX_GREEN, SOFT_GREEN, TEXT_DIM, TEXT_PRIMARY};
use ratatui::{
    layout::{Alignment, Rect},
    style::Style,
    text::Line,
    widgets::{Clear, Paragraph, Wrap},
    Frame,
};

const SPINNER: &[char] = &['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];

pub(super) fn render(f: &mut Frame, app: &App, area: Rect) {
    use std::sync::atomic::Ordering;

    let spinner = SPINNER[(app.session.loading_tick as usize) % SPINNER.len()];
    let mut lines = Vec::with_capacity(5);
    let title = if let Some(load) = &app.session.movie_load {
        let stage = if load.organizing.load(Ordering::Relaxed) {
            "Organizing movie list"
        } else {
            "Fetching movies from provider"
        };
        lines.push(Line::styled(load.category.category_name.as_str(), Style::default().fg(TEXT_PRIMARY)));
        lines.push(Line::styled(stage, Style::default().fg(MATRIX_GREEN)));
        lines.push(elapsed(spinner, load.started.elapsed().as_secs()));
        "loading movies"
    } else if app.session.state_loading {
        let stage = app.session.loading_message.as_deref().filter(|message| !message.is_empty())
            .unwrap_or("Working on your request…");
        lines.push(Line::styled(stage, Style::default().fg(TEXT_PRIMARY)));
        lines.push(elapsed(spinner, app.session.loading_elapsed().unwrap_or_default().as_secs()));
        let progress = app.session.loading_progress.as_ref();
        let percent = progress.and_then(|progress| {
            (progress.total != 0).then(|| progress.current.saturating_mul(100) / progress.total)
        }).or_else(|| extract_percent(stage)).map(|percent| percent.min(100));
        if let Some(percent) = percent {
            const WIDTH: usize = 16;
            let filled = percent * WIDTH / 100;
            let mut bar = format!("[{}{}] {percent}%", "█".repeat(filled), "░".repeat(WIDTH - filled));
            if let Some(eta) = progress.and_then(|p| p.eta) {
                bar.push_str(" · ETA ");
                bar.push_str(&format_duration(eta.as_secs()));
            }
            lines.push(Line::styled(bar, Style::default().fg(SOFT_GREEN)));
        }
        "loading"
    } else {
        return;
    };
    lines.push(Line::styled("Esc to cancel", Style::default().fg(TEXT_DIM)));

    let width = area.width.min(68);
    let height = area.height.min(9);
    let bounds = Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    );
    f.render_widget(Clear, bounds);
    let inner = crate::ui::common::render_composite_block(f, bounds, Some(title));
    f.render_widget(Paragraph::new(lines).alignment(Alignment::Center).wrap(Wrap { trim: true }), inner);
}

fn elapsed(spinner: char, secs: u64) -> Line<'static> {
    Line::styled(format!("{spinner} {} elapsed", format_duration(secs)), Style::default().fg(MATRIX_GREEN))
}

fn extract_percent(input: &str) -> Option<usize> {
    let prefix = input.split_once('%')?.0.trim_end();
    let start = prefix.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    prefix[start..].parse().ok()
}

pub(super) fn format_duration(secs: u64) -> String {
    if secs >= 60 {
        format!("{}m {}s", secs / 60, secs % 60)
    } else {
        format!("{secs}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};
    use std::time::{Duration, Instant};

    #[test]
    fn home_loading_keeps_stage_elapsed_and_known_progress_visible() {
        let mut app = App::new();
        app.session.state_loading = true;
        app.session.loading_message = Some("Reading live channel list: 27%".to_owned());
        app.session.loading_started = Some(Instant::now() - Duration::from_secs(3));
        let mut terminal = Terminal::new(TestBackend::new(100, 28)).unwrap();
        terminal.draw(|frame| crate::ui::ui(frame, &mut app)).unwrap();
        let text: String = terminal.backend().buffer().content.iter().map(|cell| cell.symbol()).collect();
        assert!(text.contains("Reading live channel list: 27%"));
        assert!(text.contains("3s elapsed"));
        assert!(text.contains("████░"), "known progress should fill the bar");
    }
}
