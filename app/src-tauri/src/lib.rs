//! copyIT, the app: windows, the command line, and the commands its pages
//! call. The copying itself is in the `copyit-core` crate.

mod history;
mod i18n;
mod jobs;
mod platform;
mod settings;

use copyit_core::{Item, JobSpec, Mode};
use i18n::Lang;
use jobs::{Jobs, Stage};
use serde::Serialize;
use settings::Settings;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::window::{Effect, EffectsBuilder};
use tauri::{AppHandle, Emitter, Manager, Theme, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

pub struct App {
    pub data_dir: PathBuf,
    pub portable: bool,
    settings: Mutex<Settings>,
    pub history: history::History,
    pub jobs: Jobs,
}

impl App {
    pub fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }
}

type Res<T> = Result<T, String>;

fn app_state(app: &AppHandle) -> tauri::State<'_, App> {
    app.state::<App>()
}

// ------------------------------------------------------------------ windows

const WIDTH: f64 = 620.0;

/// Opens a page in its own window, or brings it forward if it is open.
fn open(
    app: &AppHandle,
    label: &str,
    query: &str,
    size: (f64, f64),
    resizable_width: bool,
) -> Res<WebviewWindow> {
    if let Some(w) = app.get_webview_window(label) {
        let _ = w.unminimize();
        let _ = w.set_focus();
        return Ok(w);
    }
    let settings = app_state(app).settings();
    let url = WebviewUrl::App(format!("index.html?{query}").into());
    let mut b = WebviewWindowBuilder::new(app, label, url)
        .title("copyIT")
        .inner_size(size.0, size.1)
        .min_inner_size(if resizable_width { 640.0 } else { WIDTH }, 360.0)
        .decorations(false)
        .shadow(true)
        .transparent(true)
        .visible(false)
        .theme(theme_of(&settings));
    if !resizable_width {
        b = b.max_inner_size(WIDTH, 4000.0);
    }
    if settings.transparent {
        b = b.effects(effects(&settings));
    }
    let w = match b.build() {
        Ok(w) => w,
        Err(e) => {
            let msg = format!("could not open the {label} window: {e}");
            eprintln!("{msg}");
            return Err(msg);
        }
    };
    let _ = w.show();
    let _ = w.set_focus();
    Ok(w)
}

fn theme_of(settings: &Settings) -> Option<Theme> {
    match settings.theme.as_str() {
        "light" => Some(Theme::Light),
        "dark" => Some(Theme::Dark),
        _ => None,
    }
}

fn effects(settings: &Settings) -> tauri::utils::config::WindowEffectsConfig {
    let effect = if platform::is_win11() {
        match settings.theme.as_str() {
            "dark" => Effect::MicaDark,
            "light" => Effect::MicaLight,
            _ => Effect::Mica,
        }
    } else {
        Effect::Acrylic
    };
    EffectsBuilder::new().effect(effect).build()
}

fn open_home(app: &AppHandle) -> Res<()> {
    open(app, "home", "view=home", (WIDTH, 560.0), false).map(|_| ())
}

fn open_settings(app: &AppHandle) -> Res<()> {
    open(app, "settings", "view=settings", (860.0, 620.0), true).map(|_| ())
}

fn open_history(app: &AppHandle) -> Res<()> {
    open(app, "history", "view=history", (WIDTH, 600.0), false).map(|_| ())
}

fn open_job(app: &AppHandle, entry: &jobs::Entry) -> Res<()> {
    open(
        app,
        &entry.label(),
        &format!("view=job&id={}", entry.id),
        (WIDTH, 640.0),
        false,
    )
    .map(|_| ())
}

/// Without a window, the app would keep running unseen.
fn exit_if_idle(app: &AppHandle) {
    if app.webview_windows().is_empty() && jobs::running_count(&app_state(app).jobs) == 0 {
        app.exit(0);
    }
}

fn message(app: &AppHandle, text: &str) {
    let handle = app.clone();
    app.dialog()
        .message(text)
        .title("copyIT")
        .kind(MessageDialogKind::Info)
        .show(move |_| exit_if_idle(&handle));
}

// ------------------------------------------------------------- command line

#[derive(Debug, PartialEq)]
enum Cli {
    Home,
    Settings,
    History,
    Resume,
    /// Copy or move straight into a folder.
    Run {
        mode: Mode,
        sources: Vec<PathBuf>,
        dest: PathBuf,
    },
    /// Paste what is on the clipboard into a folder.
    Paste {
        dest: PathBuf,
        force_move: bool,
    },
    /// Pick a destination for these files.
    To {
        mode: Mode,
        sources: Vec<PathBuf>,
    },
}

fn parse(args: &[String], cwd: &Path) -> Result<Cli, String> {
    let abs = |s: &str| {
        let p = PathBuf::from(s.trim_end_matches('"'));
        if p.is_absolute() {
            p
        } else {
            cwd.join(p)
        }
    };
    let rest = &args[1.min(args.len())..];
    let Some(cmd) = rest.first() else {
        return Ok(Cli::Home);
    };
    let tail = &rest[1..];
    Ok(match cmd.as_str() {
        "new" | "home" => Cli::Home,
        "settings" => Cli::Settings,
        "history" => Cli::History,
        "--resume" => Cli::Resume,
        "copy" | "move" => {
            let mode = if cmd == "copy" {
                Mode::Copy
            } else {
                Mode::Move
            };
            let to = tail
                .iter()
                .position(|a| a == "--to")
                .ok_or("missing --to <folder>")?;
            let dest = tail.get(to + 1).ok_or("missing folder after --to")?;
            let sources: Vec<PathBuf> = tail[..to]
                .iter()
                .chain(&tail[to + 2..])
                .map(|s| abs(s))
                .collect();
            if sources.is_empty() {
                return Err("nothing to copy".into());
            }
            Cli::Run {
                mode,
                sources,
                dest: abs(dest),
            }
        }
        "paste" => {
            let force_move = tail.iter().any(|a| a == "--move");
            let dest = tail
                .iter()
                .find(|a| *a != "--move")
                .ok_or("missing folder")?;
            Cli::Paste {
                dest: abs(dest),
                force_move,
            }
        }
        "copy-to" | "move-to" => Cli::To {
            mode: if cmd == "copy-to" {
                Mode::Copy
            } else {
                Mode::Move
            },
            sources: tail.iter().map(|s| abs(s)).collect(),
        },
        "--help" | "-h" | "help" => return Err(USAGE.into()),
        // Files dropped on copyit.exe arrive as plain paths.
        _ => Cli::To {
            mode: Mode::Copy,
            sources: rest.iter().map(|s| abs(s)).collect(),
        },
    })
}

const USAGE: &str = "copyit copy <files or folders…> --to <folder>\n\
copyit move <files or folders…> --to <folder>\n\
copyit paste [--move] <folder>\n\
copyit copy-to <files…>   (pick the destination in a window)";

fn handle(app: &AppHandle, args: Vec<String>, cwd: PathBuf) -> Res<()> {
    let cli = match parse(&args, &cwd) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            message(app, &e);
            return Ok(());
        }
    };
    let state = app_state(app);
    match cli {
        Cli::Home => open_home(app),
        Cli::Settings => open_settings(app),
        Cli::History => open_history(app),
        Cli::Resume => {
            if jobs::interrupted(&state.data_dir).is_empty() {
                exit_if_idle(app);
            }
            Ok(())
        }
        Cli::Run {
            mode,
            sources,
            dest,
        } => start(app, mode, sources, dest),
        Cli::To { mode, sources } => {
            let joined = state.jobs.join_recent_confirm(app, mode, &sources);
            let created = joined.is_none();
            let entry = joined.unwrap_or_else(|| {
                state
                    .jobs
                    .create(Stage::Confirm, mode, sources, None, &state.settings())
            });
            if let Err(e) = open_job(app, &entry) {
                if created {
                    state.jobs.remove(entry.id);
                }
                return Err(e);
            }
            Ok(())
        }
        Cli::Paste { dest, force_move } => {
            let lang = Lang::resolve(&state.settings().lang);
            let Some((sources, cut)) = platform::clipboard_files() else {
                message(app, i18n::nothing_copied(lang));
                return Ok(());
            };
            if force_move {
                return start(app, Mode::Move, sources, dest);
            }
            match (cut, state.settings().after_cut.as_str()) {
                (true, "move") => start(app, Mode::Move, sources, dest),
                (true, "copy") | (false, _) => start(app, Mode::Copy, sources, dest),
                (true, _) => {
                    let entry = state.jobs.create(
                        Stage::Cut,
                        Mode::Move,
                        sources,
                        Some(dest),
                        &state.settings(),
                    );
                    if let Err(e) = open_job(app, &entry) {
                        state.jobs.remove(entry.id);
                        return Err(e);
                    }
                    Ok(())
                }
            }
        }
    }
}

fn handle_cli(app: &AppHandle, args: Vec<String>, cwd: PathBuf) {
    if let Err(e) = handle(app, args, cwd) {
        eprintln!("{e}");
        message(app, &e);
    }
}

fn start(app: &AppHandle, mode: Mode, sources: Vec<PathBuf>, dest: PathBuf) -> Res<()> {
    let state = app_state(app);
    state.jobs.ensure_launchable()?;
    remember(app, &dest);
    let spec = jobs::spec_for(app, &sources, &dest, mode);
    let entry = state
        .jobs
        .create(Stage::Waiting, mode, sources, Some(dest), &state.settings());
    if let Err(e) = open_job(app, &entry) {
        state.jobs.remove(entry.id);
        return Err(e);
    }
    if let Err(e) = jobs::launch(app, entry.clone(), spec, None, jobs::LaunchFrom::New) {
        state.jobs.remove(entry.id);
        return Err(e);
    }
    Ok(())
}

fn remember(app: &AppHandle, dest: &Path) {
    let state = app_state(app);
    let mut updated = state.settings();
    updated.remember_place(dest);
    match updated.save(&state.data_dir) {
        Ok(()) => {
            *state.settings.lock().unwrap() = updated.clone();
            let _ = app.emit("settings", &updated);
        }
        Err(e) => eprintln!("could not save the recent places: {e}"),
    }
}

// ----------------------------------------------------------------- commands

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Boot {
    settings: Settings,
    version: String,
    win11: bool,
    portable: bool,
    platform: &'static str,
    accent: Option<(String, String)>,
    interrupted: Vec<Interrupted>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Interrupted {
    id: u64,
    started: u64,
    dest: String,
    mode: Mode,
    files_total: u64,
    files_done: u64,
    bytes_total: u64,
}

#[tauri::command]
async fn boot(app: AppHandle) -> Res<Boot> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app_state(&app);
        let interrupted = jobs::interrupted(&state.data_dir)
            .into_iter()
            .map(|(s, done)| Interrupted {
                id: s.id,
                started: s.started,
                dest: s.dest,
                mode: s.spec.mode,
                files_total: s.files_total,
                files_done: done,
                bytes_total: s.bytes_total,
            })
            .collect();
        Boot {
            settings: state.settings(),
            version: app.package_info().version.to_string(),
            win11: platform::is_win11(),
            portable: state.portable,
            platform: std::env::consts::OS,
            accent: platform::accent(),
            interrupted,
        }
    })
    .await
    .map_err(|e| format!("could not load the app state: {e}"))
}

#[tauri::command]
async fn settings_set(app: AppHandle, settings: Settings) -> Res<()> {
    tauri::async_runtime::spawn_blocking(move || -> Res<()> {
        let state = app_state(&app);
        let old = state.settings();
        let lang = Lang::resolve(&settings.lang);
        let theme_changed = old.theme != settings.theme;
        settings.save(&state.data_dir).map_err(|e| e.to_string())?;
        if !state.portable
            && (old.context_menu != settings.context_menu || old.lang != settings.lang)
        {
            if let Err(e) = platform::set_context_menu(settings.context_menu, lang) {
                let msg = match old.save(&state.data_dir) {
                    Ok(()) => e.to_string(),
                    Err(r) => format!("{e}; could not restore the previous settings: {r}"),
                };
                return Err(msg);
            }
        }
        *state.settings.lock().unwrap() = settings.clone();
        if old.lang != settings.lang {
            platform::set_jump_list(lang);
        }
        if theme_changed {
            let theme = theme_of(&settings);
            for w in app.webview_windows().values() {
                let _ = w.set_theme(theme);
            }
        }
        if old.transparent != settings.transparent || (theme_changed && settings.transparent) {
            for w in app.webview_windows().values() {
                let _ = w.set_effects(settings.transparent.then(|| effects(&settings)));
            }
        }
        let _ = app.emit("settings", &settings);
        Ok(())
    })
    .await
    .map_err(|e| format!("could not save the settings: {e}"))?
}

#[tauri::command]
async fn open_page(app: AppHandle, page: String) -> Res<()> {
    match page.as_str() {
        "settings" => open_settings(&app),
        "history" => open_history(&app),
        _ => open_home(&app),
    }
}

#[derive(Serialize)]
struct Stat {
    files: u64,
    bytes: u64,
    /// Counting stopped early (a very large folder): the numbers are "at least".
    partial: bool,
}

/// Counts files and bytes for the confirm step, for at most two seconds.
#[tauri::command]
async fn stat_paths(paths: Vec<String>) -> Stat {
    tauri::async_runtime::spawn_blocking(move || {
        let end = Instant::now() + Duration::from_secs(2);
        let mut st = Stat {
            files: 0,
            bytes: 0,
            partial: false,
        };
        let mut stack: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        while let Some(p) = stack.pop() {
            if Instant::now() > end {
                st.partial = true;
                break;
            }
            let Ok(m) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if m.is_dir() {
                if let Ok(rd) = std::fs::read_dir(&p) {
                    stack.extend(rd.flatten().map(|e| e.path()));
                }
            } else {
                st.files += 1;
                st.bytes += m.len();
            }
        }
        st
    })
    .await
    .unwrap_or(Stat {
        files: 0,
        bytes: 0,
        partial: true,
    })
}

/// Starts a job from the home screen: a new job window opens.
#[tauri::command]
async fn job_new(app: AppHandle, sources: Vec<String>, dest: String, mode: Mode) -> Res<()> {
    start(
        &app,
        mode,
        sources.into_iter().map(PathBuf::from).collect(),
        PathBuf::from(dest),
    )
}

/// Starts the job of a window in the confirm or cut stage.
#[tauri::command]
fn job_start(app: AppHandle, id: u64, dest: String, mode: Mode, dont_ask: bool) -> Res<()> {
    let state = app_state(&app);
    state.jobs.ensure_launchable()?;
    let entry = state.jobs.get(id).ok_or("no such job")?;
    if dont_ask {
        let mut updated = state.settings();
        updated.after_cut = if mode == Mode::Move {
            "move".into()
        } else {
            "copy".into()
        };
        updated
            .save(&state.data_dir)
            .map_err(|e| format!("could not save the settings: {e}"))?;
        *state.settings.lock().unwrap() = updated.clone();
        let _ = app.emit("settings", &updated);
    }
    let dest = PathBuf::from(dest);
    remember(&app, &dest);
    let sources = jobs::poll(&entry)
        .sources
        .into_iter()
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    let spec = jobs::spec_for(&app, &sources, &dest, mode);
    jobs::launch(&app, entry, spec, None, jobs::LaunchFrom::Start)?;
    Ok(())
}

#[tauri::command]
fn job_poll(app: AppHandle, id: u64) -> Res<jobs::Poll> {
    let entry = app_state(&app).jobs.get(id).ok_or("no such job")?;
    Ok(jobs::poll(&entry))
}

#[tauri::command]
fn job_control(
    app: AppHandle,
    id: u64,
    action: String,
    index: Option<usize>,
    on: Option<bool>,
    value: Option<String>,
) -> Res<()> {
    let entry = app_state(&app).jobs.get(id).ok_or("no such job")?;
    let job = jobs::job_of(&entry);
    match action.as_str() {
        "pause" => job.ok_or("not running")?.pause(),
        "resume" => job.ok_or("not running")?.resume(),
        "skip" => job.ok_or("not running")?.skip(index.ok_or("index")?),
        "cancel" => jobs::cancel(&entry),
        "verify" => jobs::set_verify(&entry, on.unwrap_or(true)),
        "when_done" => jobs::set_when_done(&entry, value.unwrap_or_default()),
        _ => return Err("unknown action".into()),
    }
    Ok(())
}

#[tauri::command]
fn job_answer(app: AppHandle, id: u64, seq: u64, answer: serde_json::Value) -> Res<()> {
    let entry = app_state(&app).jobs.get(id).ok_or("no such job")?;
    jobs::answer(&entry, seq, answer);
    Ok(())
}

/// Tries the failed files again in the same window: all, or one (`src`).
#[tauri::command]
fn job_retry(app: AppHandle, id: u64, src: Option<String>) -> Res<()> {
    app_state(&app).jobs.ensure_launchable()?;
    let entry = app_state(&app).jobs.get(id).ok_or("no such job")?;
    let items = jobs::retry_items(&entry, src.as_deref());
    if items.is_empty() {
        return Err("there are no failed files to retry".into());
    }
    let mode = jobs::poll(&entry).mode;
    let s = app_state(&app).settings();
    let word = i18n::copy_word(Lang::resolve(&s.lang));
    let spec = JobSpec {
        items,
        mode,
        options: s.options(word),
        done: Default::default(),
    };
    jobs::launch(&app, entry, spec, None, jobs::LaunchFrom::Retry)?;
    Ok(())
}

/// The window closed: forget the job once it is over.
#[tauri::command]
fn job_forget(app: AppHandle, id: u64) {
    app_state(&app).jobs.remove(id);
}

#[tauri::command]
fn shutdown_abort(app: AppHandle, id: u64) -> Res<()> {
    let result = platform::shutdown(false);
    if let Some(e) = app_state(&app).jobs.get(id) {
        jobs::abort_shutdown(&e);
    }
    result.map_err(|e| {
        eprintln!("{e}");
        e
    })
}

#[tauri::command]
fn open_folder(path: String) {
    platform::open_folder(Path::new(&path));
}

/// Opens copyIT's own pages on GitHub in the browser; nothing else.
#[tauri::command]
fn open_url(url: String) {
    if url.starts_with("https://github.com/saeedoo09/copyit") {
        platform::open_folder(Path::new(&url));
    }
}

/// Whether a copy is running: updates wait until none is.
#[tauri::command]
fn jobs_running(app: AppHandle) -> bool {
    jobs::running_count(&app_state(&app).jobs) > 0
}

/// Claims the updater gate if no job is waiting, running, or confirming.
#[tauri::command]
fn update_begin(app: AppHandle) -> bool {
    app_state(&app).jobs.begin_update()
}

/// Releases the updater gate when the update failed or was cancelled.
#[tauri::command]
fn update_release(app: AppHandle) {
    app_state(&app).jobs.release_update();
}

#[tauri::command]
fn history_list(app: AppHandle) -> Vec<history::Entry> {
    app_state(&app).history.list()
}

#[tauri::command]
fn history_clear(app: AppHandle) {
    app_state(&app).history.clear();
}

#[tauri::command]
async fn history_repeat(app: AppHandle, id: u64) -> Res<()> {
    let state = app_state(&app);
    state.jobs.ensure_launchable()?;
    let h = state.history.get(id).ok_or("not in history")?;
    let s = state.settings();
    let word = i18n::copy_word(Lang::resolve(&s.lang));
    let items: Vec<Item> = h.items.clone();
    let spec = JobSpec {
        items,
        mode: h.mode,
        options: s.options(word),
        done: Default::default(),
    };
    let entry = state.jobs.create(
        Stage::Waiting,
        h.mode,
        vec![],
        Some(PathBuf::from(&h.dest)),
        &s,
    );
    if let Err(e) = open_job(&app, &entry) {
        state.jobs.remove(entry.id);
        return Err(e);
    }
    if let Err(e) = jobs::launch(&app, entry.clone(), spec, None, jobs::LaunchFrom::New) {
        state.jobs.remove(entry.id);
        return Err(e);
    }
    Ok(())
}

#[tauri::command]
async fn resume_start(app: AppHandle, id: u64) -> Res<()> {
    let state = app_state(&app);
    state.jobs.ensure_launchable()?;
    let data_dir = state.data_dir.clone();
    let saved = tauri::async_runtime::spawn_blocking(move || {
        let (saved, _) = jobs::interrupted(&data_dir)
            .into_iter()
            .find(|(s, _)| s.id == id)?;
        jobs::discard(&data_dir, id);
        Some(saved)
    })
    .await
    .map_err(|e| format!("could not read the interrupted job: {e}"))?
    .ok_or("already resumed")?;
    let entry = state.jobs.create(
        Stage::Waiting,
        saved.spec.mode,
        vec![],
        Some(PathBuf::from(&saved.dest)),
        &state.settings(),
    );
    if let Err(e) = open_job(&app, &entry) {
        state.jobs.remove(entry.id);
        return Err(e);
    }
    if let Err(e) = jobs::launch(
        &app,
        entry.clone(),
        saved.spec,
        Some((saved.id, saved.started)),
        jobs::LaunchFrom::New,
    ) {
        state.jobs.remove(entry.id);
        return Err(e);
    }
    Ok(())
}

#[tauri::command]
fn resume_discard(app: AppHandle, id: u64) {
    jobs::discard(&app_state(&app).data_dir, id);
}

// --------------------------------------------------------------------- run

/// The installer's calls: `--register` adds the right-click menu after
/// setup, `--unregister` takes everything out of the registry before
/// uninstalling. Neither opens a window.
fn installer_call(arg: Option<&str>) -> bool {
    let on = match arg {
        Some("--register") => true,
        Some("--unregister") => false,
        _ => return false,
    };
    if on && platform::portable_data_dir().is_some() {
        return true;
    }
    // The same folder Tauri's app_data_dir() gives, without starting Tauri.
    let settings = std::env::var_os("APPDATA")
        .map(|d| Settings::load(&PathBuf::from(d).join(IDENTIFIER)))
        .unwrap_or_default();
    let _ = platform::set_context_menu(on && settings.context_menu, Lang::resolve(&settings.lang));
    if !on {
        platform::set_run_once(false);
    }
    true
}

const IDENTIFIER: &str = "io.github.saeedoo09.copyit";

pub fn run() {
    if installer_call(std::env::args().nth(1).as_deref()) {
        return;
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            let app = app.clone();
            std::thread::spawn(move || {
                handle_cli(&app, args, PathBuf::from(cwd));
            });
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            let handle = app.handle().clone();
            let portable_dir = platform::portable_data_dir();
            let data_dir = match &portable_dir {
                Some(d) => d.clone(),
                None => app.path().app_data_dir()?,
            };
            std::fs::create_dir_all(&data_dir)?;
            let settings = Settings::load(&data_dir);
            let lang = Lang::resolve(&settings.lang);
            if portable_dir.is_none() {
                // Written on every start, so the menu follows the program
                // after an update or a move.
                let _ = platform::set_context_menu(settings.context_menu, lang);
            }
            platform::set_jump_list(lang);
            app.manage(App {
                history: history::History::load(&data_dir),
                portable: portable_dir.is_some(),
                data_dir,
                settings: Mutex::new(settings),
                jobs: Jobs::default(),
            });

            let args: Vec<String> = std::env::args().collect();
            let cwd = std::env::current_dir().unwrap_or_default();
            let interrupted = !jobs::interrupted(&app_state(&handle).data_dir).is_empty();
            if interrupted {
                // The home screen shows the resume prompt.
                if let Err(e) = open_home(&handle) {
                    eprintln!("{e}");
                    message(&handle, &e);
                }
                if args.get(1).map(String::as_str) != Some("--resume") && args.len() > 1 {
                    handle_cli(&handle, args, cwd);
                }
            } else {
                handle_cli(&handle, args, cwd);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            boot,
            settings_set,
            open_page,
            stat_paths,
            job_new,
            job_start,
            job_poll,
            job_control,
            job_answer,
            job_retry,
            job_forget,
            shutdown_abort,
            open_folder,
            open_url,
            jobs_running,
            update_begin,
            update_release,
            history_list,
            history_clear,
            history_repeat,
            resume_start,
            resume_discard,
        ])
        .run(tauri::generate_context!())
        .expect("copyIT failed to start");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(v: &[&str]) -> Vec<String> {
        std::iter::once("copyit")
            .chain(v.iter().copied())
            .map(String::from)
            .collect()
    }

    #[test]
    fn command_line() {
        let cwd = Path::new("/work");
        assert_eq!(parse(&a(&[]), cwd).unwrap(), Cli::Home);
        assert_eq!(
            parse(&a(&["copy", "a.txt", "/x/b", "--to", "/dest"]), cwd).unwrap(),
            Cli::Run {
                mode: Mode::Copy,
                sources: vec!["/work/a.txt".into(), "/x/b".into()],
                dest: "/dest".into()
            }
        );
        assert_eq!(
            parse(&a(&["paste", "--move", "/d"]), cwd).unwrap(),
            Cli::Paste {
                dest: "/d".into(),
                force_move: true
            }
        );
        assert_eq!(
            parse(&a(&["/x/dropped.txt"]), cwd).unwrap(),
            Cli::To {
                mode: Mode::Copy,
                sources: vec!["/x/dropped.txt".into()]
            }
        );
        assert!(parse(&a(&["copy", "a"]), cwd).is_err());
    }
}
