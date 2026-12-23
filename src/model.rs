use gpui::SharedString;
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Song,
    Album,
    Playlist,
    Artist,
    Station,
    Video,
    Genre,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub id: SharedString,
    pub kind: Kind,
    pub library: bool,
    /// Catalog id of a library item, when it has one.
    pub catalog_id: Option<SharedString>,
    pub name: SharedString,
    pub artist: SharedString,
    pub album: SharedString,
    pub about: SharedString,
    pub info: SharedString,
    art: Option<SharedString>,
    pub ms: u64,
    pub track: u64,
    pub explicit: bool,
    pub editable: bool,
    pub url: Option<SharedString>,
}

fn s(v: &Value) -> SharedString {
    v.as_str().unwrap_or("").to_string().into()
}

/// Editorial texts contain light HTML.
fn plain(v: &str) -> SharedString {
    let (mut out, mut tag) = (String::new(), false);
    for c in v.replace("<br />", "\n").replace("<br>", "\n").chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            c if !tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&").replace("&quot;", "\"").replace("&#39;", "'").replace("&nbsp;", " ").trim().to_string().into()
}

impl Item {
    pub fn parse(v: &Value) -> Option<Self> {
        let ty = v["type"].as_str()?;
        let library = ty.starts_with("library-");
        let kind = match ty.trim_start_matches("library-").trim_end_matches('s') {
            "song" => Kind::Song,
            "album" => Kind::Album,
            "playlist" => Kind::Playlist,
            "artist" => Kind::Artist,
            "station" => Kind::Station,
            "music-video" | "musicVideo" => Kind::Video,
            "genre" | "station-genre" => Kind::Genre,
            _ => return None,
        };
        let a = &v["attributes"];
        let art = a["artwork"]["url"]
            .as_str()
            .or_else(|| v["relationships"]["catalog"]["data"][0]["attributes"]["artwork"]["url"].as_str())
            .map(|u| u.to_string().into());
        let note = [&a["editorialNotes"]["standard"], &a["description"]["standard"], &a["artistBio"], &a["editorialNotes"]["short"]]
            .into_iter()
            .find_map(|n| n.as_str())
            .map(plain)
            .unwrap_or_default();
        let mut info = vec![];
        if ty == "station-genres" {
            info.push("station".to_string());
        }
        if let Some(g) = a["genreNames"][0].as_str() {
            info.push(g.to_string());
        }
        if let Some(d) = a["releaseDate"].as_str() {
            info.push(d.chars().take(4).collect());
        }
        Some(Self {
            id: v["id"].as_str()?.to_string().into(),
            kind,
            library: library || a["playParams"]["isLibrary"] == true,
            catalog_id: a["playParams"]["catalogId"]
                .as_str()
                .or_else(|| v["relationships"]["catalog"]["data"][0]["id"].as_str())
                .map(|x| x.to_string().into()),
            name: s(&a["name"]),
            artist: a["artistName"].as_str().or(a["curatorName"].as_str()).unwrap_or("").to_string().into(),
            album: s(&a["albumName"]),
            about: note,
            info: info.join("  ·  ").into(),
            art,
            ms: a["durationInMillis"].as_u64().unwrap_or(0),
            track: a["trackNumber"].as_u64().unwrap_or(0),
            explicit: a["contentRating"] == "explicit",
            editable: a["canEdit"] == true,
            url: a["url"].as_str().map(|x| x.to_string().into()),
        })
    }

    pub fn list(v: &Value) -> Vec<Item> {
        v.as_array().map(|a| a.iter().filter_map(Self::parse).collect()).unwrap_or_default()
    }

    /// Artwork URL rendered by the server at exactly the size we draw.
    pub fn art(&self, px: u32) -> Option<String> {
        let p = px.to_string();
        self.art.as_ref().map(|u| u.replace("{w}", &p).replace("{h}", &p).replace("{c}", "bb").replace("{f}", "jpg"))
    }

    /// Key MusicKit expects in a queue descriptor.
    pub fn queue_key(&self) -> &'static str {
        match self.kind {
            Kind::Album => "album",
            Kind::Playlist => "playlist",
            Kind::Station => "station",
            Kind::Video => "musicVideo",
            _ => "song",
        }
    }

    pub fn api_type(&self) -> String {
        let t = match self.kind {
            Kind::Song => "songs",
            Kind::Album => "albums",
            Kind::Playlist => "playlists",
            Kind::Artist => "artists",
            Kind::Station => "stations",
            Kind::Video => "music-videos",
            Kind::Genre => "genres",
        };
        if self.library { format!("library-{t}") } else { t.into() }
    }

    /// Catalog id, whether the item came from the catalog or the library.
    pub fn catalog(&self) -> Option<SharedString> {
        if self.library { self.catalog_id.clone() } else { Some(self.id.clone()) }
    }

    pub fn subtitle(&self) -> SharedString {
        match self.kind {
            Kind::Artist => "Artysta".into(),
            Kind::Station if self.artist.is_empty() => "Stacja".into(),
            Kind::Playlist if self.artist.is_empty() => "Playlista".into(),
            _ => self.artist.clone(),
        }
    }
}

pub fn clock(secs: f64) -> String {
    let t = secs.max(0.) as u64;
    if t >= 3600 { format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60) } else { format!("{}:{:02}", t / 60, t % 60) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_catalog_and_library() {
        let a = Item::parse(&json!({"id":"1","type":"albums","attributes":{"name":"N","artistName":"A","releaseDate":"1959-08-17","genreNames":["Jazz"],"artwork":{"url":"x/{w}x{h}bb.jpg"},"editorialNotes":{"standard":"<b>a</b> &amp; b"}}})).unwrap();
        assert_eq!((a.kind, a.library, a.info.as_ref(), a.about.as_ref()), (Kind::Album, false, "Jazz  ·  1959", "a & b"));
        assert_eq!(a.art(96).unwrap(), "x/96x96bb.jpg");
        let l = Item::parse(&json!({"id":"i.1","type":"library-songs","attributes":{"name":"N","playParams":{"catalogId":"9"}}})).unwrap();
        assert_eq!((l.api_type().as_str(), l.catalog().unwrap().as_ref(), l.queue_key()), ("library-songs", "9", "song"));
        assert!(Item::parse(&json!({"id":"1","type":"curators"})).is_none());
    }

    #[test]
    fn formats_time() {
        assert_eq!((clock(65.9), clock(3661.), clock(-1.)), ("1:05".into(), "1:01:01".into(), "0:00".into()));
    }
}
