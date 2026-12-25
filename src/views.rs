//! Pages, navigation and overlays.

use gpui::{prelude::*, *};
use gpui_component::input::Input;

use crate::{
    api::{Layout, Route, Tab},
    app::{Riffle, Row, Sleep},
    deck::{BAR_H, QUEUE_W, TOP_H, is_current},
    model::{Item, Kind, clock},
    ui::*,
};

const PAD: f32 = 36.;
const GAP: f32 = 20.;

impl Riffle {
    fn width(&self, window: &Window) -> f32 {
        f32::from(window.viewport_size().width) - if self.queue_open { QUEUE_W } else { 0. } - PAD * 2.
    }

    fn top(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = t(cx);
        let (back, fwd) = (self.at > 0, self.at + 1 < self.hist.len());
        let win = |id: &'static str, ico: &str, area: WindowControlArea| {
            div()
                .id(id)
                .w(px(44.))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .window_control_area(area)
                .hover(|s| s.bg(t.hover))
                .child(icon(ico, 14., t.muted))
        };
        let lib = self.search_library;
        div()
            .h(px(TOP_H))
            .flex_none()
            .w_full()
            .flex()
            .items_center()
            .child(
                div()
                    .h_full()
                    .flex_none()
                    .pl(px(PAD))
                    .pr_4()
                    .flex()
                    .items_center()
                    .window_control_area(WindowControlArea::Drag)
                    .child(img("logo.png").size(px(32.))),
            )
            .child(self.nav(cx))
            .child(icon_btn("back", "chevron-left", "Wstecz", 17., back, cx).on_click(cx.listener(|a, _, _, cx| a.go(-1, cx))))
            .child(icon_btn("fwd", "chevron-right", "Dalej", 17., fwd, cx).on_click(cx.listener(|a, _, _, cx| a.go(1, cx))))
            .child(
                div()
                    .ml_3()
                    .flex_1()
                    .min_w(px(160.))
                    .max_w(px(360.))
                    .h(px(38.))
                    .pl_3()
                    .pr_1()
                    .flex()
                    .items_center()
                    .gap_1()
                    .rounded_full()
                    .bg(t.raised)
                    .border_1()
                    .border_color(if self.search.focus_handle(cx).is_focused(window) { t.muted } else { t.line })
                    .child(icon("search", 15., t.muted))
                    .child(div().flex_1().min_w_0().child(Input::new(&self.search).appearance(false).cleanable(true)))
                    .when(self.auth, |d| {
                        d.child(
                            div()
                                .id("scope")
                                .px_2()
                                .py_1()
                                .rounded_full()
                                .text_xs()
                                .cursor_pointer()
                                .bg(if lib { t.text } else { t.hover })
                                .text_color(if lib { t.bg } else { t.muted })
                                .child(if lib { "Biblioteka" } else { "Katalog" })
                                .tooltip(tip("Gdzie szukać"))
                                .on_click(cx.listener(|a, _, _, cx| {
                                    a.search_library = !a.search_library;
                                    if matches!(a.page().route, Route::Search { .. }) {
                                        a.search_now(cx);
                                    }
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .child(div().flex_1().h_full().window_control_area(WindowControlArea::Drag))
            .when(self.ready && !self.auth, |d| {
                d.child(
                    button("login-top", Some("log-in"), "Zaloguj się", Tone::Main, cx)
                        .h(px(38.))
                        .mr_2()
                        .on_click(cx.listener(|a, _, _, cx| a.apple(None, cx))),
                )
            })
            .when(self.auth, |d| {
                let ico = if self.on_favorites() { "heart-fill" } else { "heart" };
                d.child(
                    icon_btn("favorites", ico, "Ulubione utwory (U)", 17., true, cx)
                        .on_click(cx.listener(|a, _, _, cx| a.open_favorites(cx))),
                )
            })
            .child(
                icon_btn("settings", "settings", "Ustawienia", 17., true, cx)
                    .mr_2()
                    .on_click(cx.listener(|a, _, _, cx| a.open(Route::Settings, cx))),
            )
            .child(win("min", "minus", WindowControlArea::Min))
            .child(win("max", "square", WindowControlArea::Max))
            .child(win("close", "x", WindowControlArea::Close))
    }

    fn nav(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = t(cx);
        let route = &self.page().route;
        let words = [
            ("Start", Route::Home, matches!(route, Route::Home)),
            ("Odkrywaj", Route::New, matches!(route, Route::New)),
            ("Radio", Route::Radio, matches!(route, Route::Radio)),
            ("Gatunki", Route::Search { term: "".into(), library: false }, matches!(route, Route::Search { term, .. } if term.is_empty())),
            ("Biblioteka", Route::Library(Tab::Recent), matches!(route, Route::Library(_))),
        ];
        div().flex().flex_none().items_center().children(words.into_iter().enumerate().map(|(i, (label, to, on))| {
            div()
                .id(("nav", i))
                .role(Role::Link)
                .px_3()
                .py_2()
                .text_size(px(15.))
                .font_weight(FontWeight::BOLD)
                .text_color(if on { t.text } else { t.faint })
                .cursor_pointer()
                .hover(|s| s.text_color(t.text))
                .child(label)
                .on_click(cx.listener(move |a, _, _, cx| a.open(to.clone(), cx)))
        }))
    }

    fn card(&self, item: &Item, key: String, w: f32, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = t(cx);
        let key = SharedString::from(key);
        let lit = self.hover.as_ref() == Some(&key);
        let (open, play, menu, hk) = (item.clone(), item.clone(), item.clone(), key.clone());
        let playable = !matches!(item.kind, Kind::Artist);
        div()
            .id(ElementId::Name(key.clone()))
            .w(px(w))
            .flex_none()
            .cursor_pointer()
            .on_hover(cx.listener(move |a, on: &bool, _, cx| {
                if *on {
                    a.hover = Some(hk.clone());
                } else if a.hover.as_ref() == Some(&hk) {
                    a.hover = None;
                }
                cx.notify();
            }))
            .child(div().relative().child(cover(item, w, lit, window, cx)).when(lit && playable, |d| {
                d.child(
                    div()
                        .id("card-play")
                        .absolute()
                        .right_3()
                        .bottom_3()
                        .size(px(44.))
                        .rounded_full()
                        .bg(t.text)
                        .active(|s| s.opacity(0.7))
                        .flex()
                        .items_center()
                        .justify_center()
                        .shadow_lg()
                        .hover(|s| s.opacity(0.88))
                        .child(icon("play-fill", 17., t.bg))
                        .on_click(cx.listener(move |a, _, _, cx| {
                            cx.stop_propagation();
                            a.play_item(&play, None, cx)
                        })),
                )
            }))
            .child(
                div()
                    .mt_2()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .when(item.kind == Kind::Artist, |d| d.text_center())
                    .child(item.name.clone()),
            )
            .child(
                div().text_xs().text_color(t.muted).truncate().when(item.kind == Kind::Artist, |d| d.text_center()).child(item.subtitle()),
            )
            .on_click(cx.listener(move |a, _, _, cx| a.activate(&open, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |a, e: &MouseDownEvent, _, cx| a.item_menu(&menu, e.position, cx)))
    }

    fn track_row(&self, sec: usize, ix: usize, chart: bool, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let t = t(cx);
        let page = self.page();
        let item = &page.sections[sec].items[ix];
        let album = sec == 0 && page.hero.as_ref().is_some_and(|h| h.kind == Kind::Album);
        let current = is_current(self, item, cx);
        let playing = current && self.player.read(cx).playing();
        let (menu, menu2) = (item.clone(), item.clone());
        let g = SharedString::from(format!("t{sec}-{ix}"));
        div()
            .id(ElementId::Name(g.clone()))
            .group(g.clone())
            .h(px(if album {
                46.
            } else if chart {
                66.
            } else {
                56.
            }))
            .when(chart, |d| d.flex_1().min_w_0())
            .when(!chart, |d| d.mx(px(PAD - 12.)))
            .px_3()
            .flex()
            .items_center()
            .gap_4()
            .rounded_lg()
            .cursor_pointer()
            .when(current, |d| d.bg(t.raised))
            .hover(|s| s.bg(t.hover))
            .child(
                div()
                    .relative()
                    .w(px(if chart { 40. } else { 26. }))
                    .h(px(if chart { 40. } else { 20. }))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .map(|d| {
                        if current {
                            return d.child(icon(if playing { "volume-2" } else { "play-fill" }, 15., t.text));
                        }
                        d.child(
                            div()
                                .text_sm()
                                .text_color(t.faint)
                                .when(chart, |d| {
                                    d.font_family(DISPLAY).font_weight(FontWeight::EXTRA_BOLD).text_size(px(30.)).text_color(t.text)
                                })
                                .group_hover(g.clone(), |s| s.opacity(0.))
                                .child(format!("{}", if album && item.track > 0 { item.track } else { ix as u64 + 1 })),
                        )
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .opacity(0.)
                                .group_hover(g.clone(), |s| s.opacity(1.))
                                .child(icon("play-fill", 14., t.text)),
                        )
                    }),
            )
            .when(!album, |d| d.child(cover(item, if chart { 48. } else { 42. }, current, window, cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .min_w_0()
                                    .text_sm()
                                    .font_weight(if current { FontWeight::BOLD } else { FontWeight::MEDIUM })
                                    .truncate()
                                    .child(item.name.clone()),
                            )
                            .when(item.explicit, |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .px(px(4.))
                                        .rounded(px(3.))
                                        .bg(t.hover)
                                        .text_color(t.muted)
                                        .text_size(px(10.))
                                        .child("E"),
                                )
                            }),
                    )
                    .when(!album || page.hero.as_ref().is_some_and(|h| h.artist != item.artist), |d| {
                        d.child(div().text_xs().text_color(t.muted).truncate().child(item.artist.clone()))
                    }),
            )
            .when(!album && !chart && self.width(window) > 700., |d| {
                d.child(div().flex_1().min_w_0().text_sm().text_color(t.muted).truncate().child(item.album.clone()))
            })
            .child(div().opacity(0.).group_hover(g, |s| s.opacity(1.)).child(
                icon_btn("row-more", "ellipsis", "Więcej", 15., true, cx).on_click(cx.listener(move |a, e: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    a.item_menu(&menu2, e.position(), cx)
                })),
            ))
            .child(div().w(px(44.)).flex_none().text_right().text_sm().text_color(t.muted).child(if item.ms > 0 {
                clock(item.ms as f64 / 1000.)
            } else {
                String::new()
            }))
            .on_click(cx.listener(move |a, _, _, cx| if current { a.toggle(cx) } else { a.play_from(sec, ix, cx) }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |a, e: &MouseDownEvent, _, cx| a.item_menu(&menu, e.position, cx)))
            .into_any_element()
    }

    fn hero(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let t = t(cx);
        let page = self.page();
        let Some(h) = page.hero.clone() else { return div().into_any_element() };
        let artist = h.kind == Kind::Artist;
        let tracks = page.sections.first().filter(|s| s.layout == Layout::Tracks && s.title.is_empty());
        let mut info = vec![h.info.to_string()];
        if let Some(s) = tracks {
            let min = s.items.iter().map(|i| i.ms).sum::<u64>() / 60000;
            let plus = if s.next.is_some() { "+" } else { "" };
            info.push(format!("Utwory: {}{plus}", s.items.len()));
            info.push(if min >= 60 { format!("{} godz. {} min{plus}", min / 60, min % 60) } else { format!("{min} min{plus}") });
        }
        info.retain(|s| !s.is_empty());
        let n = h.name.chars().count();
        let size = if n > 40 {
            32.
        } else if n > 22 {
            42.
        } else {
            58.
        };
        let (h1, h2, h3, h4) = (h.clone(), h.clone(), h.clone(), h.clone());
        div()
            .mx(px(PAD))
            .mt_2()
            .mb_5()
            .flex()
            .gap_8()
            .child(cover(&h, 236., true, window, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .justify_end()
                    .pb_2()
                    .child(
                        div()
                            .font_family(DISPLAY)
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .text_size(px(size))
                            .line_height(relative(1.04))
                            .line_clamp(3)
                            .child(h.name.clone()),
                    )
                    .when(!artist && !h.artist.is_empty(), |d| {
                        d.child(
                            div()
                                .id("hero-artist")
                                .mt_2()
                                .text_lg()
                                .text_color(t.muted)
                                .when(h.kind == Kind::Album, |d| {
                                    d.cursor_pointer()
                                        .hover(|s| s.text_color(t.text))
                                        .on_click(cx.listener(move |a, _, _, cx| a.open_related(&h4, true, cx)))
                                })
                                .child(h.artist.clone()),
                        )
                    })
                    .child(div().mt_1().text_sm().text_color(t.faint).child(info.join("  ·  ")))
                    .child(
                        div()
                            .mt_5()
                            .flex()
                            .items_center()
                            .gap_2()
                            .when(!artist, |d| {
                                d.child(
                                    button("hero-play", Some("play-fill"), "Odtwórz", Tone::Main, cx)
                                        .on_click(cx.listener(move |a, _, _, cx| a.play_item(&h1, Some(false), cx))),
                                )
                                .child(
                                    button("hero-shuffle", Some("shuffle"), "Losowo", Tone::Soft, cx)
                                        .on_click(cx.listener(move |a, _, _, cx| a.play_item(&h2, Some(true), cx))),
                                )
                            })
                            .when(artist, |d| {
                                let sec = page.sections.iter().position(|s| s.layout == Layout::Tracks);
                                d.when_some(sec, |d, s| {
                                    d.child(
                                        button("hero-play", Some("play-fill"), "Popularne utwory", Tone::Main, cx)
                                            .on_click(cx.listener(move |a, _, _, cx| a.play_from(s, 0, cx))),
                                    )
                                })
                            })
                            .child(
                                button("hero-more", Some("ellipsis"), "Więcej", Tone::Soft, cx)
                                    .on_click(cx.listener(move |a, e: &ClickEvent, _, cx| a.item_menu(&h3, e.position(), cx))),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn toggle_row(
        &self,
        id: &'static str,
        title: &'static str,
        note: &'static str,
        on: bool,
        cx: &mut Context<Self>,
        f: fn(&mut crate::config::Config),
    ) -> Stateful<Div> {
        let t = t(cx);
        div()
            .id(id)
            .role(Role::Switch)
            .aria_label(title)
            .py_3()
            .flex()
            .items_center()
            .justify_between()
            .gap_6()
            .border_b_1()
            .border_color(t.line)
            .cursor_pointer()
            .child(
                div()
                    .flex_1()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().text_sm().text_color(t.muted).child(note)),
            )
            .child(
                div()
                    .w(px(44.))
                    .h(px(24.))
                    .flex_none()
                    .rounded_full()
                    .p(px(3.))
                    .flex()
                    .when(on, |d| d.justify_end().bg(t.text))
                    .when(!on, |d| d.bg(t.hover))
                    .child(div().size(px(18.)).rounded_full().bg(if on { t.bg } else { t.muted })),
            )
            .on_click(cx.listener(move |a, _, window, cx| a.update_config(f, window, cx)))
    }

    fn settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = t(cx);
        let c = &self.config;
        let head = |s: &'static str| div().mt_8().mb_2().font_family(DISPLAY).font_weight(FontWeight::BOLD).text_xl().child(s);
        let autoplay = c.autoplay;
        let keys = [
            ("Spacja", "Odtwórz lub wstrzymaj"),
            ("← →", "Przewiń o 10 sekund"),
            ("Ctrl ← →", "Poprzedni, następny"),
            ("Ctrl ↑ ↓", "Głośność"),
            ("Ctrl F", "Szukaj"),
            ("S, R", "Losowo, powtarzanie"),
            ("N, Q", "Teraz gra, kolejka"),
            ("U", "Ulubione utwory"),
            ("1 do 6", "Widoki i ustawienia"),
        ];
        div()
            .px(px(PAD))
            .pt_8()
            .max_w(px(760.))
            .child(div().font_family(DISPLAY).font_weight(FontWeight::EXTRA_BOLD).text_size(px(44.)).child("Ustawienia"))
            .child(head("Konto Apple"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_6()
                    .child(div().flex_1().text_sm().text_color(t.muted).child(if self.auth {
                        format!("Zalogowano. Region katalogu: {}.", self.storefront.to_uppercase())
                    } else {
                        "Logowanie odbywa się w oknie ze stroną Apple. Riffle nie widzi hasła.".into()
                    }))
                    .child(if self.auth {
                        button("logout", Some("log-out"), "Wyloguj się", Tone::Soft, cx).on_click(cx.listener(|a, _, _, cx| a.logout(cx)))
                    } else {
                        button("login", Some("log-in"), "Zaloguj się przez Apple", Tone::Main, cx)
                            .on_click(cx.listener(|a, _, _, cx| a.apple(None, cx)))
                    }),
            )
            .child(head("Wygląd"))
            .child(self.toggle_row("light", "Jasny motyw", "Biel zamiast czerni.", c.light, cx, |c| c.light = !c.light))
            .child(self.toggle_row(
                "mono",
                "Czarno-białe okładki",
                "Kolor wraca po najechaniu i dla granego utworu.",
                c.mono_art,
                cx,
                |c| c.mono_art = !c.mono_art,
            ))
            .child(self.toggle_row(
                "anim",
                "Ruchomy pierścień",
                "Wyłącz, żeby jeszcze mniej obciążać komputer.",
                c.animate,
                cx,
                |c| c.animate = !c.animate,
            ))
            .child(head("Odtwarzanie"))
            .child(self.toggle_row(
                "hq",
                "Wysoka jakość",
                "AAC 256 kb/s. Po wyłączeniu 64 kb/s i mniej danych.",
                c.high_quality,
                cx,
                |c| c.high_quality = !c.high_quality,
            ))
            .child(
                self.toggle_row("ap", "Graj dalej", "Po końcu kolejki dobieraj podobne utwory.", autoplay, cx, |c| {
                    c.autoplay = !c.autoplay
                }),
            )
            .child(self.toggle_row(
                "susp",
                "Usypiaj silnik",
                "Po 30 sekundach ciszy silnik Apple zasypia: oddaje część pamięci i nie używa procesora.",
                c.suspend,
                cx,
                |c| c.suspend = !c.suspend,
            ))
            .child(head("Status na Discordzie"))
            .child(div().text_sm().text_color(t.muted).child(
                "Pokazuje na Twoim profilu utwór, wykonawcę i okładkę. Załóż aplikację na discord.com/developers, \
                 nazwij ją Riffle i wklej jej ID. Puste pole wyłącza status.",
            ))
            .child(
                div()
                    .mt_3()
                    .w(px(280.))
                    .px_2()
                    .h(px(40.))
                    .flex()
                    .items_center()
                    .rounded_lg()
                    .border_1()
                    .border_color(t.line)
                    .child(Input::new(&self.discord_input).appearance(false)),
            )
            .child(head("Skróty"))
            .children(keys.map(|(k, v)| {
                div()
                    .py_1()
                    .flex()
                    .text_sm()
                    .child(div().w(px(140.)).font_weight(FontWeight::SEMIBOLD).child(k))
                    .child(div().text_color(t.muted).child(v))
            }))
            .child(
                div()
                    .mt_8()
                    .text_xs()
                    .text_color(t.faint)
                    .child("Riffle jest niezależnym klientem i nie jest powiązana z Apple Inc. Apple Music to znak towarowy Apple Inc."),
            )
            .into_any_element()
    }

    /// List items size to their content, so every row gets a full-width wrapper.
    fn row(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        div().w_full().flex().flex_col().child(self.row_content(n, window, cx)).into_any_element()
    }

    fn row_content(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = t(cx);
        let Some(&row) = self.page().rows.get(n) else { return div().into_any_element() };
        if n + 3 >= self.page().rows.len() {
            cx.defer_in(window, |a, _, cx| a.load_more(cx));
        }
        let cols = self.page().cols;
        let w = ((self.width(window) - GAP * (cols as f32 - 1.)) / cols as f32).floor();
        let page = self.page();
        match row {
            Row::Hero => self.hero(window, cx),
            Row::Settings => self.settings(cx),
            Row::Tracks(s, i) => self.track_row(s, i, false, window, cx),
            Row::Pair(s, i) => {
                let second = i + 1 < page.sections[s].items.len();
                div().px(px(PAD - 12.)).flex().gap_4().child(self.track_row(s, i, true, window, cx)).child(if second { self.track_row(s, i + 1, true, window, cx) } else { div().flex_1().into_any_element() }).into_any_element()
            }
            Row::Space => div().h(px(48.)).into_any_element(),
            Row::Spinner => div().p(px(PAD)).pt_8().flex().items_center().gap_3().text_sm().text_color(t.faint).child(icon("loader-circle", 16., t.faint)).child(if self.ready { "Wczytuję…" } else if self.apple_window { "Dokończ w oknie Apple" } else { "Łączę z Apple Music…" }).into_any_element(),
            Row::Empty => div().p(px(PAD)).pt_8().text_color(t.muted).child(match &page.route {
                Route::Library(_) if !self.auth => "Zaloguj się, żeby zobaczyć swoją bibliotekę.",
                Route::Library(_) => "Tu jeszcze nic nie ma. Dodaj muzykę z katalogu.",
                Route::Search { .. } => "Brak wyników. Sprawdź pisownię albo szukaj krócej.",
                _ => "Apple Music nic tu nie zwróciło.",
            }).into_any_element(),
            Row::Error => div()
                .p(px(PAD))
                .pt_8()
                .flex()
                .flex_col()
                .items_start()
                .gap_3()
                .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(if matches!(page.route, Route::Library(_)) && !self.auth { "Biblioteka czeka na zalogowanie" } else { "Nie udało się tego wczytać" }))
                .child(div().text_sm().text_color(t.muted).child(page.error.clone().unwrap_or_default()))
                .child(if self.auth || !matches!(page.route, Route::Library(_)) {
                    button("retry", Some("refresh-cw"), "Spróbuj ponownie", Tone::Soft, cx).on_click(cx.listener(|a, _, _, cx| a.reload(cx)))
                } else {
                    button("err-login", Some("log-in"), "Zaloguj się przez Apple", Tone::Main, cx).on_click(cx.listener(|a, _, _, cx| a.apple(None, cx)))
                })
                .into_any_element(),
            Row::Welcome => div()
                .mx(px(PAD))
                .mt_4()
                .mb_2()
                .px_6()
                .py_5()
                .rounded(px(18.))
                .bg(t.raised)
                .text_color(t.text)
                .flex()
                .items_center()
                .justify_between()
                .gap_6()
                .child(div().flex_1().min_w_0().child(div().font_family(DISPLAY).font_weight(FontWeight::EXTRA_BOLD).text_size(px(28.)).line_height(relative(1.05)).child("Zagraj po swojemu")).child(div().mt_1().text_sm().text_color(t.muted).child("Zaloguj się kontem Apple z subskrypcją, a pojawią się tu Twoje miksy, biblioteka i pełne utwory. Bez logowania zagrają podglądy.")))
                .child(button("login-hero", Some("log-in"), "Zaloguj się przez Apple", Tone::Main, cx).on_click(cx.listener(|a, _, _, cx| a.apple(None, cx))))
                .into_any_element(),
            Row::Tabs => {
                let cur = match page.route { Route::Library(t) => t, _ => Tab::Recent };
                div()
                    .px(px(PAD))
                    .pt_3()
                    .pb_5()
                    .child(div().flex().flex_wrap().gap_2().children(Tab::ALL.into_iter().enumerate().map(|(i, (tab, label))| button(("tab", i), None, label, if tab == cur { Tone::Main } else { Tone::Soft }, cx).h(px(36.)).on_click(cx.listener(move |a, _, _, cx| a.open(Route::Library(tab), cx))))).when(self.auth, |d| {
                        d.child(button("new-pl", Some("plus"), "Nowa playlista", Tone::Soft, cx).h(px(36.)).on_click(cx.listener(|a, _, window, cx| {
                            a.naming = Some(None);
                            let h = a.name_input.focus_handle(cx);
                            window.focus(&h, cx);
                            cx.notify();
                        })))
                    }))
                    .into_any_element()
            }
            Row::About => div().px(px(PAD)).pt_8().max_w(px(760.)).child(div().font_family(DISPLAY).font_weight(FontWeight::BOLD).text_2xl().mb_3().child("O tej muzyce")).child(div().text_sm().line_height(relative(1.6)).text_color(t.muted).child(page.hero.as_ref().map(|h| h.about.clone()).unwrap_or_default())).into_any_element(),
            Row::Title(s) => {
                let sec = &page.sections[s];
                let shelf = sec.layout == Layout::Shelf;
                let (off, len) = (sec.offset, sec.items.len());
                let more = sec.next.clone().map(|path| Route::More { title: sec.title.clone(), layout: sec.layout, path });
                div()
                    .px(px(PAD))
                    .pt_8()
                    .pb_3()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().font_family(DISPLAY).font_weight(FontWeight::BOLD).text_size(px(28.)).min_w_0().truncate().child(sec.title.clone()))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .when_some(more, |d, r| d.child(div().id(("all", s)).px_3().text_sm().text_color(t.muted).cursor_pointer().hover(|s| s.text_color(t.text)).child("Pokaż wszystko").on_click(cx.listener(move |a, _, _, cx| a.open(r.clone(), cx)))))
                            .when(shelf && len > cols, |d| {
                                d.child(icon_btn(("sl", s), "chevron-left", "Wcześniejsze", 16., off > 0, cx).on_click(cx.listener(move |a, _, _, cx| a.page_shelf(s, false, cx))))
                                    .child(icon_btn(("sr", s), "chevron-right", "Kolejne", 16., off + cols < len, cx).on_click(cx.listener(move |a, _, _, cx| a.page_shelf(s, true, cx))))
                            }),
                    )
                    .into_any_element()
            }
            Row::Cards(s, start) => {
                let sec = &page.sections[s];
                let start = if start == usize::MAX { sec.offset } else { start };
                let id = page.id;
                let cards: Vec<_> = sec.items.iter().enumerate().skip(start).take(cols).map(|(i, it)| self.card(it, format!("c{id}-{s}-{i}"), w, window, cx).into_any_element()).collect();
                div().px(px(PAD)).pb_5().flex().gap(px(GAP)).children(cards).into_any_element()
            }
            Row::Words(s) => {
                let words = page.sections[s].items.iter().enumerate().map(|(i, it)| {
                    let g = it.clone();
                    div().id(("word", i)).role(Role::Link).font_family(DISPLAY).font_weight(FontWeight::EXTRA_BOLD).text_size(px(30.)).line_height(relative(1.25)).text_color(t.faint).cursor_pointer().hover(|s| s.text_color(t.text)).child(it.name.clone()).on_click(cx.listener(move |a, _, _, cx| a.activate(&g, cx)))
                }).collect::<Vec<_>>();
                div().px(px(PAD)).pt_3().pb_5().flex().flex_wrap().gap_x(px(26.)).gap_y(px(6.)).children(words).into_any_element()
            }
        }
    }

    pub fn page_shelf(&mut self, s: usize, fwd: bool, cx: &mut Context<Self>) {
        let at = self.at;
        let p = &mut self.hist[at];
        let cols = p.cols;
        if let Some(sec) = p.sections.get_mut(s) {
            let max = sec.items.len().saturating_sub(cols);
            sec.offset = if fwd { (sec.offset + cols).min(max) } else { sec.offset.saturating_sub(cols) };
        }
        cx.notify();
    }

    /// Menus, dialogs, suggestions and toasts, drawn above everything else.
    pub fn overlays(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = t(cx);
        let mut out = vec![];
        if !self.suggestions.is_empty() {
            out.push(
                div()
                    .absolute()
                    .top(px(52.))
                    .left(px(560.))
                    .w(px(400.))
                    .p_1()
                    .rounded_xl()
                    .bg(t.raised)
                    .border_1()
                    .border_color(t.line)
                    .shadow_lg()
                    .occlude()
                    .children(self.suggestions.iter().cloned().enumerate().map(|(i, s)| {
                        div()
                            .id(("sug", i))
                            .px_3()
                            .py_2()
                            .flex()
                            .items_center()
                            .gap_3()
                            .rounded_lg()
                            .text_sm()
                            .cursor_pointer()
                            .hover(|s| s.bg(t.hover))
                            .child(icon("search", 13., t.faint))
                            .child(s.clone())
                            .on_click(cx.listener(move |a, _, window, cx| a.pick_suggestion(s.clone(), window, cx)))
                    }))
                    .on_mouse_down_out(cx.listener(|a, _, _, cx| {
                        a.suggestions.clear();
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        if let Some(m) = &self.menu {
            let head = m.head.as_ref().map(|i| {
                div()
                    .p_2()
                    .mb_1()
                    .flex()
                    .items_center()
                    .gap_3()
                    .border_b_1()
                    .border_color(t.line)
                    .child(cover(i, 38., false, window, cx))
                    .child(
                        div()
                            .min_w_0()
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).truncate().child(i.name.clone()))
                            .child(div().text_xs().text_color(t.muted).truncate().child(i.subtitle())),
                    )
            });
            let rows = m
                .entries
                .iter()
                .enumerate()
                .map(|(i, (ico, label, f))| {
                    let f = f.clone();
                    div()
                        .id(("menu", i))
                        .role(Role::MenuItem)
                        .px_2()
                        .py(px(7.))
                        .flex()
                        .items_center()
                        .gap_3()
                        .rounded_md()
                        .text_sm()
                        .cursor_pointer()
                        .hover(|s| s.bg(t.hover))
                        .child(icon(ico, 15., t.muted))
                        .child(div().min_w_0().truncate().child(label.clone()))
                        .on_click(cx.listener(move |a, _, window, cx| {
                            a.menu = None;
                            f(a, window, cx);
                            cx.notify();
                        }))
                })
                .collect::<Vec<_>>();
            out.push(
                deferred(
                    anchored().position(m.at).snap_to_window_with_margin(px(8.)).child(
                        div()
                            .id("menu")
                            .w(px(264.))
                            .max_h(px(540.))
                            .overflow_y_scroll()
                            .p(px(6.))
                            .rounded_xl()
                            .bg(t.raised)
                            .border_1()
                            .border_color(t.line)
                            .shadow_lg()
                            .occlude()
                            .children(head)
                            .children(rows)
                            .on_mouse_down_out(cx.listener(|a, _, _, cx| {
                                a.menu = None;
                                cx.notify();
                            })),
                    ),
                )
                .with_priority(2)
                .into_any_element(),
            );
        }
        if self.naming.is_some() {
            out.push(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .bg(gpui::black().opacity(0.6))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .w(px(400.))
                            .p_6()
                            .rounded_xl()
                            .bg(t.raised)
                            .border_1()
                            .border_color(t.line)
                            .child(div().font_family(DISPLAY).font_weight(FontWeight::BOLD).text_2xl().child("Nowa playlista"))
                            .child(
                                div()
                                    .mt_4()
                                    .px_2()
                                    .h(px(40.))
                                    .flex()
                                    .items_center()
                                    .rounded_lg()
                                    .border_1()
                                    .border_color(t.muted)
                                    .child(Input::new(&self.name_input).appearance(false)),
                            )
                            .child(
                                div()
                                    .mt_5()
                                    .flex()
                                    .justify_end()
                                    .gap_2()
                                    .child(button("cancel", None, "Anuluj", Tone::Soft, cx).on_click(cx.listener(|a, _, window, cx| {
                                        a.naming = None;
                                        window.focus(&a.focus, cx);
                                        cx.notify();
                                    })))
                                    .child(
                                        button("create", None, "Utwórz playlistę", Tone::Main, cx)
                                            .on_click(cx.listener(|a, _, window, cx| a.create_playlist(window, cx))),
                                    ),
                            ),
                    )
                    .into_any_element(),
            );
        }
        let sleep = match &self.sleep {
            Some(Sleep::At(at, _)) if self.toast.is_none() && self.now_open => Some(SharedString::from(format!(
                "Cisza za {} min",
                at.saturating_duration_since(std::time::Instant::now()).as_secs() / 60 + 1
            ))),
            _ => None,
        };
        if let Some(s) = self.toast.clone().or(sleep) {
            out.push(
                div()
                    .absolute()
                    .bottom(px(BAR_H + 16.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .px_4()
                            .py_2()
                            .max_w(px(560.))
                            .rounded_full()
                            .bg(t.text)
                            .text_color(t.bg)
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .shadow_lg()
                            .child(s),
                    )
                    .into_any_element(),
            );
        }
        out
    }
}

impl Render for Riffle {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cols = ((self.width(window) + GAP) / (168. + GAP)).floor().clamp(2., 10.) as usize;
        self.set_cols(cols, cx);
        let t = t(cx);
        let page = self.page();
        let title = match &page.route {
            Route::Genre(g) => Some(g.name.clone()),
            Route::More { title, .. } => Some(title.clone()),
            Route::Search { term, .. } if !term.is_empty() => Some(term.clone()),
            _ => None,
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(t.bg)
            .child(
                div()
                    .w_full()
                    .flex_none()
                    .when(self.queue_open, |d| d.mr(px(-QUEUE_W)).w(window.viewport_size().width))
                    .child(self.top(window, cx)),
            )
            .when(self.queue_open, |d| d.pr(px(QUEUE_W)))
            .when_some(title, |d, s: SharedString| {
                d.child(
                    div()
                        .px(px(PAD))
                        .pt_3()
                        .pb_1()
                        .font_family(DISPLAY)
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_size(px(40.))
                        .line_height(relative(1.1))
                        .truncate()
                        .child(s),
                )
            })
            .child(
                list(page.list.clone(), cx.processor(|this, ix: usize, window, cx| this.row(ix, window, cx))).flex_1().min_h_0().w_full(),
            )
    }
}
