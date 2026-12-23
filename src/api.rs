//! Turns routes into page content using the official Apple Music API.

use anyhow::Result;
use futures::join;
use gpui::SharedString;
use serde_json::{Value, json};

use crate::{
    engine::Engine,
    model::{Item, Kind},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Recent,
    Playlists,
    Artists,
    Albums,
    Songs,
    Videos,
}

impl Tab {
    pub const ALL: [(Tab, &'static str); 6] = [
        (Tab::Recent, "Ostatnio dodane"),
        (Tab::Playlists, "Playlisty"),
        (Tab::Artists, "Artyści"),
        (Tab::Albums, "Albumy"),
        (Tab::Songs, "Utwory"),
        (Tab::Videos, "Teledyski"),
    ];
    fn path(self) -> &'static str {
        match self {
            Tab::Recent => "/v1/me/library/recently-added",
            Tab::Playlists => "/v1/me/library/playlists",
            Tab::Artists => "/v1/me/library/artists",
            Tab::Albums => "/v1/me/library/albums",
            Tab::Songs => "/v1/me/library/songs",
            Tab::Videos => "/v1/me/library/music-videos",
        }
    }
}

#[derive(Clone, Debug)]
pub enum Route {
    Home,
    New,
    Radio,
    Search { term: SharedString, library: bool },
    Library(Tab),
    Detail(Item),
    Genre(Item),
    More { title: SharedString, layout: Layout, path: SharedString },
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    Shelf,
    Grid,
    Tracks,
    Words,
}

pub struct Section {
    pub title: SharedString,
    pub layout: Layout,
    pub items: Vec<Item>,
    pub next: Option<SharedString>,
    pub offset: usize,
}

impl Section {
    fn new(title: impl Into<SharedString>, layout: Layout, v: &Value) -> Self {
        Self {
            title: title.into(),
            layout,
            items: Item::list(&v["data"]),
            next: v["next"].as_str().map(|s| s.to_string().into()),
            offset: 0,
        }
    }
}

#[derive(Default)]
pub struct Loaded {
    pub hero: Option<Item>,
    pub sections: Vec<Section>,
}

pub async fn get(e: &Engine, path: &str, params: Value) -> Result<Value> {
    e.request(None, path, params, Value::Null).await
}

async fn charts(e: &Engine, genre: Option<&str>) -> Result<Vec<Section>> {
    let mut p = json!({"types": "songs,albums,playlists,music-videos", "limit": 24});
    match genre {
        Some(g) => p["genre"] = json!(g),
        None => p["with"] = json!("cityCharts,dailyGlobalTopCharts"),
    }
    let r = get(e, "/v1/catalog/{sf}/charts", p).await?;
    let r = &r["results"];
    Ok([
        ("albums", "Albumy na topie", Layout::Shelf),
        ("songs", "Najczęściej grane", Layout::Tracks),
        ("playlists", "Playlisty na topie", Layout::Shelf),
        ("dailyGlobalTopCharts", "Listy dnia: świat", Layout::Shelf),
        ("cityCharts", "Listy dnia: miasta", Layout::Shelf),
        ("music-videos", "Teledyski na topie", Layout::Shelf),
    ]
    .into_iter()
    .map(|(k, title, l)| {
        let mut s = Section::new(title, l, &r[k][0]);
        if l == Layout::Tracks {
            s.items.truncate(10);
        }
        s
    })
    .collect())
}

/// Apple tags the playlist of loved songs; its name depends on the account's language.
fn pick_favorites(list: &Value) -> Option<Item> {
    let all = list.as_array()?;
    let tagged = |v: &&Value| v["attributes"]["tags"].as_array().is_some_and(|t| t.iter().any(|t| t == "favorited"));
    all.iter().find(tagged).and_then(Item::parse)
}

pub async fn favorites(e: Engine) -> Result<Option<Item>> {
    for page in 0..20 {
        let r =
            get(&e, "/v1/me/library/playlists", json!({"limit": 100, "offset": page * 100, "extend[library-playlists]": "tags"})).await?;
        let found = pick_favorites(&r["data"]);
        if found.is_some() || r["next"].is_null() {
            return Ok(found);
        }
    }
    Ok(None)
}

pub async fn load(e: Engine, route: Route, auth: bool) -> Result<Loaded> {
    let mut out = Loaded::default();
    let mut add = |s: Section| {
        if !s.items.is_empty() {
            out.sections.push(s)
        }
    };
    match route {
        Route::Settings => {}
        Route::Home if auth => {
            let (recent, recs) =
                join!(get(&e, "/v1/me/recent/played", json!({"limit": 10})), get(&e, "/v1/me/recommendations", json!({"limit": 12})),);
            if let Ok(r) = recent {
                add(Section::new("Wróć do słuchania", Layout::Shelf, &r));
            }
            for r in recs?["data"].as_array().into_iter().flatten() {
                let title = r["attributes"]["title"]["stringForDisplay"].as_str().unwrap_or("Dla Ciebie").to_string();
                add(Section::new(title, Layout::Shelf, &r["relationships"]["contents"]));
            }
        }
        Route::Home | Route::New => charts(&e, None).await?.into_iter().for_each(add),
        Route::Radio => {
            let mine = async {
                if auth { get(&e, "/v1/catalog/{sf}/stations", json!({"filter[identity]": "personal"})).await.ok() } else { None }
            };
            let recent = async { if auth { get(&e, "/v1/me/recent/radio-stations", json!({"limit": 10})).await.ok() } else { None } };
            let (live, mine, recent, genres) = join!(
                get(&e, "/v1/catalog/{sf}/stations", json!({"filter[featured]": "apple-music-live-radio"})),
                mine,
                recent,
                get(&e, "/v1/catalog/{sf}/station-genres", json!({"limit": 50})),
            );
            if let Some(m) = mine {
                add(Section::new("Twoja stacja", Layout::Shelf, &m));
            }
            add(Section::new("Na żywo", Layout::Shelf, &live?));
            if let Some(r) = recent {
                add(Section::new("Ostatnio słuchane stacje", Layout::Shelf, &r));
            }
            if let Ok(g) = genres {
                add(Section::new("Stacje według gatunku", Layout::Words, &g));
            }
        }
        Route::Search { term, .. } if term.is_empty() => {
            let g = get(&e, "/v1/catalog/{sf}/genres", json!({"limit": 50})).await?;
            add(Section::new("", Layout::Words, &g));
        }
        Route::Search { term, library } => {
            let all = [
                ("songs", "Utwory", Layout::Tracks),
                ("artists", "Artyści", Layout::Shelf),
                ("albums", "Albumy", Layout::Shelf),
                ("playlists", "Playlisty", Layout::Shelf),
                ("music-videos", "Teledyski", Layout::Shelf),
                ("stations", "Stacje", Layout::Shelf),
            ];
            let kinds: Vec<_> = all
                .iter()
                .filter(|k| !library || k.0 != "stations")
                .map(|k| if library { format!("library-{}", k.0) } else { k.0.to_string() })
                .collect();
            let path = if library { "/v1/me/library/search" } else { "/v1/catalog/{sf}/search" };
            let r = get(&e, path, json!({"term": term.as_ref(), "types": kinds.join(","), "limit": 20})).await?;
            for ((_, title, layout), key) in all.into_iter().zip(&kinds) {
                let mut s = Section::new(title, layout, &r["results"][key]);
                if layout == Layout::Tracks {
                    s.items.truncate(8);
                    // The shortened list is continued by "show all" from its start.
                    s.next = r["results"][key]["href"].as_str().map(|h| h.to_string().into());
                }
                add(s);
            }
        }
        Route::Library(tab) => {
            let limit = if tab == Tab::Recent { 25 } else { 100 };
            let r = get(&e, tab.path(), json!({"limit": limit})).await?;
            let layout = if tab == Tab::Songs { Layout::Tracks } else { Layout::Grid };
            add(Section::new("", layout, &r));
        }
        Route::Genre(g) => {
            if g.id.starts_with("ra.") || g.info == "station" {
                let r = get(&e, &format!("/v1/catalog/{{sf}}/station-genres/{}/stations", g.id), json!({})).await?;
                add(Section::new("", Layout::Grid, &r));
            } else {
                charts(&e, Some(&g.id)).await?.into_iter().for_each(add);
            }
        }
        Route::More { layout, path, .. } => {
            let r = get(&e, &path, json!({})).await?;
            // Search and chart endpoints wrap the page one level deeper.
            let page = r["results"].as_object().and_then(|o| o.values().next()).map(|v| if v.is_array() { &v[0] } else { v }).unwrap_or(&r);
            add(Section::new("", if layout == Layout::Shelf { Layout::Grid } else { layout }, page));
        }
        Route::Detail(item) => return detail(&e, item).await,
    }
    Ok(out)
}

async fn detail(e: &Engine, item: Item) -> Result<Loaded> {
    let mut out = Loaded::default();
    let base = if item.library { "/v1/me/library".to_string() } else { "/v1/catalog/{sf}".into() };
    let path = format!("{base}/{}/{}", item.api_type().trim_start_matches("library-"), item.id);
    let params = match (item.kind, item.library) {
        (Kind::Artist, false) => {
            json!({"views": "latest-release,top-songs,full-albums,singles,live-albums,compilation-albums,appears-on-albums,featured-playlists,top-music-videos,similar-artists", "extend": "artistBio"})
        }
        (Kind::Artist, true) => json!({"include": "albums,catalog"}),
        (_, true) => json!({"include": "tracks,catalog"}),
        (Kind::Album, false) => json!({"include": "tracks,artists", "views": "related-albums,other-versions,appears-on"}),
        _ => json!({"include": "tracks"}),
    };
    let r = get(e, &path, params).await?;
    let d = &r["data"][0];
    let mut hero = Item::parse(d).unwrap_or_else(|| item.clone());
    if hero.name.is_empty() {
        hero = item;
    }
    let mut add = |s: Section| {
        if !s.items.is_empty() {
            out.sections.push(s)
        }
    };
    if hero.kind == Kind::Artist {
        if hero.library {
            add(Section::new("Albumy w bibliotece", Layout::Grid, &d["relationships"]["albums"]));
        }
        for (k, title, layout) in [
            ("latest-release", "Najnowsze", Layout::Shelf),
            ("top-songs", "Popularne utwory", Layout::Tracks),
            ("full-albums", "Albumy", Layout::Shelf),
            ("singles", "Single i EP", Layout::Shelf),
            ("live-albums", "Koncerty", Layout::Shelf),
            ("compilation-albums", "Kompilacje", Layout::Shelf),
            ("featured-playlists", "Na playlistach", Layout::Shelf),
            ("top-music-videos", "Teledyski", Layout::Shelf),
            ("appears-on-albums", "Występuje na", Layout::Shelf),
            ("similar-artists", "Podobni artyści", Layout::Shelf),
        ] {
            add(Section::new(title, layout, &d["views"][k]));
        }
    } else {
        add(Section::new("", Layout::Tracks, &d["relationships"]["tracks"]));
        add(Section::new("Wykonawcy", Layout::Shelf, &d["relationships"]["artists"]));
        add(Section::new("Inne wersje", Layout::Shelf, &d["views"]["other-versions"]));
        add(Section::new("Zobacz też", Layout::Shelf, &d["views"]["related-albums"]));
    }
    out.hero = Some(hero);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_favorites_by_tag() {
        let p =
            |id: &str, tags: Value| json!({"id": id, "type": "library-playlists", "attributes": {"name": "Ulubione utwory", "tags": tags}});
        let list = json!([p("p.1", Value::Null), p("p.2", json!(["favorited"]))]);
        assert_eq!(pick_favorites(&list).unwrap().id.as_ref(), "p.2");
        assert!(pick_favorites(&json!([p("p.1", json!([]))])).is_none());
    }
}
