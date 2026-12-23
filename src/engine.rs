//! Playback engine: a hidden WebView2 running Apple's own web player (MusicKit + DRM).
//! It lives on its own thread, blocks everything visual while hidden, and is
//! suspended when nothing is playing so it costs close to nothing.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use anyhow::{Result, anyhow};
use futures::channel::{mpsc, oneshot};
use serde_json::{Value, json};
use tao::{
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    platform::windows::EventLoopBuilderExtWindows,
    window::WindowBuilder,
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::core::{Interface, w};
use wry::{MemoryUsageLevel, WebContext, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

const BRIDGE: &str = include_str!("bridge.js");
const HOME: &str = "https://music.apple.com/";
// Do not add --disable-component-update: WebView2 delivers Widevine as a component, and with
// --disable-gpu turning PlayReady off there would be no DRM left, so no full songs.
const ARGS: &str = "--autoplay-policy=no-user-gesture-required --disable-background-timer-throttling \
--disable-renderer-backgrounding --disable-backgrounding-occluded-windows \
--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,SpareRendererForSitePerProcess,BackForwardCache,Translate,msEdgeSidebarV2 \
--disable-gpu --disable-software-rasterizer --disable-extensions --disable-sync \
--renderer-process-limit=1 --js-flags=--optimize-for-size";

enum Cmd {
    Eval(String),
    Show(&'static str, Option<String>),
    Hide,
    Suspend,
}

#[derive(Debug)]
pub enum EngineEvent {
    Message(Value),
    /// The user closed the visible Apple window.
    WindowClosed,
    Failed(String),
}

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value>>>>>;

#[derive(Clone)]
pub struct Engine {
    proxy: EventLoopProxy<Cmd>,
    pending: Pending,
    next: Arc<AtomicU64>,
}

impl Engine {
    pub fn start(country: String) -> (Self, mpsc::UnboundedReceiver<EngineEvent>) {
        let (tx, rx) = mpsc::unbounded();
        let (ptx, prx) = std::sync::mpsc::channel();
        let pending: Pending = Default::default();
        let p = pending.clone();
        std::thread::Builder::new()
            .name("riffle-engine".into())
            .spawn(move || {
                let fail = tx.clone();
                if let Err(e) = run(country, tx, p, ptx) {
                    let _ = fail.unbounded_send(EngineEvent::Failed(e.to_string()));
                }
            })
            .expect("engine thread");
        let proxy = prx.recv().expect("engine event loop");
        (Self { proxy, pending, next: Arc::new(AtomicU64::new(1)) }, rx)
    }

    fn send(&self, c: Cmd) {
        let _ = self.proxy.send_event(c);
    }

    /// Calls a bridge function with JSON encoded arguments.
    pub fn call(&self, f: &str, args: &[Value]) {
        let a: Vec<String> = args.iter().map(js).collect();
        self.send(Cmd::Eval(format!("window.__riffle&&__riffle.{f}({})", a.join(","))));
    }

    pub fn request(&self, method: Option<&str>, path: &str, params: Value, body: Value) -> impl Future<Output = Result<Value>> + use<> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(id, tx);
        self.call("api", &[json!(id), json!(path), params, json!(method), body]);
        async move { rx.await.unwrap_or_else(|_| Err(anyhow!("Silnik został przeładowany"))) }
    }

    pub fn busy(&self) -> bool {
        !self.pending.lock().unwrap().is_empty()
    }

    /// Shows Apple's own page in a window: sign-in, lyrics, videos.
    pub fn show(&self, title: &'static str, url: Option<String>) {
        self.send(Cmd::Show(title, url));
    }
    pub fn hide(&self) {
        self.send(Cmd::Hide);
    }
    pub fn suspend(&self) {
        self.send(Cmd::Suspend);
    }
}

/// JSON is valid JavaScript except for these two separators.
fn js(v: &Value) -> String {
    v.to_string().replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029")
}

fn run(
    country: String,
    tx: mpsc::UnboundedSender<EngineEvent>,
    pending: Pending,
    ptx: std::sync::mpsc::Sender<EventLoopProxy<Cmd>>,
) -> Result<()> {
    let event_loop = EventLoopBuilder::<Cmd>::with_user_event().with_any_thread(true).build();
    let _ = ptx.send(event_loop.create_proxy());
    let window = WindowBuilder::new()
        .with_visible(false)
        .with_title("Riffle Engine")
        .with_inner_size(tao::dpi::LogicalSize::new(1120, 780))
        .build(&event_loop)?;
    let mut context = WebContext::new(Some(crate::config::data_dir().join("webview")));
    let lite = Arc::new(AtomicBool::new(true));

    // The previous copy may still be closing and holding the profile.
    let mut tries = 0;
    let webview = loop {
        let (ipc_tx, ipc_pending, ipc_lite) = (tx.clone(), pending.clone(), lite.clone());
        let strip = event_loop.create_proxy();
        let built = WebViewBuilder::new_with_web_context(&mut context)
            .with_additional_browser_args(ARGS)
            .with_initialization_script_for_main_only(BRIDGE, true)
            .with_ipc_handler(move |req| {
                // Only Apple's player page may talk to the app.
                if req.uri().host() != Some("music.apple.com") {
                    return;
                }
                let Ok(mut v) = serde_json::from_str::<Value>(req.body()) else { return };
                match v["t"].as_str() {
                    Some("res") => {
                        let id = v["id"].as_u64().unwrap_or(0);
                        if let Some(s) = ipc_pending.lock().unwrap().remove(&id) {
                            let _ = s.send(if v["ok"] == true {
                                Ok(v["data"].take())
                            } else {
                                Err(anyhow!("{} ({})", v["err"].as_str().unwrap_or("Błąd"), v["status"]))
                            });
                        }
                    }
                    kind => {
                        if kind == Some("ready") {
                            // A fresh page: nobody will answer requests made to the previous one.
                            ipc_pending.lock().unwrap().clear();
                        }
                        if kind == Some("ready") && ipc_lite.load(Ordering::Relaxed) {
                            let _ = strip.send_event(Cmd::Eval("__riffle.strip()".into()));
                        }
                        let _ = ipc_tx.unbounded_send(EngineEvent::Message(v));
                    }
                }
            })
            .build(&window);
        match built {
            Err(_) if tries < 20 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            done => break done,
        }
    }
    .map_err(|e| anyhow!("Nie udało się uruchomić WebView2: {e}"))?;

    unsafe {
        let core = webview.webview();
        let env = webview.environment();
        for c in
            [COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT]
        {
            #[allow(deprecated)]
            core.AddWebResourceRequestedFilter(w!("*"), c)?;
        }
        let block = lite.clone();
        let mut token = 0i64;
        core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args.filter(|_| block.load(Ordering::Relaxed)) {
                    let r = env.CreateWebResourceResponse(None, 204, w!("Blocked"), w!(""))?;
                    args.SetResponse(&r)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    let _ = webview.set_memory_usage_level(MemoryUsageLevel::Low);
    let home = format!("{HOME}{country}/new");
    webview.load_url(&home)?;

    let mut asleep = false;
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        let _keep = &context;
        let core3 = || webview.webview().cast::<ICoreWebView2_3>();
        let wake = |asleep: &mut bool| {
            if std::mem::take(asleep) {
                let _ = webview.set_visible(true);
                if let Ok(c) = core3() {
                    let _ = unsafe { c.Resume() };
                }
            }
        };
        let hide = || {
            window.set_visible(false);
            if !lite.swap(true, Ordering::Relaxed) {
                pending.lock().unwrap().clear();
                let _ = webview.set_memory_usage_level(MemoryUsageLevel::Low);
                let _ = webview.load_url(&home);
            }
        };
        match event {
            Event::UserEvent(Cmd::Eval(s)) => {
                wake(&mut asleep);
                let _ = webview.evaluate_script(&s);
            }
            Event::UserEvent(Cmd::Show(title, url)) => {
                wake(&mut asleep);
                lite.store(false, Ordering::Relaxed);
                pending.lock().unwrap().clear();
                let _ = webview.set_memory_usage_level(MemoryUsageLevel::Normal);
                window.set_title(title);
                window.set_visible(true);
                window.set_focus();
                let _ = webview.load_url(url.as_deref().unwrap_or(&home));
            }
            Event::UserEvent(Cmd::Hide) => hide(),
            Event::UserEvent(Cmd::Suspend) => {
                if !asleep && lite.load(Ordering::Relaxed) {
                    let _ = webview.set_visible(false);
                    if let Ok(c) = core3() {
                        let done = TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())));
                        asleep = unsafe { c.TrySuspend(&done) }.is_ok();
                    }
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                hide();
                let _ = tx.unbounded_send(EngineEvent::WindowClosed);
            }
            _ => {}
        }
    })
}
