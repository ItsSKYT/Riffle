//! Application state: navigation, engine events and every user action.

use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use futures::{StreamExt, channel::mpsc::UnboundedReceiver};
use gpui::{prelude::*, *};
use gpui_component::input::{InputEvent, InputState};
use serde_json::{Value, json};

use crate::{
    api::{self, Layout, Route, Section, Tab},
    config::Config,
    discord::{self, Discord},
    engine::{Engine, EngineEvent},
    model::{Item, Kind},
    player::Player,
    ui::{ArtStyle, Theme},
};

#[derive(Clone, Copy, PartialEq)]
pub enum Row {
    Hero,
    Welcome,
    Title(usize),
    Tracks(usize, usize),
    /// Two tracks side by side.
    Pair(usize, usize),
    Cards(usize, usize),
    /// Genres as a wall of words.
    Words(usize),
    About,
    Settings,
    Tabs,
    Spinner,
    Error,
    Empty,
    Space,
}

pub struct Page {
    pub id: u64,
    pub route: Route,
    pub hero: Option<Item>,
    pub sections: Vec<Section>,
    pub loading: bool,
    pub more_loading: bool,
    pub error: Option<String>,
    pub list: ListState,
    pub rows: Vec<Row>,
    pub cols: usize,
}

pub type Action = Rc<dyn Fn(&mut Riffle, &mut Window, &mut Context<Riffle>)>;
pub struct Menu {
    pub at: Point<Pixels>,
    pub head: Option<Item>,
    pub entries: Vec<(&'static str, SharedString, Action)>,
}

pub enum Sleep {
    At(Instant, #[allow(dead_code)] Task<()>),
    TrackEnd,
}

pub struct Riffle {
    pub engine: Engine,
    pub player: Entity<Player>,
    pub config: Config,
    pub auth: bool,
    pub ready: bool,
    pub storefront: String,
    pub failed: Option<String>,
    pub hist: Vec<Page>,
    pub at: usize,
    pub search: Entity<InputState>,
    pub search_library: bool,
    pub suggestions: Vec<SharedString>,
    pub menu: Option<Menu>,
    pub naming: Option<Option<Item>>,
    pub name_input: Entity<InputState>,
    pub discord_input: Entity<InputState>,
    pub now_open: bool,
    pub queue_open: bool,
    pub apple_window: bool,
    pub toast: Option<SharedString>,
    pub sleep: Option<Sleep>,
    pub playlists: Vec<Item>,
    /// Playlist of loved songs, once found.
    pub favorites: Option<Item>,
    pub hover: Option<SharedString>,
    pub focus: FocusHandle,
    pub mini: Option<AnyWindowHandle>,
    discord: Discord,
    next_id: u64,
    idle: Instant,
    search_task: Option<Task<()>>,
    toast_task: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

impl Riffle {
    pub fn new(
        engine: Engine,
        events: UnboundedReceiver<EngineEvent>,
        config: Config,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Szukaj muzyki"));
        let name_input = cx.new(|cx| InputState::new(window, cx).placeholder("Nazwa playlisty"));
        let discord_input = cx.new(|cx| InputState::new(window, cx).placeholder("ID aplikacji Discord"));
        discord_input.update(cx, |s, cx| s.set_value(config.discord_id.clone(), window, cx));
        let subs = vec![
            cx.subscribe_in(&search, window, |this, _, e: &InputEvent, _, cx| match e {
                InputEvent::Change => this.typed(cx),
                InputEvent::PressEnter { .. } => this.search_now(cx),
                _ => {}
            }),
            cx.subscribe_in(&name_input, window, |this, _, e: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = e {
                    this.create_playlist(window, cx)
                }
            }),
            cx.subscribe_in(&discord_input, window, |this, _, e: &InputEvent, _, cx| {
                if let InputEvent::Change = e {
                    this.set_discord(cx)
                }
            }),
        ];
        cx.spawn(async move |this, cx| {
            let mut events = events;
            while let Some(e) = events.next().await {
                if this.update(cx, |this, cx| this.on_engine(e, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        // Puts the engine to sleep when it has had nothing to do for a while.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(10)).await;
                let ok = this.update(cx, |this, cx| {
                    let p = this.player.read(cx);
                    if p.playing() || p.loading() || this.engine.busy() || this.apple_window || !this.ready {
                        this.idle = Instant::now();
                    } else if this.config.suspend && this.idle.elapsed() > Duration::from_secs(30) {
                        this.engine.suspend();
                    }
                });
                if ok.is_err() {
                    break;
                }
            }
        })
        .detach();
        let volume = config.volume;
        let mut this = Self {
            engine,
            player: cx.new(|_| Player::new(volume)),
            config,
            auth: false,
            ready: false,
            storefront: String::new(),
            failed: None,
            hist: vec![],
            at: 0,
            search,
            search_library: false,
            suggestions: vec![],
            menu: None,
            naming: None,
            name_input,
            discord_input,
            now_open: false,
            queue_open: false,
            apple_window: false,
            toast: None,
            sleep: None,
            playlists: vec![],
            favorites: None,
            hover: None,
            focus: cx.focus_handle(),
            mini: None,
            discord: Discord::new(),
            next_id: 0,
            idle: Instant::now(),
            search_task: None,
            toast_task: None,
            _subs: subs,
        };
        this.open(Route::Home, cx);
        this
    }

    pub fn page(&self) -> &Page {
        &self.hist[self.at]
    }

    // ---- engine ------------------------------------------------------------

    fn call(&mut self, f: &str, args: &[Value]) {
        self.idle = Instant::now();
        self.engine.call(f, args);
    }

    fn on_engine(&mut self, e: EngineEvent, cx: &mut Context<Self>) {
        match e {
            EngineEvent::Failed(m) => {
                self.failed = Some(m);
                self.discord.show("", None, 0., 0.);
                self.rebuild(cx);
            }
            EngineEvent::WindowClosed => {
                self.apple_window = false;
                self.ready = false;
                cx.notify();
            }
            EngineEvent::Message(m) => match m["t"].as_str().unwrap_or("") {
                "ready" => {
                    self.ready = true;
                    self.auth = m["auth"] == true;
                    self.storefront = m["sf"].as_str().unwrap_or("").into();
                    if self.apple_window {
                        if !self.auth {
                            self.call("login", &[]);
                        }
                        cx.notify();
                        return;
                    }
                    // Next time open Apple's page straight in the account's country.
                    if self.auth && !self.storefront.is_empty() && self.storefront != self.config.country {
                        self.config.country = self.storefront.clone();
                        self.config.save();
                    }
                    let c = self.config.clone();
                    self.call("volume", &[json!(c.volume)]);
                    self.call("bitrate", &[json!(if c.high_quality { 256 } else { 64 })]);
                    self.call("autoplay", &[json!(c.autoplay)]);
                    if let Some((ids, i, at)) = c.session {
                        self.call("restore", &[json!({"songs": ids, "startWith": i}), json!(at)]);
                    }
                    self.reload(cx);
                    self.load_playlists(cx);
                }
                "auth" => {
                    let auth = m["auth"] == true;
                    if auth == self.auth {
                        return;
                    }
                    self.auth = auth;
                    if auth && self.apple_window {
                        // Signed in: drop Apple's page and go back to the light engine.
                        self.apple_window = false;
                        self.ready = false;
                        self.engine.hide();
                        self.say("Zalogowano. Wczytuję Twoją muzykę…", cx);
                    } else {
                        self.reload(cx);
                    }
                }
                "error" => {
                    let raw = m["msg"].as_str().unwrap_or("");
                    let reason = m["reason"].as_str().unwrap_or("");
                    crate::config::log(&m.to_string());
                    let is = |k: &str| raw.contains(k) || reason.contains(k);
                    let text = if is("SUBSCRIPTION") {
                        "Ten utwór wymaga aktywnej subskrypcji Apple Music".to_string()
                    } else if is("CONTENT_EQUIVALENT") || is("GEO_BLOCK") {
                        "Ten utwór nie jest dostępny w kraju Twojego konta".into()
                    } else if is("CONTENT_RESTRICTED") {
                        "Treści wulgarne są zablokowane w ustawieniach konta Apple".into()
                    } else if is("DEVICE_LIMIT") {
                        "Apple Music gra już na innym urządzeniu".into()
                    } else if raw.contains("DRM") {
                        "Moduł DRM jeszcze się pobiera. Spróbuj za chwilę".into()
                    } else if is("CONTENT_UNAVAILABLE") || is("NOT_FOUND") {
                        "Apple Music nie udostępnia teraz tego utworu".into()
                    } else {
                        format!("Apple Music zgłasza błąd: {}", if raw.is_empty() { reason } else { raw })
                    };
                    self.say(text, cx);
                }
                kind => {
                    let before = self.player.read(cx).now.as_ref().map(|i| i.id.clone());
                    self.player.update(cx, |p, cx| {
                        p.apply(&m);
                        cx.notify();
                    });
                    let p = self.player.read(cx);
                    let now = p.now.clone();
                    let changed = now.as_ref().map(|i| i.id.clone()) != before;
                    if kind == "queue" || (kind == "state" && !p.playing()) {
                        self.save_session(cx);
                    }
                    if changed {
                        if before.is_some() && matches!(self.sleep, Some(Sleep::TrackEnd)) {
                            self.sleep = None;
                            self.call("pause", &[]);
                        }
                        self.load_rating(now, cx);
                    }
                    // A new item comes with the old position; the right one follows at once as "time".
                    if matches!(kind, "state" | "time") {
                        self.share(cx);
                    }
                    if changed || kind != "time" {
                        cx.notify();
                    }
                }
            },
        }
    }

    /// Keeps the Discord status in step with the player.
    fn share(&mut self, cx: &App) {
        let p = self.player.read(cx);
        self.discord.show(&self.config.discord_id, p.now.as_ref().filter(|_| p.playing()), p.position(), p.dur);
    }

    fn set_discord(&mut self, cx: &mut Context<Self>) {
        let id = self.discord_input.read(cx).value().trim().to_string();
        if id == self.config.discord_id || !(id.is_empty() || discord::valid(&id)) {
            return;
        }
        self.say(if id.is_empty() { "Status na Discordzie jest wyłączony" } else { "Discord pokaże, czego słuchasz" }, cx);
        self.config.discord_id = id;
        self.config.save();
        self.share(cx);
    }

    pub fn save_session(&mut self, cx: &App) {
        let p = self.player.read(cx);
        let songs: Vec<String> = p.queue.iter().filter(|i| i.kind == Kind::Song).map(|i| i.id.to_string()).collect();
        if self.apple_window || songs.is_empty() || songs.len() != p.queue.len() {
            return;
        }
        self.config.session = Some((songs, p.index.saturating_sub(p.base), p.position()));
        self.config.save();
    }

    fn load_rating(&mut self, now: Option<Item>, cx: &mut Context<Self>) {
        self.player.update(cx, |p, _| p.rating = 0);
        let Some(item) = now.filter(|i| self.auth && i.kind == Kind::Song) else { return };
        let path = format!("/v1/me/ratings/{}/{}", item.api_type(), item.id);
        let req = self.engine.request(None, &path, json!({}), Value::Null);
        let player = self.player.clone();
        cx.spawn(async move |_, cx| {
            if let Ok(r) = req.await {
                player.update(cx, |p, cx| {
                    if p.now.as_ref().is_some_and(|n| n.id == item.id) {
                        p.rating = r["data"][0]["attributes"]["value"].as_i64().unwrap_or(0);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn load_playlists(&mut self, cx: &mut Context<Self>) {
        if !self.auth {
            self.playlists.clear();
            self.favorites = None;
            return;
        }
        let req = self.engine.request(None, "/v1/me/library/playlists", json!({"limit": 100}), Value::Null);
        cx.spawn(async move |this, cx| {
            if let Ok(r) = req.await {
                let _ = this.update(cx, |this, cx| {
                    this.playlists = Item::list(&r["data"]);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    // ---- navigation --------------------------------------------------------

    pub fn on_favorites(&self) -> bool {
        matches!((&self.page().route, &self.favorites), (Route::Detail(i), Some(f)) if i.id == f.id)
    }

    pub fn open_favorites(&mut self, cx: &mut Context<Self>) {
        if !self.need_login(cx) || self.on_favorites() {
            return;
        }
        if let Some(f) = self.favorites.clone() {
            return self.open(Route::Detail(f), cx);
        }
        let req = crate::api::favorites(self.engine.clone());
        cx.spawn(async move |this, cx| {
            let found = req.await;
            let _ = this.update(cx, |this, cx| match found {
                Ok(Some(f)) => {
                    this.favorites = Some(f.clone());
                    this.open(Route::Detail(f), cx);
                }
                Ok(None) => this.say("Nie masz jeszcze ulubionych. Kliknij serce przy utworze", cx),
                Err(e) => this.say(format!("Nie udało się otworzyć ulubionych: {e}"), cx),
            });
        })
        .detach();
    }

    pub fn open(&mut self, route: Route, cx: &mut Context<Self>) {
        self.now_open = false;
        self.menu = None;
        self.next_id += 1;
        self.hist.truncate(self.at + 1);
        self.hist.push(Page {
            id: self.next_id,
            route,
            hero: None,
            sections: vec![],
            loading: true,
            more_loading: false,
            error: None,
            list: ListState::new(0, ListAlignment::Top, px(300.)),
            rows: vec![],
            cols: 5,
        });
        if self.hist.len() > 20 {
            self.hist.remove(0);
        }
        self.at = self.hist.len() - 1;
        self.reload(cx);
    }

    pub fn go(&mut self, by: isize, cx: &mut Context<Self>) {
        let to = self.at as isize + by;
        if to >= 0 && (to as usize) < self.hist.len() {
            self.at = to as usize;
            self.now_open = false;
            if self.page().loading {
                self.reload(cx);
            }
            cx.notify();
        }
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let page = &mut self.hist[self.at];
        page.loading = true;
        page.error = None;
        let (id, route) = (page.id, page.route.clone());
        self.rebuild(cx);
        if !self.ready || self.apple_window {
            return; // retried on "ready"
        }
        self.idle = Instant::now();
        let work = api::load(self.engine.clone(), route, self.auth);
        cx.spawn(async move |this, cx| {
            let r = work.await;
            let _ = this.update(cx, |this, cx| {
                let ready = this.ready;
                let Some(p) = this.hist.iter_mut().find(|p| p.id == id) else { return };
                match r {
                    Ok(l) => {
                        (p.hero, p.sections, p.loading) = (l.hero, l.sections, false);
                    }
                    Err(_) if !ready => return,
                    Err(e) => {
                        p.loading = false;
                        p.error = Some(e.to_string());
                    }
                }
                this.rebuild(cx);
            });
        })
        .detach();
    }

    pub fn set_cols(&mut self, cols: usize, cx: &mut Context<Self>) {
        if self.page().cols != cols {
            self.hist[self.at].cols = cols;
            self.rebuild(cx);
        }
    }

    pub fn rebuild(&mut self, cx: &mut Context<Self>) {
        let (auth, ready) = (self.auth, self.ready);
        let failed = self.failed.clone();
        let Some(p) = self.hist.get_mut(self.at) else { return };
        let mut rows = vec![];
        match &p.route {
            Route::Settings => rows.push(Row::Settings),
            Route::Library(_) => rows.push(Row::Tabs),
            Route::Home if ready && !auth => rows.push(Row::Welcome),
            _ => {}
        }
        if p.hero.is_some() {
            rows.push(Row::Hero);
        }
        if failed.is_some() {
            p.error = failed;
            p.loading = false;
        }
        if p.error.is_some() {
            rows.push(Row::Error);
        } else if p.loading && p.sections.is_empty() && !matches!(p.route, Route::Settings) {
            rows.push(Row::Spinner);
        } else {
            for (s, sec) in p.sections.iter().enumerate() {
                if !sec.title.is_empty() {
                    rows.push(Row::Title(s));
                }
                match sec.layout {
                    Layout::Shelf => rows.push(Row::Cards(s, usize::MAX)),
                    Layout::Grid => rows.extend((0..sec.items.len()).step_by(p.cols).map(|i| Row::Cards(s, i))),
                    Layout::Words => rows.push(Row::Words(s)),
                    Layout::Tracks if !sec.title.is_empty() && p.cols >= 4 => {
                        rows.extend((0..sec.items.len()).step_by(2).map(|i| Row::Pair(s, i)))
                    }
                    Layout::Tracks => rows.extend((0..sec.items.len()).map(|i| Row::Tracks(s, i))),
                }
            }
            if p.sections.is_empty() && !matches!(p.route, Route::Settings) {
                rows.push(Row::Empty);
            }
        }
        if p.hero.as_ref().is_some_and(|h| !h.about.is_empty()) {
            rows.push(Row::About);
        }
        if p.more_loading {
            rows.push(Row::Spinner);
        }
        rows.push(Row::Space);
        // Keep the scroll position when rows are only appended.
        let common = p.rows.iter().zip(&rows).take_while(|(a, b)| a == b).count();
        if p.rows.is_empty() || common == 0 {
            p.list.reset(rows.len());
        } else {
            p.list.splice(common..p.rows.len(), rows.len() - common);
        }
        p.rows = rows;
        cx.notify();
    }

    /// Loads the next page of the last section when its end scrolls into view.
    pub fn load_more(&mut self, cx: &mut Context<Self>) {
        if !self.ready {
            return;
        }
        let p = &mut self.hist[self.at];
        let paged = matches!(p.route, Route::Library(_) | Route::More { .. } | Route::Detail(_) | Route::Genre(_));
        let id = p.id;
        let Some(ix) = p.sections.iter().position(|s| s.next.is_some() && s.title.is_empty()) else { return };
        if !paged || p.more_loading {
            return;
        }
        let Some(next) = p.sections[ix].next.take() else { return };
        p.more_loading = true;
        let req = self.engine.request(None, &next, json!({}), Value::Null);
        cx.spawn(async move |this, cx| {
            let r = req.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(p) = this.hist.iter_mut().find(|p| p.id == id) {
                    p.more_loading = false;
                    if let Ok(r) = r {
                        let page = r["results"]
                            .as_object()
                            .and_then(|o| o.values().next())
                            .map(|v| if v.is_array() { &v[0] } else { v })
                            .unwrap_or(&r);
                        if let Some(sec) = p.sections.get_mut(ix) {
                            sec.items.extend(Item::list(&page["data"]));
                            sec.next = page["next"].as_str().map(|s| s.to_string().into());
                        }
                    }
                }
                this.rebuild(cx);
            });
        })
        .detach();
        self.rebuild(cx);
    }

    // ---- search ------------------------------------------------------------

    fn typed(&mut self, cx: &mut Context<Self>) {
        let term = self.search.read(cx).value().trim().to_string();
        if term.is_empty() {
            self.suggestions.clear();
            self.search_task = None;
            cx.notify();
            return;
        }
        self.search_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(280)).await;
            let Ok(Some(req)) = this.update(cx, |this, _| {
                (this.ready && !this.search_library).then(|| {
                    this.engine.request(
                        None,
                        "/v1/catalog/{sf}/search/suggestions",
                        json!({"term": term, "kinds": "terms", "limit": 7}),
                        Value::Null,
                    )
                })
            }) else {
                return;
            };
            if let Ok(r) = req.await {
                let _ = this.update(cx, |this, cx| {
                    this.suggestions = r["results"]["suggestions"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|s| s["displayTerm"].as_str().map(|s| s.to_string().into()))
                        .collect();
                    cx.notify();
                });
            }
        }));
    }

    pub fn search_now(&mut self, cx: &mut Context<Self>) {
        self.search_task = None;
        self.suggestions.clear();
        let term: SharedString = self.search.read(cx).value().trim().to_string().into();
        let route = Route::Search { term, library: self.search_library && self.auth };
        if matches!(self.page().route, Route::Search { .. }) {
            self.hist[self.at].route = route;
            self.hist[self.at].sections.clear();
            self.hist[self.at].rows.clear();
            self.reload(cx);
        } else {
            self.open(route, cx);
        }
    }

    pub fn pick_suggestion(&mut self, term: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |s, cx| s.set_value(term, window, cx));
        self.search_now(cx);
    }

    // ---- playback ----------------------------------------------------------

    pub fn play_item(&mut self, item: &Item, shuffle: Option<bool>, cx: &mut Context<Self>) {
        match item.kind {
            Kind::Video => return self.apple(item.url.clone().map(|u| u.to_string()), cx),
            Kind::Artist | Kind::Genre => return self.activate(item, cx),
            _ => {}
        }
        self.starting(cx);
        self.call("play", &[json!({item.queue_key(): item.id.as_ref()}), json!(shuffle)]);
    }

    /// Plays a visible list from the given row.
    pub fn play_from(&mut self, sec: usize, ix: usize, cx: &mut Context<Self>) {
        let p = self.page();
        let Some(items) = p.sections.get(sec).map(|s| &s.items) else { return };
        let Some(item) = items.get(ix).cloned() else { return };
        if item.kind != Kind::Song {
            return self.play_item(&item, None, cx);
        }
        let whole = p.hero.as_ref().filter(|h| sec == 0 && matches!(h.kind, Kind::Album | Kind::Playlist));
        let q = match whole {
            Some(h) if items.iter().all(|i| i.kind == Kind::Song) => json!({h.queue_key(): h.id.as_ref(), "startWith": ix}),
            _ => {
                let songs: Vec<&Item> = items.iter().filter(|i| i.kind == Kind::Song).collect();
                let start = songs.iter().position(|i| i.id == item.id).unwrap_or(0);
                // Long libraries: a window around the chosen song is plenty.
                let from = start.saturating_sub(20);
                let ids: Vec<&str> = songs[from..].iter().take(200).map(|i| i.id.as_ref()).collect();
                json!({"songs": ids, "startWith": start - from})
            }
        };
        self.starting(cx);
        self.call("play", &[q, json!(false)]);
    }

    fn starting(&mut self, cx: &mut Context<Self>) {
        self.player.update(cx, |p, cx| {
            p.state = 1;
            cx.notify();
        });
        cx.notify();
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.player.read(cx).now.is_some() || self.config.session.is_some() {
            self.call("toggle", &[]);
        }
    }
    pub fn skip(&mut self, forward: bool) {
        self.call(if forward { "next" } else { "prev" }, &[]);
    }
    pub fn seek(&mut self, to: f64, cx: &mut Context<Self>) {
        self.player.update(cx, |p, cx| {
            p.set_position(to);
            cx.notify();
        });
        self.call("seek", &[json!(to)]);
    }
    pub fn set_volume(&mut self, v: f32, cx: &mut Context<Self>) {
        let v = v.clamp(0., 1.);
        self.config.volume = v;
        self.player.update(cx, |p, cx| {
            p.volume = v;
            cx.notify();
        });
        self.call("volume", &[json!(v)]);
    }
    pub fn cycle_repeat(&mut self, cx: &App) {
        // MusicKit: 0 off, 1 one, 2 all. We go off, all, one.
        let next = match self.player.read(cx).repeat {
            0 => 2,
            2 => 1,
            _ => 0,
        };
        self.call("repeat", &[json!(next)]);
    }
    pub fn toggle_shuffle(&mut self, cx: &App) {
        let v = !self.player.read(cx).shuffle;
        self.call("shuffle", &[json!(v)]);
    }
    pub fn set_autoplay(&mut self, on: bool, cx: &mut Context<Self>) {
        self.config.autoplay = on;
        self.config.save();
        self.call("autoplay", &[json!(on)]);
        cx.notify();
    }
    pub fn jump(&mut self, index: usize) {
        self.call("jump", &[json!(index)]);
    }
    pub fn remove_from_queue(&mut self, index: usize) {
        self.call("remove", &[json!(index)]);
    }

    pub fn rate(&mut self, item: Item, value: i64, cx: &mut Context<Self>) {
        if !self.need_login(cx) {
            return;
        }
        let is_now = self.player.read(cx).now.as_ref().is_some_and(|n| n.id == item.id);
        if is_now {
            self.player.update(cx, |p, cx| {
                p.rating = value;
                cx.notify();
            });
        }
        let path = format!("/v1/me/ratings/{}/{}", item.api_type(), item.id);
        let (method, body) =
            if value == 0 { ("DELETE", Value::Null) } else { ("PUT", json!({"type": "rating", "attributes": {"value": value}})) };
        let ok = match value {
            1 => "Dodano do ulubionych",
            -1 => "Będziemy rzadziej to proponować",
            _ => "Usunięto ocenę",
        };
        self.mutate(method, path, json!({}), body, ok, false, cx);
    }

    fn need_login(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.auth {
            self.say("Zaloguj się przez Apple, żeby to zrobić", cx);
        }
        self.auth
    }

    #[allow(clippy::too_many_arguments)]
    fn mutate(
        &mut self,
        method: &str,
        path: String,
        params: Value,
        body: Value,
        ok: &'static str,
        playlists: bool,
        cx: &mut Context<Self>,
    ) {
        self.idle = Instant::now();
        let req = self.engine.request(Some(method), &path, params, body);
        cx.spawn(async move |this, cx| {
            let r = req.await;
            let _ = this.update(cx, |this, cx| match r {
                Ok(_) => {
                    this.say(ok, cx);
                    if playlists {
                        this.load_playlists(cx);
                    }
                }
                Err(e) => this.say(format!("Nie udało się: {e}"), cx),
            });
        })
        .detach();
    }

    pub fn add_to_library(&mut self, item: &Item, cx: &mut Context<Self>) {
        if self.need_login(cx) {
            let key = format!("ids[{}]", item.api_type());
            self.mutate(
                "POST",
                "/v1/me/library".into(),
                json!({key: item.id.as_ref()}),
                Value::Null,
                "Dodano do biblioteki",
                item.kind == Kind::Playlist,
                cx,
            );
        }
    }

    fn add_to_playlist(&mut self, playlist: &Item, item: &Item, cx: &mut Context<Self>) {
        let body = json!({"data": [{"id": item.id.as_ref(), "type": item.api_type()}]});
        self.mutate("POST", format!("/v1/me/library/playlists/{}/tracks", playlist.id), json!({}), body, "Dodano do playlisty", false, cx);
    }

    pub fn create_playlist(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name_input.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        let first = self.naming.take().flatten();
        let mut body = json!({"attributes": {"name": name}});
        if let Some(i) = first {
            body["relationships"] = json!({"tracks": {"data": [{"id": i.id.as_ref(), "type": i.api_type()}]}});
        }
        self.name_input.update(cx, |s, cx| s.set_value("", window, cx));
        self.mutate("POST", "/v1/me/library/playlists".into(), json!({}), body, "Utworzono playlistę", true, cx);
        cx.notify();
    }

    fn enqueue(&mut self, item: &Item, next: bool, cx: &mut Context<Self>) {
        self.call(if next { "playNext" } else { "playLater" }, &[json!({item.queue_key(): item.id.as_ref()})]);
        self.say(if next { "Zagra jako następne" } else { "Dodano na koniec kolejki" }, cx);
    }

    fn play_station_for(&mut self, item: &Item, cx: &mut Context<Self>) {
        let Some(id) = item.catalog() else { return };
        let kind = if item.kind == Kind::Artist { "artists" } else { "songs" };
        let req = self.engine.request(None, &format!("/v1/catalog/{{sf}}/{kind}/{id}/station"), json!({}), Value::Null);
        cx.spawn(async move |this, cx| {
            let r = req.await;
            let _ = this.update(cx, |this, cx| match r.ok().and_then(|r| Item::parse(&r["data"][0])) {
                Some(s) => this.play_item(&s, None, cx),
                None => this.say("Nie ma stacji dla tego wyboru", cx),
            });
        })
        .detach();
    }

    /// Opens the album or artist of a song.
    pub fn open_related(&mut self, item: &Item, artist: bool, cx: &mut Context<Self>) {
        let Some(id) = item.catalog() else {
            self.say("Ten utwór nie ma odpowiednika w katalogu Apple Music", cx);
            return;
        };
        let rel = if artist { "artists" } else { "albums" };
        let kind = item.api_type();
        let path = format!("/v1/catalog/{{sf}}/{}/{id}/{rel}", kind.trim_start_matches("library-"));
        let req = self.engine.request(None, &path, json!({}), Value::Null);
        cx.spawn(async move |this, cx| {
            let r = req.await;
            let _ = this.update(cx, |this, cx| match r.ok().and_then(|r| Item::parse(&r["data"][0])) {
                Some(i) => this.open(Route::Detail(i), cx),
                None => this.say("Nie udało się tego otworzyć", cx),
            });
        })
        .detach();
    }

    /// Default click on a card.
    pub fn activate(&mut self, item: &Item, cx: &mut Context<Self>) {
        match item.kind {
            Kind::Album | Kind::Playlist | Kind::Artist => self.open(Route::Detail(item.clone()), cx),
            Kind::Genre => self.open(Route::Genre(item.clone()), cx),
            Kind::Station | Kind::Song | Kind::Video => self.play_item(item, None, cx),
        }
    }

    // ---- windows, menus, settings -------------------------------------------

    /// Shows Apple's own page: sign-in, lyrics and videos stay in their hands.
    pub fn apple(&mut self, url: Option<String>, cx: &mut Context<Self>) {
        self.save_session(cx);
        self.apple_window = true;
        self.ready = false;
        self.engine.show(if self.auth { "Apple Music" } else { "Riffle: logowanie na stronie Apple" }, url);
        self.player.update(cx, |p, cx| {
            p.state = 3;
            cx.notify();
        });
        self.share(cx);
        cx.notify();
    }

    pub fn show_now(&mut self, cx: &mut Context<Self>) {
        self.now_open = !self.now_open;
        cx.notify();
    }

    pub fn logout(&mut self, cx: &mut Context<Self>) {
        self.call("logout", &[]);
        self.config.session = None;
        self.config.save();
        self.playlists.clear();
        self.favorites = None;
        self.say("Wylogowano", cx);
    }

    pub fn say(&mut self, s: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.toast = Some(s.into());
        self.toast_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            let _ = this.update(cx, |this, cx| {
                this.toast = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub fn update_config(&mut self, f: impl FnOnce(&mut Config), window: &mut Window, cx: &mut Context<Self>) {
        f(&mut self.config);
        self.config.save();
        apply_theme(&self.config, cx);
        let q = if self.config.high_quality { 256 } else { 64 };
        self.call("bitrate", &[json!(q)]);
        self.call("autoplay", &[json!(self.config.autoplay)]);
        window.refresh();
        cx.notify();
    }

    pub fn item_menu(&mut self, item: &Item, at: Point<Pixels>, cx: &mut Context<Self>) {
        let mut e: Vec<(&'static str, SharedString, Action)> = vec![];
        let i = Rc::new(item.clone());
        macro_rules! add {
            ($icon:expr, $label:expr, |$this:ident, $it:ident, $w:ident, $cx:ident| $body:expr) => {{
                let $it = i.clone();
                e.push((
                    $icon,
                    $label.into(),
                    Rc::new(move |$this: &mut Riffle, $w: &mut Window, $cx: &mut Context<Riffle>| {
                        let _ = &$w;
                        let $it = &*$it;
                        $body;
                    }),
                ));
            }};
        }
        let queueable = matches!(item.kind, Kind::Song | Kind::Album | Kind::Playlist);
        if item.kind != Kind::Artist {
            add!("play", "Odtwórz", |this, it, w, cx| this.play_item(it, None, cx));
        }
        if queueable {
            if item.kind != Kind::Song {
                add!("shuffle", "Odtwórz losowo", |this, it, w, cx| this.play_item(it, Some(true), cx));
            }
            add!("list-start", "Zagraj jako następne", |this, it, w, cx| this.enqueue(it, true, cx));
            add!("list-end", "Dodaj na koniec kolejki", |this, it, w, cx| this.enqueue(it, false, cx));
        }
        if matches!(item.kind, Kind::Song | Kind::Artist) {
            add!("radio", "Utwórz stację", |this, it, w, cx| this.play_station_for(it, cx));
        }
        if matches!(item.kind, Kind::Song | Kind::Album | Kind::Video) {
            add!("user-round", "Przejdź do artysty", |this, it, w, cx| this.open_related(it, true, cx));
        }
        if item.kind == Kind::Song {
            add!("disc-3", "Przejdź do albumu", |this, it, w, cx| this.open_related(it, false, cx));
        }
        if queueable && !item.library {
            add!("plus", "Dodaj do biblioteki", |this, it, w, cx| this.add_to_library(it, cx));
        }
        if item.kind == Kind::Song {
            add!("list-music", "Dodaj do playlisty…", |this, it, w, cx| this.playlist_menu(it, at, cx));
        }
        if queueable {
            add!("heart", "Lubię to", |this, it, w, cx| this.rate(it.clone(), 1, cx));
            add!("thumbs-down", "Proponuj rzadziej", |this, it, w, cx| this.rate(it.clone(), -1, cx));
        }
        if item.url.is_some() {
            add!("link", "Kopiuj link", |this, it, w, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(it.url.clone().unwrap_or_default().to_string()));
                this.say("Skopiowano link", cx)
            });
        }
        self.menu = Some(Menu { at, head: Some(item.clone()), entries: e });
        cx.notify();
    }

    fn playlist_menu(&mut self, item: &Item, at: Point<Pixels>, cx: &mut Context<Self>) {
        if !self.need_login(cx) {
            return;
        }
        let it = item.clone();
        let mut e: Vec<(&'static str, SharedString, Action)> = vec![(
            "plus",
            "Nowa playlista".into(),
            Rc::new(move |this, window, cx| {
                this.naming = Some(Some(it.clone()));
                let h = this.name_input.focus_handle(cx);
                window.focus(&h, cx);
            }),
        )];
        for p in self.playlists.iter().filter(|p| p.editable) {
            let (p2, it) = (p.clone(), item.clone());
            e.push(("list-music", p.name.clone(), Rc::new(move |this, _, cx| this.add_to_playlist(&p2, &it, cx))));
        }
        self.menu = Some(Menu { at, head: Some(item.clone()), entries: e });
        cx.notify();
    }

    pub fn lyrics(&mut self, cx: &mut Context<Self>) {
        let url = self.player.read(cx).now.as_ref().and_then(|i| i.url.clone()).map(|u| u.to_string());
        self.apple(url, cx)
    }

    pub fn sleep_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let mut e: Vec<(&'static str, SharedString, Action)> = vec![];
        for m in [15u64, 30, 45, 60, 90] {
            e.push((
                "moon",
                format!("Za {m} minut").into(),
                Rc::new(move |this, _, cx| {
                    let d = Duration::from_secs(m * 60);
                    let task = cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(d).await;
                        let _ = this.update(cx, |this, cx| {
                            this.sleep = None;
                            this.call("pause", &[]);
                            cx.notify();
                        });
                    });
                    this.sleep = Some(Sleep::At(Instant::now() + d, task));
                    this.say(format!("Muzyka ucichnie za {m} minut"), cx);
                }),
            ));
        }
        e.push((
            "music",
            "Po tym utworze".into(),
            Rc::new(|this, _, cx| {
                this.sleep = Some(Sleep::TrackEnd);
                this.say("Muzyka ucichnie po tym utworze", cx);
            }),
        ));
        if self.sleep.is_some() {
            e.push((
                "x",
                "Wyłącz wyłącznik".into(),
                Rc::new(|this, _, cx| {
                    this.sleep = None;
                    cx.notify();
                }),
            ));
        }
        self.menu = Some(Menu { at, head: None, entries: e });
        cx.notify();
    }

    pub fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let typing = [&self.search, &self.name_input, &self.discord_input].into_iter().any(|i| i.focus_handle(cx).is_focused(window));
        let ctrl = k.modifiers.control;
        match k.key.as_str() {
            "escape" => {
                if self.menu.take().is_none() && self.naming.take().is_none() && !self.now_open && !self.suggestions.is_empty() {
                    self.suggestions.clear();
                } else {
                    self.now_open = false;
                }
                window.focus(&self.focus, cx);
                cx.notify();
            }
            "f" if ctrl => {
                let h = self.search.focus_handle(cx);
                window.focus(&h, cx);
            }
            _ if typing => return,
            "space" => self.toggle(cx),
            "left" if k.modifiers.alt => self.go(-1, cx),
            "right" if k.modifiers.alt => self.go(1, cx),
            "right" if ctrl => self.skip(true),
            "left" if ctrl => self.skip(false),
            "right" => {
                let p = self.player.read(cx).position() + 10.;
                self.seek(p, cx)
            }
            "left" => {
                let p = (self.player.read(cx).position() - 10.).max(0.);
                self.seek(p, cx)
            }
            "up" if ctrl => self.set_volume(self.config.volume + 0.05, cx),
            "down" if ctrl => self.set_volume(self.config.volume - 0.05, cx),
            "s" => self.toggle_shuffle(cx),
            "r" => self.cycle_repeat(cx),
            "n" => self.show_now(cx),
            "u" => self.open_favorites(cx),
            "q" => {
                self.queue_open = !self.queue_open;
                cx.notify();
            }
            "1" => self.open(Route::Home, cx),
            "2" => self.open(Route::New, cx),
            "3" => self.open(Route::Radio, cx),
            "4" => self.open(Route::Search { term: "".into(), library: false }, cx),
            "5" => self.open(Route::Library(Tab::Recent), cx),
            "6" => self.open(Route::Settings, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

#[cfg(debug_assertions)]
impl Riffle {
    pub fn debug_command(&mut self, line: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut w = line.split(' ');
        let (cmd, a, b) = (w.next().unwrap_or(""), w.next().unwrap_or(""), w.next().unwrap_or(""));
        let (na, nb) = (a.parse().unwrap_or(0usize), b.parse().unwrap_or(0usize));
        match cmd {
            "key" => {
                if let Ok(k) = Keystroke::parse(Box::leak(a.to_string().into_boxed_str())) {
                    self.key(&KeyDownEvent { keystroke: k, is_held: false, prefer_character_input: false }, window, cx)
                }
            }
            "page" => self.open(
                match a {
                    "new" => Route::New,
                    "radio" => Route::Radio,
                    "settings" => Route::Settings,
                    "library" => Route::Library(Tab::Recent),
                    _ => Route::Search { term: "".into(), library: false },
                },
                cx,
            ),
            "type" => self.search.update(cx, |s, cx| s.set_value(line[5..].to_string(), window, cx)),
            "enter" => self.search_now(cx),
            "click" => {
                if let Some(i) = self.page().sections.get(na).and_then(|s| s.items.get(nb)).cloned() {
                    self.activate(&i, cx)
                }
            }
            "play" => self.play_from(na, nb, cx),
            "menu" => {
                if let Some(i) = self.page().sections.get(na).and_then(|s| s.items.get(nb)).cloned() {
                    self.item_menu(&i, point(px(600.), px(300.)), cx)
                }
            }
            "pick" => {
                if let Some(m) = self.menu.take() {
                    (m.entries[na].2)(self, window, cx)
                }
            }
            "apple" => self.apple(None, cx),
            "js" => self.engine.call(&format!("x,(()=>{{{}}})", &line[3..]), &[]),
            "scroll" => self.page().list.scroll_by(px(na as f32)),
            "volume" => self.set_volume(na as f32 / 100., cx),
            "light" => self.update_config(|c| c.light = !c.light, window, cx),
            "mini" => {
                let me = cx.entity();
                cx.defer(move |cx| crate::toggle_mini(&me, cx))
            }
            "dump" => {
                let p = self.player.read(cx);
                eprintln!(
                    "DUMP ready={} auth={} state={} pos={:.1}/{:.1} now={:?} queue={} idx={} shuf={} rep={} sections={:?} err={:?} toast={:?}",
                    self.ready,
                    self.auth,
                    p.state,
                    p.position(),
                    p.dur,
                    p.now.as_ref().map(|n| &n.name),
                    p.queue.len(),
                    p.index,
                    p.shuffle,
                    p.repeat,
                    self.page().sections.iter().map(|s| (s.title.as_ref(), s.items.len())).collect::<Vec<_>>(),
                    self.page().error,
                    self.toast
                )
            }
            _ => {}
        }
    }
}

pub fn apply_theme(c: &Config, cx: &mut App) {
    let t = Theme::new(c.light);
    cx.set_global(t);
    let covers = cx.try_global::<ArtStyle>().map(|a| a.covers.clone()).unwrap_or_else(|| cx.new(|_| Default::default()));
    cx.set_global(ArtStyle { covers, mono: c.mono_art });
    use gpui_component::{Theme as Base, ThemeMode};
    Base::change(if c.light { ThemeMode::Light } else { ThemeMode::Dark }, None, cx);
}
