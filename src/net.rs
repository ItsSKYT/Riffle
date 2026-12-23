//! Artwork downloads with a disk cache, plus a small in-memory LRU of decoded images.

use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

use anyhow::{Result, anyhow};
use futures::{FutureExt, channel::oneshot, future::BoxFuture};
use gpui::{
    App, ImageCache, ImageCacheError, ImageCacheItem, RenderImage, Resource, Window,
    http_client::{AsyncBody, HttpClient, Request, Response, Url, http::HeaderValue},
};

const DISK_LIMIT: u64 = 150 * 1024 * 1024;
const MEMORY_IMAGES: usize = 90;

type Job = (String, oneshot::Sender<Result<Vec<u8>>>);

pub struct Http(Mutex<mpsc::Sender<Job>>);

impl Http {
    pub fn new() -> Self {
        let dir = crate::config::data_dir().join("covers");
        let _ = std::fs::create_dir_all(&dir);
        let (tx, rx) = mpsc::channel::<Job>();
        let rx = Arc::new(Mutex::new(rx));
        let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(20))).build().into();
        for n in 0..4 {
            let (rx, dir, agent) = (rx.clone(), dir.clone(), agent.clone());
            let _ = std::thread::Builder::new().name(format!("riffle-net-{n}")).stack_size(256 * 1024).spawn(move || {
                if n == 0 {
                    prune(&dir);
                }
                loop {
                    let job = rx.lock().unwrap().recv();
                    let Ok((url, reply)) = job else { break };
                    if !reply.is_canceled() {
                        let _ = reply.send(fetch(&agent, &dir, &url));
                    }
                }
            });
        }
        Self(Mutex::new(tx))
    }
}

fn fetch(agent: &ureq::Agent, dir: &std::path::Path, url: &str) -> Result<Vec<u8>> {
    let mut h = std::hash::DefaultHasher::new();
    url.hash(&mut h);
    let path = dir.join(format!("{:016x}", h.finish()));
    if let Ok(b) = std::fs::read(&path) {
        return Ok(b);
    }
    let bytes = agent.get(url).call()?.body_mut().read_to_vec()?;
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, &bytes).is_ok() {
        let _ = std::fs::rename(tmp, path);
    }
    Ok(bytes)
}

/// Drops the oldest covers once the cache grows past its limit.
fn prune(dir: &PathBuf) {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.metadata().ok().and_then(|m| Some((m.modified().ok()?, m.len(), e.path()))))
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort_by_key(|f| f.0);
    for (_, len, path) in files {
        if total <= DISK_LIMIT {
            break;
        }
        let _ = std::fs::remove_file(path);
        total -= len;
    }
}

impl HttpClient for Http {
    fn user_agent(&self) -> Option<&HeaderValue> {
        None
    }
    fn proxy(&self) -> Option<&Url> {
        None
    }
    fn send(&self, req: Request<AsyncBody>) -> BoxFuture<'static, Result<Response<AsyncBody>>> {
        let (tx, rx) = oneshot::channel();
        let _ = self.0.lock().unwrap().send((req.uri().to_string(), tx));
        async move {
            let bytes = rx.await.map_err(|_| anyhow!("przerwano"))??;
            Ok(Response::new(AsyncBody::from(bytes)))
        }
        .boxed()
    }
}

/// Keeps only the most recently drawn covers decoded.
#[derive(Default)]
pub struct Covers {
    items: HashMap<Resource, (u64, ImageCacheItem)>,
    tick: u64,
}

impl ImageCache for Covers {
    fn load(&mut self, res: &Resource, window: &mut Window, cx: &mut App) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        self.tick += 1;
        if !self.items.contains_key(res) {
            if self.items.len() >= MEMORY_IMAGES
                && let Some(old) = self.items.iter().min_by_key(|(_, v)| v.0).map(|(k, _)| k.clone())
                && let Some((_, item)) = self.items.remove(&old)
                && let Some(Ok(img)) = item.get()
            {
                cx.drop_image(img, Some(window));
            }
            self.items.insert(res.clone(), (0, ImageCacheItem::new(res, cx)));
        }
        let e = self.items.get_mut(res)?;
        e.0 = self.tick;
        e.1.use_image(window)
    }
}
