#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api;
mod app;
mod config;
mod deck;
mod discord;
mod engine;
mod model;
mod net;
mod player;
mod ui;
mod views;

use std::{borrow::Cow, sync::Arc};

use app::Riffle;
use deck::{Deck, Mode};
use gpui::{prelude::*, *};
use ui::t;

macro_rules! icons {
    ($($n:literal)*) => { &[$(($n, include_bytes!(concat!("../assets/icons/", $n, ".svg")) as &[u8])),*] };
}
static ICONS: &[(&str, &[u8])] = icons!("play" "play-fill" "pause-fill" "skip-back-fill" "skip-forward-fill" "shuffle" "repeat" "repeat-1" "infinity" "volume-2" "volume-1" "volume-x" "heart" "heart-fill" "thumbs-down" "search" "house" "compass" "radio" "library" "list-music" "mic-vocal" "disc-3" "music" "user-round" "settings" "chevron-left" "chevron-right" "chevron-down" "x" "plus" "ellipsis" "list-start" "list-end" "link" "picture-in-picture-2" "log-in" "log-out" "moon" "refresh-cw" "square" "minus" "loader-circle" "video" "trending-up");

struct Assets;
impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        if path == "logo.png" {
            return Ok(Some(Cow::Borrowed(include_bytes!("../assets/logo.png"))));
        }
        let name = path.strip_prefix("icons/").and_then(|p| p.strip_suffix(".svg"));
        Ok(name.and_then(|n| ICONS.iter().find(|i| i.0 == n)).map(|i| Cow::Borrowed(i.1)))
    }
    fn list(&self, _: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(vec![])
    }
}

/// Thin root: keeps the heavy page cached while the player redraws.
struct Shell {
    app: Entity<Riffle>,
    bar: Entity<Deck>,
    queue: Entity<Deck>,
    full: Entity<Deck>,
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = t(cx);
        let open = self.app.read(cx).now_open;
        let overlays = self.app.update(cx, |a, cx| a.overlays(window, cx));
        let (focus, keys) = (self.app.read(cx).focus.clone(), self.app.clone());
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(t.bg)
            .text_color(t.text)
            .font_family("Figtree")
            .track_focus(&focus)
            .on_key_down(move |e, window, cx| keys.update(cx, |a, cx| a.key(e, window, cx)))
            .map(|d| {
                if open {
                    return d.child(self.full.clone());
                }
                let page = AnyView::from(self.app.clone()).cached(StyleRefinement::default().flex_1().min_w_0().h_full());
                let queue = self.app.read(cx).queue_open;
                d.child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .child(page)
                        .when(queue, |d| d.child(div().absolute().top(px(deck::TOP_H)).bottom_0().right_0().child(self.queue.clone()))),
                )
                .child(self.bar.clone())
            })
            .children(overlays)
    }
}

pub fn toggle_mini(app: &Entity<Riffle>, cx: &mut App) {
    if let Some(h) = app.update(cx, |a, _| a.mini.take()) {
        cx.defer(move |cx| {
            let _ = h.update(cx, |_, window, _| window.remove_window());
        });
        return;
    }
    let app = app.clone();
    cx.defer(move |cx| {
        let area = cx.primary_display().map(|d| d.bounds()).unwrap_or_default();
        let s = size(px(420.), px(132.));
        let origin = point(area.right() - s.width - px(24.), area.bottom() - s.height - px(72.));
        let owner = app.clone();
        let w = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, s))),
                titlebar: None,
                kind: WindowKind::PopUp,
                is_resizable: false,
                focus: false,
                ..Default::default()
            },
            |window, cx| cx.new(|cx| Deck::new(owner, Mode::Mini, window, cx)),
        );
        cx.spawn(async move |cx| {
            if let Ok(w) = w.await {
                app.update(cx, |a, _| a.mini = Some(w.into()));
            }
        })
        .detach();
    });
}

/// Debug builds only: runs commands from the file named by RIFFLE_REMOTE.
#[cfg(debug_assertions)]
fn debug_remote(app: &Entity<Riffle>, window: &mut Window, cx: &mut App) {
    let Some(path) = std::env::var_os("RIFFLE_REMOTE") else { return };
    let app = app.clone();
    window
        .spawn(cx, async move |cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(200)).await;
                let Ok(text) = std::fs::read_to_string(&path) else { continue };
                let _ = std::fs::remove_file(&path);
                for line in text.lines().map(str::to_string) {
                    let app = app.clone();
                    let _ = cx.update(move |window, cx| app.update(cx, |a, cx| a.debug_command(&line, window, cx)));
                }
            }
        })
        .detach();
}

/// Two copies would fight over the same WebView2 profile and settings, so a second one
/// brings the first to the front and quits.
fn already_running() -> bool {
    use windows::Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
        System::Threading::CreateMutexW,
        UI::WindowsAndMessaging::{FindWindowW, IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow},
    };
    use windows::core::{HSTRING, w};
    // One copy per data folder; backslashes are not allowed in mutex names.
    let name = format!("Riffle-{}", config::data_dir().to_string_lossy().to_lowercase().replace('\\', "/"));
    unsafe {
        // The handle is kept on purpose: Windows releases it when the process ends.
        if CreateMutexW(None, false, &HSTRING::from(name)).is_err() || GetLastError() != ERROR_ALREADY_EXISTS {
            return false;
        }
        // "Zed::Window" is the class name GPUI gives its windows.
        if let Ok(h) = FindWindowW(w!("Zed::Window"), w!("Riffle")) {
            if IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            let _ = SetForegroundWindow(h);
        }
    }
    true
}

/// Ties child processes to this one: if Riffle crashes, Windows also ends its WebView2,
/// which would otherwise keep the profile locked and break the next start.
/// On a normal exit `kill` is turned off so WebView2 can save the sign-in and close by itself.
fn tie_children(job: Option<windows::Win32::Foundation::HANDLE>, kill: bool) -> Option<windows::Win32::Foundation::HANDLE> {
    use windows::Win32::System::{JobObjects::*, Threading::GetCurrentProcess};
    unsafe {
        let new = job.is_none();
        let job = job.or_else(|| CreateJobObjectW(None, windows::core::PCWSTR::null()).ok())?;
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        if kill {
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        }
        let size = size_of_val(&info) as u32;
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const info).cast(), size).ok()?;
        if new {
            AssignProcessToJobObject(job, GetCurrentProcess()).ok()?;
        }
        Some(job)
    }
}

fn main() {
    if already_running() {
        return;
    }
    let job = tie_children(None, true);
    let config = config::Config::load();
    let (engine, events) = engine::Engine::start(config.country.clone());
    gpui_platform::application().with_assets(Assets).with_http_client(Arc::new(net::Http::new())).run(move |cx| {
        gpui_component::init(cx);
        app::apply_theme(&config, cx);
        let fonts: [&'static [u8]; 7] = [
            include_bytes!("../assets/fonts/Bricolage-600.ttf"),
            include_bytes!("../assets/fonts/Bricolage-700.ttf"),
            include_bytes!("../assets/fonts/Bricolage-800.ttf"),
            include_bytes!("../assets/fonts/Figtree-400.ttf"),
            include_bytes!("../assets/fonts/Figtree-500.ttf"),
            include_bytes!("../assets/fonts/Figtree-600.ttf"),
            include_bytes!("../assets/fonts/Figtree-700.ttf"),
        ];
        if let Err(e) = cx.text_system().add_fonts(fonts.into_iter().map(Cow::Borrowed).collect()) {
            eprintln!("fonts: {e}");
        }
        let opts = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(px(1360.), px(900.)), cx)),
            titlebar: Some(TitlebarOptions { title: Some("Riffle".into()), appears_transparent: true, ..Default::default() }),
            window_min_size: Some(size(px(1000.), px(680.))),
            app_id: Some("Riffle".into()),
            ..Default::default()
        };
        cx.open_window(opts, move |window, cx| {
            let app = cx.new(|cx| Riffle::new(engine, events, config, window, cx));
            let focus = app.read(cx).focus.clone();
            window.focus(&focus, cx);
            let closing = app.clone();
            window.on_window_should_close(cx, move |_, cx| {
                closing.update(cx, |a, cx| a.save_session(cx));
                cx.quit();
                true
            });
            #[cfg(debug_assertions)]
            debug_remote(&app, window, cx);
            let bar = cx.new(|cx| Deck::new(app.clone(), Mode::Bar, window, cx));
            let queue = cx.new(|cx| Deck::new(app.clone(), Mode::Queue, window, cx));
            let full = cx.new(|cx| Deck::new(app.clone(), Mode::Full, window, cx));
            let shell = cx.new(|cx| {
                cx.observe(&app, |_, _, cx| cx.notify()).detach();
                Shell { app, bar, queue, full }
            });
            cx.new(|cx| gpui_component::Root::new(shell, window, cx))
        })
        .detach_and_log_err(cx);
    });
    // The WebView thread never returns on its own.
    if job.is_some() {
        tie_children(job, false);
    }
    std::process::exit(0);
}
