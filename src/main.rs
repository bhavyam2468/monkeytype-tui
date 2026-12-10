mod effects;
mod engine;
mod storage;
mod themes;
mod ui;
mod words;

use std::env;
use std::io::{self, IsTerminal};
use std::process::Command;
use std::time::{Duration, Instant};

use clap::{Parser, ValueEnum};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;

use crate::effects::CursorEffects;
use crate::engine::{
    CharOutcome, Mode, TestConfig, TestResult, TypingEngine, TIME_OPTIONS, WORD_OPTIONS,
};
use crate::storage::{load_settings, load_stats, record_result, save_settings, AnimSettings};
use crate::themes::{build_theme_list, dms_colors_mtime, find_theme_index, load_dms_theme, Theme};
use crate::ui::{compute_caret_screen_pos, config_item_labels, draw, AppViewState};

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliMode {
    Time,
    Words,
    Quote,
}

#[derive(Parser, Debug)]
#[command(
    name = "monkeytype-tui",
    version,
    about = "A fast, minimalist terminal typing test with cursor animations and DMS theme sync"
)]
struct Cli {
    /// Test mode
    #[arg(short, long, value_enum, default_value_t = CliMode::Time)]
    mode: CliMode,
    /// Test length in seconds for time mode (15, 30, 60, 120)
    #[arg(short, long, default_value_t = 30, value_parser = parse_time)]
    time: u64,
    /// Word count for words mode (10, 25, 50, 100)
    #[arg(short, long, default_value_t = 25, value_parser = parse_words)]
    words: usize,
    /// Add punctuation and capitals (time and words modes)
    #[arg(short, long)]
    punctuation: bool,
    /// Mix in numbers (time and words modes)
    #[arg(short, long)]
    numbers: bool,
    /// Color theme: dms_sync, serika_dark, catppuccin, dracula, nord, gruvbox, matrix
    #[arg(long, default_value = "dms_sync")]
    theme: String,
    /// Print personal bests and exit
    #[arg(long)]
    stats: bool,
}

fn main() -> io::Result<()> {
    let cli = Cli::parse();

    if cli.stats {
        let stats = load_stats(None);
        println!("Tests completed: {}", stats.tests_completed);
        if !stats.personal_bests.is_empty() {
            println!("\nPersonal Bests:");
            let mut entries: Vec<_> = stats.personal_bests.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            for (k, v) in entries {
                println!("  {:<20} {:>6.1} wpm  ({:.1}% acc)", k, v.wpm, v.accuracy);
            }
        }
        return Ok(());
    }

    // If double-clicked from a GUI file manager (no TTY attached), auto-launch inside a terminal
    if (!io::stdin().is_terminal() || !io::stdout().is_terminal())
        && env::var_os("MONKEYTYPE_TUI_SPAWNED").is_none()
        && try_relaunch_in_terminal()
    {
        return Ok(());
    }
    if !io::stdout().is_terminal() {
        eprintln!("monkeytype-tui needs an interactive terminal (stdout is not a TTY)");
        std::process::exit(1);
    }

    let themes = build_theme_list();
    let Some(initial_theme_idx) = find_theme_index(&themes, &cli.theme) else {
        let names: Vec<&str> = themes.iter().map(|t| t.name.as_ref()).collect();
        eprintln!(
            "unknown theme '{}'. available: {}",
            cli.theme,
            names.join(", ")
        );
        std::process::exit(2);
    };

    let config = TestConfig {
        mode: match cli.mode {
            CliMode::Time => Mode::Time,
            CliMode::Words => Mode::Words,
            CliMode::Quote => Mode::Quote,
        },
        duration_secs: cli.time,
        word_count: cli.words,
        punctuation: cli.punctuation,
        numbers: cli.numbers,
    };

    // Put the terminal back if anything panics, otherwise the shell is left
    // in raw mode on the alternate screen and the panic message is lost.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen, crossterm::cursor::Show);
        default_hook(info);
    }));

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let res = run_app(&mut terminal, config, themes, initial_theme_idx);

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    res
}

fn parse_time(s: &str) -> Result<u64, String> {
    let v: u64 = s.parse().map_err(|_| format!("'{s}' is not a number"))?;
    if TIME_OPTIONS.contains(&v) {
        Ok(v)
    } else {
        Err(format!("must be one of {TIME_OPTIONS:?}"))
    }
}

fn parse_words(s: &str) -> Result<usize, String> {
    let v: usize = s.parse().map_err(|_| format!("'{s}' is not a number"))?;
    if WORD_OPTIONS.contains(&v) {
        Ok(v)
    } else {
        Err(format!("must be one of {WORD_OPTIONS:?}"))
    }
}

#[cfg(unix)]
fn try_relaunch_in_terminal() -> bool {
    // Only try to open a terminal window when there is a graphical session.
    // Without this, running over ssh or with output piped would spawn a
    // terminal that can't open (or open one on someone else's screen) and
    // exit silently.
    if cfg!(target_os = "linux")
        && env::var_os("DISPLAY").is_none()
        && env::var_os("WAYLAND_DISPLAY").is_none()
    {
        return false;
    }
    let Ok(exe) = env::current_exe() else {
        return false;
    };
    let args: Vec<String> = env::args().skip(1).collect();

    let mut candidates: Vec<String> = Vec::new();
    if let Ok(term) = env::var("TERMINAL") {
        if !term.trim().is_empty() {
            candidates.push(term);
        }
    }
    for term in [
        "kitty",
        "ghostty",
        "alacritty",
        "wezterm",
        "foot",
        "gnome-terminal",
        "konsole",
        "xfce4-terminal",
        "xterm",
        "x-terminal-emulator",
    ] {
        candidates.push(term.to_string());
    }

    for term in candidates {
        let mut cmd = Command::new(&term);
        cmd.env("MONKEYTYPE_TUI_SPAWNED", "1");
        match term.as_str() {
            "kitty" => {
                cmd.args(["--class", "monkeytype-tui", "--title", "Monkeytype"]);
                cmd.arg(&exe).args(&args);
            }
            "gnome-terminal" => {
                cmd.arg("--").arg(&exe).args(&args);
            }
            "wezterm" => {
                cmd.args(["start", "--"]).arg(&exe).args(&args);
            }
            _ => {
                cmd.arg("-e").arg(&exe).args(&args);
            }
        }
        if cmd.spawn().is_ok() {
            return true;
        }
    }
    false
}

#[cfg(not(unix))]
fn try_relaunch_in_terminal() -> bool {
    false
}

fn run_app(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    config: TestConfig,
    mut themes: Vec<Theme>,
    mut theme_idx: usize,
) -> io::Result<()> {
    let mut engine = TypingEngine::new(config);
    let mut effects = CursorEffects::new();
    let mut stats = load_stats(None);
    let mut settings = load_settings();

    let mut last_dms_mtime = dms_colors_mtime();
    let mut last_dms_check = Instant::now();

    let mut fade_from: Option<Theme> = None;
    let mut fade_started: Option<Instant> = None;
    let mut active_rendered_theme = themes[theme_idx].clone();

    let mut config_mode = false;
    let mut config_cursor = 0usize;
    let mut settings_open = false;
    let mut settings_cursor = 0usize;

    let mut last_result: Option<TestResult> = None;
    let mut last_is_pb = false;
    let mut result_shown_at: Option<Instant> = None;
    let mut recorded_current = false;

    let app_start = Instant::now();
    let mut last_frame = Instant::now();

    let start_theme_fade = |from_theme: &Theme,
                            enabled: bool,
                            fade_from: &mut Option<Theme>,
                            fade_started: &mut Option<Instant>| {
        if enabled {
            *fade_from = Some(from_theme.clone());
            *fade_started = Some(Instant::now());
        } else {
            *fade_from = None;
            *fade_started = None;
        }
    };

    loop {
        let now = Instant::now();
        let dt = now.duration_since(last_frame);
        last_frame = now;

        let size = terminal.size()?;
        let area = ratatui::layout::Rect::new(0, 0, size.width, size.height);

        // Live-sync with DMS theme changes every ~1s
        if now.duration_since(last_dms_check) >= Duration::from_secs(1) {
            last_dms_check = now;
            let cur_mtime = dms_colors_mtime();
            if cur_mtime != last_dms_mtime {
                last_dms_mtime = cur_mtime;
                if let Some(dms_theme) = load_dms_theme() {
                    let was_on_dms = themes[theme_idx].name == "dms_sync";
                    if was_on_dms {
                        start_theme_fade(
                            &active_rendered_theme,
                            settings.theme_fade,
                            &mut fade_from,
                            &mut fade_started,
                        );
                    }
                    if let Some(pos) = themes.iter().position(|t| t.name == "dms_sync") {
                        themes[pos] = dms_theme;
                    } else {
                        themes.insert(0, dms_theme);
                        theme_idx += 1;
                    }
                }
            }
        }

        // Compute cross-faded theme if transitioning
        active_rendered_theme = if let (Some(ref from), Some(started)) = (&fade_from, fade_started)
        {
            let t = (started.elapsed().as_secs_f32() / 0.26).clamp(0.0, 1.0);
            if t >= 1.0 {
                fade_from = None;
                fade_started = None;
                themes[theme_idx].clone()
            } else {
                from.lerp(&themes[theme_idx], t)
            }
        } else {
            themes[theme_idx].clone()
        };

        // A test can end here (time ran out) or in the key handler below (last
        // word typed). Either way it gets recorded once, before the next draw.
        engine.tick(dt);
        if engine.finished && !recorded_current {
            let res = engine.result();
            last_is_pb = record_result(&res, None);
            stats = load_stats(None);
            last_result = Some(res);
            result_shown_at = Some(Instant::now());
            recorded_current = true;
            config_mode = false;
            if last_is_pb && settings.combo_aura {
                effects.spawn_pb_confetti(area.width, area.height);
            }
        }

        let nudge = effects.typo_nudge_offset(settings.typo_nudge);
        let (cx, cy) = compute_caret_screen_pos(&engine, area, nudge);
        effects.update(cx, cy, area.width, area.height, dt.as_secs_f32(), &settings);

        terminal.draw(|frame| {
            let mut view = AppViewState {
                engine: &engine,
                theme: &active_rendered_theme,
                effects: &mut effects,
                stats: &stats,
                settings: &settings,
                config_mode,
                config_cursor,
                settings_open,
                settings_cursor,
                last_result: last_result.as_ref(),
                last_is_pb,
                result_shown_at,
                anim_clock: now.duration_since(app_start).as_secs_f64(),
            };
            draw(frame, &mut view);
        })?;

        if event::poll(Duration::from_millis(16))? {
            if let Event::Key(key) = event::read()? {
                if key.kind == KeyEventKind::Release {
                    continue;
                }

                // Ctrl+C quits anywhere
                if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                    break;
                }

                // Global F3 -> toggle Settings modal
                if key.code == KeyCode::F(3) {
                    settings_open = !settings_open;
                    continue;
                }

                // Global F2 or Alt+T -> cycle theme
                if key.code == KeyCode::F(2)
                    || (key.modifiers.contains(KeyModifiers::ALT)
                        && matches!(key.code, KeyCode::Char('t') | KeyCode::Char('T')))
                {
                    start_theme_fade(
                        &active_rendered_theme,
                        settings.theme_fade,
                        &mut fade_from,
                        &mut fade_started,
                    );
                    theme_idx = (theme_idx + 1) % themes.len();
                    continue;
                }

                // Settings modal input
                if settings_open {
                    match key.code {
                        KeyCode::Esc | KeyCode::Tab | KeyCode::Char('q') | KeyCode::Char('Q') => {
                            settings_open = false;
                        }
                        KeyCode::Up | KeyCode::Char('k') => {
                            settings_cursor =
                                (settings_cursor + AnimSettings::COUNT - 1) % AnimSettings::COUNT;
                        }
                        KeyCode::Down | KeyCode::Char('j') => {
                            settings_cursor = (settings_cursor + 1) % AnimSettings::COUNT;
                        }
                        KeyCode::Enter | KeyCode::Char(' ') => {
                            settings.toggle(settings_cursor);
                            save_settings(&settings);
                        }
                        KeyCode::Char('a') | KeyCode::Char('A') => {
                            settings.set_all_animations(true);
                            save_settings(&settings);
                        }
                        KeyCode::Char('n') | KeyCode::Char('N') => {
                            settings.set_all_animations(false);
                            save_settings(&settings);
                        }
                        _ => {}
                    }
                    continue;
                }

                // Global Ctrl+K -> cycle software caret style
                if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('k') {
                    effects.caret_style = effects.caret_style.next();
                    continue;
                }

                // Global Ctrl+L -> toggle software RGB trail
                if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('l') {
                    settings.soft_trail = !settings.soft_trail;
                    save_settings(&settings);
                    continue;
                }

                // Global Ctrl+R -> repeat same words
                if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('r') {
                    engine.reset(false);
                    effects.reset_positions(settings.restart_scramble);
                    last_result = None;
                    last_is_pb = false;
                    result_shown_at = None;
                    recorded_current = false;
                    config_mode = false;
                    continue;
                }

                if engine.finished {
                    match key.code {
                        KeyCode::Tab | KeyCode::Enter => {
                            engine.reset(true);
                            effects.reset_positions(settings.restart_scramble);
                            last_result = None;
                            last_is_pb = false;
                            result_shown_at = None;
                            recorded_current = false;
                        }
                        KeyCode::Esc => break,
                        _ => {}
                    }
                    continue;
                }

                if config_mode {
                    let labels = config_item_labels(&engine, &themes[theme_idx], &settings);
                    let len = labels.len();
                    config_cursor = config_cursor.min(len.saturating_sub(1));
                    match key.code {
                        KeyCode::Esc | KeyCode::Tab => config_mode = false,
                        KeyCode::Char('q') | KeyCode::Char('Q') => break,
                        KeyCode::Left | KeyCode::Char('h') => {
                            config_cursor = (config_cursor + len - 1) % len;
                        }
                        KeyCode::Right | KeyCode::Char('l') => {
                            config_cursor = (config_cursor + 1) % len;
                        }
                        KeyCode::Enter | KeyCode::Char(' ') => {
                            let label = labels[config_cursor].0.as_str();
                            if label == "settings" {
                                settings_open = true;
                                config_mode = false;
                            } else {
                                if label.starts_with("theme:") {
                                    start_theme_fade(
                                        &active_rendered_theme,
                                        settings.theme_fade,
                                        &mut fade_from,
                                        &mut fade_started,
                                    );
                                }
                                apply_config_action(
                                    label,
                                    &mut engine,
                                    &mut effects,
                                    &settings,
                                    &mut theme_idx,
                                    themes.len(),
                                );
                                last_result = None;
                                last_is_pb = false;
                                recorded_current = false;
                            }
                        }
                        _ => {}
                    }
                    continue;
                }

                // Typing mode
                match key.code {
                    KeyCode::Tab => {
                        engine.reset(true);
                        effects.reset_positions(settings.restart_scramble);
                        last_result = None;
                        last_is_pb = false;
                        recorded_current = false;
                    }
                    KeyCode::Esc => {
                        config_mode = true;
                        config_cursor = 0;
                    }
                    KeyCode::Backspace => {
                        if key.modifiers.contains(KeyModifiers::CONTROL)
                            || key.modifiers.contains(KeyModifiers::ALT)
                        {
                            engine.handle_delete_word();
                        } else {
                            engine.handle_backspace();
                        }
                    }
                    KeyCode::Char('w') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        engine.handle_delete_word();
                    }
                    KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                        let (pre_x, pre_y) = compute_caret_screen_pos(&engine, area, nudge);
                        match engine.handle_char(ch) {
                            CharOutcome::Correct => {
                                effects.trigger_keystroke(pre_x, pre_y, false, false, &settings);
                            }
                            CharOutcome::Error => {
                                effects.trigger_keystroke(pre_x, pre_y, true, false, &settings);
                            }
                            CharOutcome::WordCompleted { clean } => {
                                effects.trigger_keystroke(pre_x, pre_y, !clean, clean, &settings);
                            }
                            CharOutcome::Ignored => {}
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    Ok(())
}

fn apply_config_action(
    label: &str,
    engine: &mut TypingEngine,
    effects: &mut CursorEffects,
    settings: &AnimSettings,
    theme_idx: &mut usize,
    theme_count: usize,
) {
    match label {
        "@ punct" => {
            engine.config.punctuation = !engine.config.punctuation;
            engine.reset(true);
            effects.reset_positions(settings.restart_scramble);
        }
        "# nums" => {
            engine.config.numbers = !engine.config.numbers;
            engine.reset(true);
            effects.reset_positions(settings.restart_scramble);
        }
        "time" => {
            engine.config.mode = Mode::Time;
            engine.reset(true);
            effects.reset_positions(settings.restart_scramble);
        }
        "words" => {
            engine.config.mode = Mode::Words;
            engine.reset(true);
            effects.reset_positions(settings.restart_scramble);
        }
        "quote" => {
            engine.config.mode = Mode::Quote;
            engine.reset(true);
            effects.reset_positions(settings.restart_scramble);
        }
        s if s.starts_with("theme:") => {
            *theme_idx = (*theme_idx + 1) % theme_count;
        }
        num_str => {
            if let Ok(val) = num_str.parse::<u64>() {
                match engine.config.mode {
                    Mode::Time => engine.config.duration_secs = val,
                    Mode::Words => engine.config.word_count = val as usize,
                    Mode::Quote => {}
                }
                engine.reset(true);
                effects.reset_positions(settings.restart_scramble);
            }
        }
    }
}
