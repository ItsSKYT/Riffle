//! Theme and small building blocks.

use gpui::{prelude::*, *};

use crate::{
    model::{Item, Kind},
    net::Covers,
};

#[derive(Clone, Copy)]
pub struct Theme {
    pub bg: Hsla,
    pub panel: Hsla,
    pub raised: Hsla,
    pub hover: Hsla,
    pub line: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub faint: Hsla,
}
impl Global for Theme {}

impl Theme {
    pub fn new(light: bool) -> Self {
        let c = |v: u32| Hsla::from(rgb(v));
        if light {
            Self {
                bg: c(0xf7f7f7),
                panel: c(0xededed),
                raised: c(0xffffff),
                hover: c(0xe0e0e0),
                line: c(0xd9d9d9),
                text: c(0x0d0d0d),
                muted: c(0x565656),
                faint: c(0x767676),
            }
        } else {
            Self {
                bg: c(0x0b0b0b),
                panel: c(0x131313),
                raised: c(0x1d1d1d),
                hover: c(0x282828),
                line: c(0x262626),
                text: c(0xf6f6f6),
                muted: c(0xa6a6a6),
                faint: c(0x7c7c7c),
            }
        }
    }
}

pub fn t(cx: &App) -> Theme {
    *cx.global::<Theme>()
}

pub struct ArtStyle {
    pub covers: Entity<Covers>,
    pub mono: bool,
}
impl Global for ArtStyle {}

pub const DISPLAY: &str = "Bricolage Grotesque 14pt";

pub fn icon(name: &str, size: f32, color: Hsla) -> Svg {
    svg().path(format!("icons/{name}.svg")).size(px(size)).flex_none().text_color(color)
}

pub fn icon_btn(id: impl Into<ElementId>, name: &str, label: &'static str, size: f32, on: bool, cx: &App) -> Stateful<Div> {
    let t = t(cx);
    div()
        .id(id)
        .aria_label(label)
        .role(Role::Button)
        .size(px(size * 2.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .hover(|s| s.bg(t.hover))
        .active(|s| s.opacity(0.6))
        .tooltip(tip(label))
        .child(icon(name, size, if on { t.text } else { t.faint }))
}

/// Colours of a [`button`].
#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    /// Strongest contrast against the page.
    Main,
    /// Quiet, for secondary actions.
    Soft,
}

pub fn button(id: impl Into<ElementId>, ico: Option<&str>, label: impl Into<SharedString>, tone: Tone, cx: &App) -> Stateful<Div> {
    let t = t(cx);
    let (bg, fg) = match tone {
        Tone::Main => (t.text, t.bg),
        Tone::Soft => (t.raised, t.text),
    };
    div()
        .id(id)
        .role(Role::Button)
        .h(px(42.))
        .px_4()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .rounded_full()
        .bg(bg)
        .text_color(fg)
        .text_sm()
        .font_weight(FontWeight::BOLD)
        .cursor_pointer()
        .hover(|s| s.opacity(0.9))
        .active(|s| s.opacity(0.7))
        .when_some(ico, |d, i| d.child(icon(i, 16., fg)))
        .child(label.into())
}

pub struct Tip(SharedString);
impl Render for Tip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = t(cx);
        div().mt_2().px_2().py_1().rounded_md().bg(t.text).text_color(t.bg).text_xs().font_family("Figtree").child(self.0.clone())
    }
}
pub fn tip(s: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let s = s.into();
    move |_, cx| cx.new(|_| Tip(s.clone())).into()
}

/// Artwork at an exact pixel size; `lit` shows it in colour even in mono mode.
pub fn cover(item: &Item, size: f32, lit: bool, window: &Window, cx: &App) -> Div {
    let t = t(cx);
    let art = cx.global::<ArtStyle>();
    let round = if item.kind == Kind::Artist {
        size / 2.
    } else if size < 70. {
        7.
    } else {
        14.
    };
    // A few fixed sizes keep the cache effective across layouts.
    let want = size * window.scale_factor();
    let px_size = [96, 200, 320, 480, 720].into_iter().find(|s| *s as f32 >= want).unwrap_or(720);
    let glyph = match item.kind {
        Kind::Artist => "user-round",
        Kind::Playlist => "list-music",
        Kind::Station => "radio",
        Kind::Video => "video",
        _ => "music",
    };
    div().size(px(size)).flex_none().rounded(px(round)).overflow_hidden().bg(t.raised).flex().items_center().justify_center().map(|d| {
        match item.art(px_size) {
            Some(u) => d.child(
                img(u).image_cache(&art.covers).size(px(size)).rounded(px(round)).object_fit(ObjectFit::Cover).grayscale(art.mono && !lit),
            ),
            None => d.child(icon(glyph, size * 0.36, t.faint)),
        }
    })
}
