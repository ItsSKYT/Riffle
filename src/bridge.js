// Runs inside Apple's own web player page. Talks to MusicKit there and reports to Rust.
// Tokens never leave this page.
(() => {
  if (window.top !== window || location.hostname !== 'music.apple.com' || window.__riffle) return;
  const send = (t, v) => window.ipc.postMessage(JSON.stringify(Object.assign({ t }, v)));
  let mk = null, lang = null, lastSec = -1, qTimer = 0;
  const pick = i => {
    if (!i) return null;
    const a = i.attributes || {};
    return {
      id: String(i.id), type: i.type || 'song',
      attributes: {
        name: a.name || i.title, artistName: a.artistName || i.artistName, albumName: a.albumName || i.albumName,
        artwork: a.artwork, durationInMillis: a.durationInMillis || i.playbackDuration, contentRating: a.contentRating,
        url: a.url, playParams: a.playParams
      }
    };
  };
  const state = () => send('state', {
    state: mk.playbackState, shuffle: mk.shuffleMode === 1, repeat: mk.repeatMode | 0,
    autoplay: !!mk.autoplayEnabled, volume: mk.volume, bitrate: mk.bitrate
  });
  const time = force => {
    const s = Math.floor(mk.currentPlaybackTime || 0);
    if (!force && s === lastSec) return;
    lastSec = s;
    send('time', { pos: mk.currentPlaybackTime || 0, dur: mk.currentPlaybackDuration || 0 });
  };
  const queue = () => {
    clearTimeout(qTimer);
    qTimer = setTimeout(() => {
      const all = mk.queue.items || [], p = mk.queue.position, from = Math.max(0, p - 25);
      send('queue', { base: from, pos: p, items: all.slice(from, from + 150).map(pick) });
    }, 120);
  };
  const now = () => { send('now', { item: pick(mk.nowPlayingItem) }); time(true); queue(); };
  const fail = e => {
    const msg = String((e && (e.message || e.name)) || e || '');
    if (/interrupted|abort/i.test(msg)) return;
    const item = mk.nowPlayingItem;
    send('error', {
      msg, reason: String((e && (e.reason || e.errorCode)) || ''), auth: mk.isAuthorized, preview: !!mk.previewOnly,
      page: mk.storefrontId || '', account: mk.storefrontCountryCode || '', item: item ? String(item.id) : ''
    });
    state();
  };
  const guard = f => async (...a) => {
    try { return await f(...a); } catch (e) { fail(e); }
  };
  const kit = () => [mk._playbackController, ...Object.values(mk.playbackControllers || {})]
    .map(c => c && c.storekit).find(k => k && k.requestStorefrontCountryCode);
  // MusicKit refuses to play when the page's country differs from the account's,
  // so a signed-in session always follows the account.
  const follow = async () => {
    if (!mk.isAuthorized) return;
    try {
      const home = (await mk.api.music('/v1/me/storefront')).data.data[0].id;
      // MusicKit silently assumes "us" when it has not stored the account's country yet.
      if (mk.storefrontCountryCode !== home) await kit().requestStorefrontCountryCode();
      mk.storefrontId = home;
    } catch (e) { fail(e); }
    mk.previewOnly = false;
  };
  const F = window.__riffle = {
    api: async (id, path, params, method, body) => {
      try {
        path = path.replace('{sf}', mk.storefrontId || 'us');
        const p = Object.assign({}, lang ? { l: lang } : {}, params || {});
        const o = method ? { fetchOptions: { method, body: body ? JSON.stringify(body) : undefined } } : undefined;
        const r = await mk.api.music(path, p, o);
        send('res', { id, ok: true, data: r.data === undefined ? null : r.data });
      } catch (e) {
        send('res', { id, ok: false, err: String((e && (e.message || e.name)) || e), status: (e && (e.status || (e.data && e.data.status))) || 0 });
      }
    },
    play: guard(async (q, shuffle) => {
      if (shuffle !== null) mk.shuffleMode = shuffle ? 1 : 0;
      await mk.setQueue(Object.assign({ startPlaying: true }, q));
      if (!mk.isPlaying) await mk.play();
    }),
    restore: async (q, at) => {
      try { await mk.setQueue(q); if (at > 1) F.resumeAt = at; now(); } catch (_) { }
    },
    toggle: guard(async () => {
      if (mk.isPlaying) return mk.pause();
      await mk.play();
      if (F.resumeAt) { const t = F.resumeAt; F.resumeAt = 0; await mk.seekToTime(t); }
    }),
    pause: guard(async () => mk.pause()),
    next: guard(async () => mk.skipToNextItem()),
    prev: guard(async () => (mk.currentPlaybackTime > 4 ? mk.seekToTime(0) : mk.skipToPreviousItem())),
    seek: guard(async t => { await mk.seekToTime(t); time(true); }),
    volume: v => { mk.volume = v; },
    shuffle: guard(async v => { mk.shuffleMode = v ? 1 : 0; queue(); }),
    repeat: guard(async v => { mk.repeatMode = v; state(); }),
    autoplay: guard(async v => { mk.autoplayEnabled = v; state(); }),
    bitrate: guard(async v => { mk.bitrate = v; }),
    jump: guard(async i => mk.changeToMediaAtIndex(i)),
    remove: guard(async i => { mk.queue.remove(i); queue(); }),
    playNext: guard(async q => { await mk.playNext(q); queue(); }),
    playLater: guard(async q => { await mk.playLater(q); queue(); }),
    login: () => {
      let n = 0;
      const t = setInterval(() => {
        const b = document.querySelector('[data-testid="sign-in-button"]');
        if (b) { b.click(); clearInterval(t); } else if (++n > 40) clearInterval(t);
      }, 250);
    },
    logout: guard(async () => { await mk.unauthorize(); }),
    strip: () => document.body.replaceChildren()
  };
  // On the very first start Widevine may arrive after MusicKit has looked for it.
  // MusicKit looks only once, so reload the page when the module is there.
  const drm = async () => {
    if (mk.canAuthorize() || mk.canUnauthorize()) return;
    const want = [{
      initDataTypes: ['cenc'], audioCapabilities: [{ contentType: 'audio/mp4;codecs="mp4a.40.2"' }],
      videoCapabilities: [{ contentType: 'video/mp4;codecs="avc1.42E01E"', robustness: 'SW_SECURE_CRYPTO' }]
    }];
    for (let i = 0; i < 120; i++) {
      try {
        await navigator.requestMediaKeySystemAccess('com.widevine.alpha', want);
        if (!sessionStorage.riffleDrm && !mk.isPlaying) { sessionStorage.riffleDrm = 1; location.reload(); }
        return;
      } catch (_) { await new Promise(r => setTimeout(r, 1000)); }
    }
  };
  const boot = setInterval(async () => {
    let m; try { m = window.MusicKit && MusicKit.getInstance(); } catch (_) { }
    if (!m || !m.api || !m.api.music || !document.body) return;
    clearInterval(boot);
    mk = m;
    await follow();
    try {
      const r = await mk.api.music('/v1/storefronts/' + (mk.storefrontId || 'us'));
      const a = r.data.data[0].attributes, want = window.__riffleLang || 'pl';
      lang = a.supportedLanguageTags.find(x => x.toLowerCase().startsWith(want)) || a.defaultLanguageTag;
    } catch (_) { }
    const on = (e, f) => mk.addEventListener(e, f);
    on('playbackStateDidChange', () => { state(); time(true); });
    on('playbackTimeDidChange', () => time(false));
    on('playbackDurationDidChange', () => time(true));
    on('nowPlayingItemDidChange', now);
    on('queueItemsDidChange', queue);
    on('queuePositionDidChange', queue);
    on('shuffleModeDidChange', () => { state(); queue(); });
    on('repeatModeDidChange', state);
    on('autoplayEnabledDidChange', state);
    on('mediaPlaybackError', fail);
    on('authorizationStatusDidChange', async () => { await follow(); send('auth', { auth: mk.isAuthorized }); });
    send('ready', { auth: mk.isAuthorized, sf: mk.storefrontId || '' });
    state();
    drm();
  }, 100);
})();
