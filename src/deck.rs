//! Everything you play with: the progress ring, the stage next to every page and the mini window.

use std::{f32::consts::TAU, time::Duration};

use gpui::{prelude::*, *};

use crate::{
    app::Riffle,
    model::{Item, Kind, clock},
    player::Player,
    ui::*,
};

pub const BAR_H: f32 = 88.;
pub const TOP_H: f32 = 60.;
pub const QUEUE_W: f32 = 320.;

// ---- stage -------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Bar,
    Queue,
    Full,
    Mini,
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Seek,
    Volume,
}

pub struct Deck {
    app: Entity<Riffle>,
    player: Entity<Player>,
    mode: Mode,
    drag: Option<(Drag, f32)>,
    phase: f32,
}

/// Where a point lands on a control, 0 to 1. `strict` limits it to the visible part.
type Locate = std::rc::Rc<dyn Fn(Point<Pixels>, bool) -> Option<f32>>;

/// Adds an annular sector to a fill path.
fn sector(p: &mut PathBuilder, c: Point<Pixels>, a0: f32, a1: f32, r0: f32, r1: f32) {
    let at = |a: f32, r: f32| point(c.x + px(r * a.sin()), c.y - px(r * a.cos()));
    p.move_to(at(a0, r0));
    p.line_to(at(a0, r1));
    p.line_to(at(a1, r1));
    p.line_to(at(a1, r0));
    p.close();
}

impl Deck {
    pub fn new(app: Entity<Riffle>, mode: Mode, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let player = app.read(cx).player.clone();
        cx.observe(&player, |this, _, cx| {
            if this.visible(cx) {
                cx.notify()
            }
        })
        .detach();
        cx.observe(&app, |_, _, cx| cx.notify()).detach();
        // The ring ripples only while music plays in a focused window; otherwise this loop idles.
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let Ok(live) = this.update_in(cx, |this, window, cx| {
                    let live = this.visible(cx)
                        && matches!(this.mode, Mode::Full | Mode::Mini)
                        && this.app.read(cx).config.animate
                        && window.is_window_active()
                        && this.player.read(cx).playing();
                    if live {
                        this.phase += 0.3;
                        cx.notify();
                    }
                    live
                }) else {
                    break;
                };
                cx.background_executor().timer(Duration::from_millis(if live { 80 } else { 600 })).await;
            }
        })
        .detach();
        Self { app, player, mode, drag: None, phase: 0. }
    }

    fn visible(&self, cx: &App) -> bool {
        let open = self.app.read(cx).now_open;
        match self.mode {
            Mode::Bar => !open,
            Mode::Queue => !open && self.app.read(cx).queue_open,
            Mode::Full => open,
            Mode::Mini => true,
        }
    }

    fn finish_drag(&mut self, cx: &mut Context<Self>) {
        if let Some((d, v)) = self.drag.take() {
            self.app.update(cx, |a, cx| match d {
                Drag::Seek => {
                    let dur = a.player.read(cx).dur;
                    if dur > 0. {
                        a.seek(v as f64 * dur, cx)
                    }
                }
                Drag::Volume => a.config.save(),
            });
            cx.notify();
        }
    }

    fn drag_to(&mut self, d: Drag, v: f32, cx: &mut Context<Self>) {
        self.drag = Some((d, v));
        if d == Drag::Volume {
            self.app.update(cx, |a, cx| a.set_volume(v, cx));
        }
        cx.notify();
    }

    fn listen(me: Entity<Self>, d: Drag, active: bool, hit: Hitbox, locate: Locate, window: &mut Window) {
        let (m, l) = (me.clone(), locate.clone());
        window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble
                && e.button == MouseButton::Left
                && hit.is_hovered(window)
                && let Some(v) = l(e.position, true)
            {
                m.update(cx, |s, cx| s.drag_to(d, v, cx));
                cx.stop_propagation();
            }
        });
        if active {
            let m = me.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    m.update(cx, |s, cx| match locate(e.position, false) {
                        Some(v) if e.dragging() => s.drag_to(d, v, cx),
                        _ => s.finish_drag(cx),
                    });
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    me.update(cx, |s, cx| s.finish_drag(cx));
                }
            });
        }
    }

    /// 88 bars around the cover: the played ones light up. Drag around to seek.
    fn ring(&self, size: f32, item: Option<&Item>, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = t(cx);
        let p = self.player.read(cx);
        let playing = p.playing() && self.app.read(cx).config.animate;
        let value = match self.drag {
            Some((Drag::Seek, v)) => v,
            _ => p.progress(),
        }
        .clamp(0., 1.);
        let active = matches!(self.drag, Some((Drag::Seek, _)));
        let (phase, me) = (self.phase, cx.entity());
        let half = size / 2.;
        let (r0, long, short) = (half * 0.79, half * 0.955, half * 0.885);
        let art = size * 0.73;
        div()
            .id("ring")
            .role(Role::Slider)
            .aria_label("Pozycja w utworze")
            .aria_numeric_value(value as f64)
            .relative()
            .size(px(size))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(
                canvas(
                    |b, window, _| window.insert_hitbox(b, HitboxBehavior::Normal),
                    move |b, hit, window, _| {
                        let c = b.center();
                        let step = TAU / 88.;
                        let head = value * 88.;
                        let (mut lit, mut dim) = (PathBuilder::fill(), PathBuilder::fill());
                        let mut any = false;
                        for i in 0..88 {
                            let black = matches!(i % 12, 1 | 3 | 6 | 8 | 10);
                            let on = (i as f32) < head;
                            // A gentle travelling wave, strongest right at the playhead.
                            let near = (-((i as f32 - head) / 5.).powi(2)).exp();
                            let wave = if playing && on {
                                half * (0.012 * (i as f32 * 0.7 - phase).sin() + 0.035 * near * (0.6 + 0.4 * (phase * 1.3).sin()))
                            } else {
                                0.
                            };
                            let r1 = if black { short } else { long } + wave;
                            let a = i as f32 * step;
                            let path = if on {
                                any = true;
                                &mut lit
                            } else {
                                &mut dim
                            };
                            sector(path, c, a + step * 0.14, a + step * 0.86, r0, r1);
                        }
                        if let Ok(p) = dim.build() {
                            window.paint_path(p, t.hover);
                        }
                        if any && let Ok(p) = lit.build() {
                            window.paint_path(p, t.text);
                        }
                        let locate: Locate = std::rc::Rc::new(move |p, strict| {
                            let (x, y) = (f32::from(p.x - c.x), f32::from(p.y - c.y));
                            let d = x.hypot(y);
                            (!strict || (d >= r0 - 4. && d <= half)).then(|| (x.atan2(-y) / TAU).rem_euclid(1.))
                        });
                        window.set_cursor_style(
                            if locate(window.mouse_position(), true).is_some() { CursorStyle::PointingHand } else { CursorStyle::Arrow },
                            &hit,
                        );
                        Self::listen(me, Drag::Seek, active, hit, locate, window);
                    },
                )
                .absolute()
                .size_full(),
            )
            .map(|d| match item {
                Some(i) => d.child(disc(i, art, window, cx)),
                None => {
                    d.child(div().size(px(art)).rounded_full().bg(t.panel).flex().items_center().justify_center().child(
                        div().font_family(DISPLAY).font_weight(FontWeight::EXTRA_BOLD).text_color(t.faint).text_2xl().child("Cisza"),
                    ))
                }
            })
    }

    /// Volume as a row of rising ticks.
    fn volume(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = t(cx);
        let v = self.app.read(cx).config.volume;
        let (me, active) = (cx.entity(), matches!(self.drag, Some((Drag::Volume, _))));
        div()
            .id("volume")
            .role(Role::Slider)
            .aria_label("Głośność")
            .aria_numeric_value(v as f64)
            .flex_1()
            .h(px(26.))
            .cursor_pointer()
            .child(
                canvas(
                    |b, window, _| window.insert_hitbox(b, HitboxBehavior::Normal),
                    move |b, hit, window, _| {
                        let n = 26;
                        let w = f32::from(b.size.width) / n as f32;
                        for i in 0..n {
                            let h = 5. + 17. * i as f32 / (n - 1) as f32;
                            let on = (i as f32) < v * n as f32;
                            let r = Bounds::new(point(b.left() + px(i as f32 * w), b.bottom() - px(h + 2.)), size(px(w * 0.55), px(h)));
                            window.paint_quad(fill(r, if on { t.text } else { t.hover }).corner_radii(px(1.5)));
                        }
                        let (x0, full) = (b.left(), f32::from(b.size.width).max(1.));
                        let locate: Locate = std::rc::Rc::new(move |p, _| Some((f32::from(p.x - x0) / full).clamp(0., 1.)));
                        Self::listen(me, Drag::Volume, active, hit, locate, window);
                    },
                )
                .size_full(),
            )
    }

    fn act(&self, f: impl Fn(&mut Riffle, &mut Context<Riffle>) + 'static) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let app = self.app.clone();
        move |_, _, cx| {
            app.update(cx, |a, cx| f(a, cx));
            cx.stop_propagation();
        }
    }

    fn times(&self, cx: &App) -> (String, String) {
        let p = self.player.read(cx);
        let pos = match self.drag {
            Some((Drag::Seek, v)) => v as f64 * p.dur,
            _ => p.position(),
        };
        let left = if p.dur > 0. {
            format!("-{}", clock(p.dur - pos))
        } else if p.playing() {
            "na żywo".into()
        } else {
            String::new()
        };
        (clock(pos), left)
    }

    fn transport(&self, big: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = t(cx);
        let p = self.player.read(cx);
        let (s, main) = if big { (24., 72.) } else { (18., 46.) };
        let glyph = if p.loading() {
            "loader-circle"
        } else if p.playing() {
            "pause-fill"
        } else {
            "play-fill"
        };
        let (shuffle, repeat, playing) = (p.shuffle, p.repeat, p.playing());
        div()
            .flex()
            .items_center()
            .gap(px(if big { 12. } else { 6. }))
            .child(
                icon_btn("shuffle", "shuffle", "Losowo (S)", s - 3., shuffle, cx)
                    .when(shuffle, |d| d.bg(t.hover))
                    .on_click(self.act(|a, cx| a.toggle_shuffle(cx))),
            )
            .child(icon_btn("prev", "skip-back-fill", "Poprzedni (Ctrl+←)", s, true, cx).on_click(self.act(|a, _| a.skip(false))))
            .child(
                div()
                    .id("play")
                    .role(Role::Button)
                    .aria_label(if playing { "Pauza" } else { "Odtwórz" })
                    .size(px(main))
                    .flex_none()
                    .rounded_full()
                    .bg(t.text)
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.88))
                    .active(|s| s.opacity(0.7))
                    .child(icon(glyph, main * 0.38, t.bg))
                    .on_click(self.act(|a, cx| a.toggle(cx))),
            )
            .child(icon_btn("next", "skip-forward-fill", "Następny (Ctrl+→)", s, true, cx).on_click(self.act(|a, _| a.skip(true))))
            .child(
                icon_btn("repeat", if repeat == 1 { "repeat-1" } else { "repeat" }, "Powtarzanie (R)", s - 3., repeat != 0, cx)
                    .when(repeat != 0, |d| d.bg(t.hover))
                    .on_click(self.act(|a, cx| a.cycle_repeat(cx))),
            )
    }

    /// Love, menu, lyrics, sleep timer, mini window.
    fn tools(&self, size: f32, item: &Item, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let loved = self.player.read(cx).rating == 1;
        let sleep = self.app.read(cx).sleep.is_some();
        let (i1, i2, a1, a2, a3) = (item.clone(), item.clone(), self.app.clone(), self.app.clone(), self.app.clone());
        div()
            .flex()
            .items_center()
            .child(
                icon_btn("love", if loved { "heart-fill" } else { "heart" }, "Lubię to", size, true, cx)
                    .on_click(self.act(move |a, cx| a.rate(i1.clone(), !loved as i64, cx))),
            )
            .child(icon_btn("lyrics", "mic-vocal", "Tekst w oknie Apple Music", size, true, cx).on_click(self.act(|a, cx| {
                let url = a.player.read(cx).now.as_ref().and_then(|i| i.url.clone()).map(|u| u.to_string());
                a.apple(url, cx)
            })))
            .child(
                icon_btn("sleep", "moon", "Wyłącznik czasowy", size, true, cx)
                    .when(sleep, |d| d.bg(t(cx).hover))
                    .on_click(move |e, _, cx| a1.update(cx, |a, cx| a.sleep_menu(e.position(), cx))),
            )
            .child(
                icon_btn("mini", "picture-in-picture-2", "Mini odtwarzacz", size, true, cx)
                    .on_click(move |_, _, cx| crate::toggle_mini(&a2, cx)),
            )
            .child(
                icon_btn("now-more", "ellipsis", "Więcej", size, true, cx)
                    .on_click(move |e, _, cx| a3.update(cx, |a, cx| a.item_menu(&i2, e.position(), cx))),
            )
    }

    fn names(&self, item: &Item, size: f32, cx: &mut Context<Self>) -> Div {
        let t = t(cx);
        let (i, i2) = (item.clone(), item.clone());
        div()
            .min_w_0()
            .child(
                div()
                    .id("now-title")
                    .font_family(DISPLAY)
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .text_size(px(size))
                    .line_height(relative(1.06))
                    .line_clamp(if size > 40. { 3 } else { 2 })
                    .cursor_pointer()
                    .child(item.name.clone())
                    .tooltip(tip("Przejdź do albumu"))
                    .on_click(self.act(move |a, cx| a.open_related(&i2, false, cx))),
            )
            .child(
                div()
                    .id("now-artist")
                    .mt_1()
                    .text_size(px((size * 0.4).max(14.)))
                    .text_color(t.muted)
                    .truncate()
                    .cursor_pointer()
                    .hover(|s| s.text_color(t.text))
                    .child(item.artist.clone())
                    .on_click(self.act(move |a, cx| a.open_related(&i, true, cx))),
            )
    }

    fn queue(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = t(cx);
        let p = self.player.read(cx);
        let first = if p.queue.is_empty() { 0 } else { p.index + 1 };
        let items: Vec<_> = p.upcoming().iter().take(40).cloned().collect();
        let autoplay = self.app.read(cx).config.autoplay;
        let empty = items.is_empty();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .px_2()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().font_family(DISPLAY).font_weight(FontWeight::BOLD).text_lg().child("Zaraz zagra"))
                    .child(
                        icon_btn("autoplay", "infinity", "Po końcu kolejki graj podobne", 16., autoplay, cx)
                            .when(autoplay, |d| d.bg(t.hover))
                            .on_click(self.act(move |a, cx| a.set_autoplay(!autoplay, cx))),
                    ),
            )
            .child(
                div()
                    .id("queue")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .when(empty, |d| {
                        d.child(
                            div()
                                .px_2()
                                .text_sm()
                                .text_color(t.faint)
                                .child("Kolejka jest pusta. Kliknij utwór prawym przyciskiem, żeby go tu dodać."),
                        )
                    })
                    .children(items.into_iter().enumerate().map(|(n, i)| {
                        let ix = first + n;
                        let (g, menu, app) = (SharedString::from(format!("q{n}")), i.clone(), self.app.clone());
                        div()
                            .id(("q", n))
                            .group(g.clone())
                            .px_2()
                            .py(px(5.))
                            .rounded_lg()
                            .flex()
                            .items_center()
                            .gap_3()
                            .cursor_pointer()
                            .hover(|s| s.bg(t.hover))
                            .child(cover(&i, 36., false, window, cx))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(i.name.clone()))
                                    .child(div().text_xs().text_color(t.muted).truncate().child(i.artist.clone())),
                            )
                            .child(
                                div().opacity(0.).group_hover(g, |s| s.opacity(1.)).child(
                                    icon_btn(("qx", n), "x", "Usuń z kolejki", 12., true, cx)
                                        .on_click(self.act(move |a, _| a.remove_from_queue(ix))),
                                ),
                            )
                            .on_click(self.act(move |a, _| a.jump(ix)))
                            .on_mouse_down(MouseButton::Right, move |e, _, cx| app.update(cx, |a, cx| a.item_menu(&menu, e.position, cx)))
                    })),
            )
    }

    fn volume_row(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let v = self.app.read(cx).config.volume;
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                icon_btn(
                    "mute",
                    if v == 0. {
                        "volume-x"
                    } else if v < 0.5 {
                        "volume-1"
                    } else {
                        "volume-2"
                    },
                    "Wycisz",
                    16.,
                    true,
                    cx,
                )
                .on_click(self.act(|a, cx| {
                    let v = if a.config.volume == 0. { 0.5 } else { 0. };
                    a.set_volume(v, cx);
                    a.config.save();
                })),
            )
            .child(self.volume(cx))
    }

    /// A plain progress line along the top edge of the bar.
    fn line(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = t(cx);
        let (value, active) = match self.drag {
            Some((Drag::Seek, v)) => (v, true),
            _ => (self.player.read(cx).progress(), false),
        };
        let (value, me) = (value.clamp(0., 1.), cx.entity());
        div()
            .id("line")
            .role(Role::Slider)
            .aria_label("Pozycja w utworze")
            .aria_numeric_value(value as f64)
            .w_full()
            .h(px(14.))
            .flex_none()
            .cursor_pointer()
            .child(
                canvas(
                    |b, window, _| window.insert_hitbox(b, HitboxBehavior::Normal),
                    move |b, hit, window, _| {
                        let full = f32::from(b.size.width).max(1.);
                        let h = if active || hit.is_hovered(window) { 6. } else { 3. };
                        let bar = |w: f32| Bounds::new(b.origin, size(px(w), px(h)));
                        window.paint_quad(fill(bar(full), t.hover));
                        window.paint_quad(fill(bar(full * value), t.text));
                        let x0 = b.left();
                        let locate: Locate = std::rc::Rc::new(move |p, _| Some((f32::from(p.x - x0) / full).clamp(0., 1.)));
                        Self::listen(me, Drag::Seek, active, hit, locate, window);
                    },
                )
                .size_full(),
            )
    }

    fn bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = t(cx);
        let now = self.player.read(cx).now.clone();
        let (a, b) = self.times(cx);
        let queue = self.app.read(cx).queue_open;
        let loved = self.player.read(cx).rating == 1;
        let time = |s: String| div().w(px(48.)).flex_none().text_xs().text_color(t.muted).child(s);
        div()
            .h(px(BAR_H))
            .w_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(t.panel)
            .child(self.line(cx))
            .child(
                div()
                    .flex_1()
                    .px_5()
                    .pb_2()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(div().flex_1().min_w_0().flex().items_center().gap_3().map(|d| match &now {
                        Some(i) => {
                            let (i2, i3) = (i.clone(), i.clone());
                            d.child(
                                div()
                                    .id("open-now")
                                    .cursor_pointer()
                                    .child(cover(i, 52., true, window, cx))
                                    .tooltip(tip("Teraz gra (N)"))
                                    .on_click(self.act(|a, cx| a.show_now(cx))),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .child(div().text_sm().font_weight(FontWeight::BOLD).truncate().child(i.name.clone()))
                                    .child(
                                        div()
                                            .id("bar-artist")
                                            .text_sm()
                                            .text_color(t.muted)
                                            .truncate()
                                            .cursor_pointer()
                                            .hover(|s| s.text_color(t.text))
                                            .child(i.artist.clone())
                                            .on_click(self.act(move |a, cx| a.open_related(&i2, true, cx))),
                                    ),
                            )
                            .child(
                                icon_btn("love", if loved { "heart-fill" } else { "heart" }, "Lubię to", 16., true, cx)
                                    .on_click(self.act(move |a, cx| a.rate(i3.clone(), !loved as i64, cx))),
                            )
                        }
                        None => d.child(div().text_sm().text_color(t.muted).child("Wybierz coś do słuchania")),
                    }))
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(time(a).text_right())
                            .child(self.transport(false, cx))
                            .child(time(b)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap_1()
                            .child(
                                icon_btn("queue-btn", "list-music", "Kolejka (Q)", 17., true, cx).when(queue, |d| d.bg(t.hover)).on_click(
                                    self.act(|a, cx| {
                                        a.queue_open = !a.queue_open;
                                        cx.notify();
                                    }),
                                ),
                            )
                            .child(div().w(px(150.)).child(self.volume_row(cx))),
                    ),
            )
            .into_any_element()
    }

    fn side_queue(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = t(cx);
        div().w(px(QUEUE_W)).h_full().flex_none().p_3().flex().flex_col().bg(t.panel).child(self.queue(window, cx)).into_any_element()
    }

    fn full(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = t(cx);
        let now = self.player.read(cx).now.clone();
        let (a, b) = self.times(cx);
        let v = window.viewport_size();
        let ring = (f32::from(v.height) - 90.).min(f32::from(v.width) * 0.52).max(300.);
        let win = |id: &'static str, ico: &str, area: WindowControlArea| {
            div()
                .id(id)
                .w(px(46.))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .window_control_area(area)
                .hover(|s| s.bg(t.hover))
                .child(icon(ico, 14., t.muted))
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(t.bg)
            .child(
                div()
                    .h(px(52.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .child(
                        div().pl_3().child(
                            icon_btn("shrink", "chevron-down", "Wróć (Esc)", 19., true, cx).on_click(self.act(|a, cx| a.show_now(cx))),
                        ),
                    )
                    .child(div().flex_1().h_full().window_control_area(WindowControlArea::Drag))
                    .child(win("fmin", "minus", WindowControlArea::Min))
                    .child(win("fmax", "square", WindowControlArea::Max))
                    .child(win("fclose", "x", WindowControlArea::Close)),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .px(px(48.))
                    .pb(px(28.))
                    .flex()
                    .items_center()
                    .gap(px(56.))
                    .child(self.ring(ring, now.as_ref(), window, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .gap_4()
                            .when_some(now.as_ref(), |d, i| {
                                let n = i.name.chars().count();
                                d.child(self.names(
                                    i,
                                    if n > 34 {
                                        36.
                                    } else if n > 16 {
                                        50.
                                    } else {
                                        72.
                                    },
                                    cx,
                                ))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_4()
                                        .text_sm()
                                        .text_color(t.muted)
                                        .child(a)
                                        .child(div().h(px(1.)).w(px(40.)).bg(t.line))
                                        .child(b),
                                )
                                .child(
                                    div()
                                        .ml(px(-10.))
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .gap_4()
                                        .child(self.transport(true, cx))
                                        .child(self.tools(20., i, cx)),
                                )
                            })
                            .child(div().ml(px(-9.)).max_w(px(360.)).child(self.volume_row(cx)))
                            .child(div().ml(px(-8.)).flex_1().min_h_0().flex().flex_col().child(self.queue(window, cx))),
                    ),
            )
            .into_any_element()
    }

    fn mini(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = t(cx);
        let now = self.player.read(cx).now.clone();
        let p = self.player.read(cx);
        let glyph = if p.playing() { "pause-fill" } else { "play-fill" };
        let app = self.app.clone();
        div()
            .size_full()
            .bg(t.panel)
            .text_color(t.text)
            .font_family("Figtree")
            .border_1()
            .border_color(t.line)
            .px_2()
            .flex()
            .items_center()
            .gap_3()
            .window_control_area(WindowControlArea::Drag)
            .child(div().occlude().child(self.ring(118., now.as_ref(), window, cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_family(DISPLAY)
                            .font_weight(FontWeight::BOLD)
                            .text_lg()
                            .truncate()
                            .child(now.as_ref().map(|i| i.name.clone()).unwrap_or("Cisza".into())),
                    )
                    .child(div().text_xs().text_color(t.muted).truncate().child(now.map(|i| i.artist).unwrap_or_default()))
                    .child(
                        div()
                            .occlude()
                            .mt_2()
                            .ml(px(-6.))
                            .flex()
                            .child(icon_btn("mprev", "skip-back-fill", "Poprzedni", 16., true, cx).on_click(self.act(|a, _| a.skip(false))))
                            .child(
                                icon_btn("mplay", glyph, "Odtwórz lub wstrzymaj", 18., true, cx).on_click(self.act(|a, cx| a.toggle(cx))),
                            )
                            .child(
                                icon_btn("mnext", "skip-forward-fill", "Następny", 16., true, cx).on_click(self.act(|a, _| a.skip(true))),
                            ),
                    ),
            )
            .child(
                div()
                    .occlude()
                    .h_full()
                    .pt_2()
                    .child(icon_btn("mclose", "x", "Zamknij", 13., true, cx).on_click(move |_, _, cx| crate::toggle_mini(&app, cx))),
            )
            .into_any_element()
    }
}

/// Round artwork for the middle of the ring.
fn disc(item: &Item, size: f32, window: &Window, cx: &App) -> Div {
    let mut i = item.clone();
    i.kind = Kind::Artist;
    cover(&i, size, true, window, cx)
}

impl Render for Deck {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.mode {
            Mode::Bar => self.bar(window, cx),
            Mode::Queue => self.side_queue(window, cx),
            Mode::Full => self.full(window, cx),
            Mode::Mini => self.mini(window, cx),
        }
    }
}

pub fn is_current(app: &Riffle, item: &Item, cx: &App) -> bool {
    app.player
        .read(cx)
        .now
        .as_ref()
        .is_some_and(|n| item.kind == Kind::Song && (n.id == item.id || (n.catalog_id.is_some() && n.catalog_id == item.catalog_id)))
}
