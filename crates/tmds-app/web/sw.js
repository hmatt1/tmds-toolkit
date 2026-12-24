// The page's service worker: with it the site works without a network. Design, and how to be rid of it: docs/studio/offline.md.
//
// It has one version of the page and its program, which belong together, and answers for these files only. Everything else goes on as if it were not
// there. Your files are never fetched, so it cannot see them. tools/site/worker.py writes the next two lines.
const VERSION = '{VERSION}';
const FILES = {FILES};

// Other pages share this address and its storage. Whatever does not begin like this is theirs.
const OURS = 'tmds-toolkit.site.';
const CACHE = OURS + VERSION;
const BASE = new URL('./', self.location).href;
// The page may be asked for with a `?`. What a server says about other headers does not matter: there is one answer for each file.
const HOW = { ignoreSearch: true, ignoreVary: true };

// The browser compares it with its hash, so nothing wrong or cut off gets in. The page itself is asked for anew; the others have just been loaded by it.
async function load(name) {
  const { integrity, lasts } = FILES[name];
  const get = async (cache) => {
    const answer = await fetch(BASE + name, { cache, integrity, credentials: 'omit' });
    if (!answer.ok || answer.redirected) throw new Error(`${answer.status} for ${name || 'the page'}`);
    return answer;
  };
  if (!lasts) return get('no-cache');
  // What the browser has kept can be damaged.
  return get('force-cache').catch(() => get('reload'));
}

// All of them, or this version is not there: then the one before goes on, and the browser tries again another time.
async function install() {
  try {
    const cache = await caches.open(CACHE);
    for (const name of Object.keys(FILES)) {
      if (!await cache.match(BASE + name, HOW)) await cache.put(BASE + name, await load(name));
    }
  } catch (e) {
    await caches.delete(CACHE);
    throw e;
  }
  // Without waiting for old pages: they have loaded all they need.
  await self.skipWaiting();
}

// The version before stays, for pages that are just being loaded; older ones go.
async function activate() {
  const ours = (await caches.keys()).filter((k) => k.startsWith(OURS) && k !== CACHE);
  await Promise.all(ours.slice(0, -1).map((k) => caches.delete(k)));
  await self.clients.claim();
}

// Out of this version, or out of the one before; if the browser has cleared it, from the network.
async function answer(request, url) {
  try {
    const cache = await caches.open(CACHE);
    const own = await cache.match(url, HOW);
    if (own) return own;
    if (url !== BASE) {
      for (const k of (await caches.keys()).filter((k) => k.startsWith(OURS))) {
        const other = await (await caches.open(k)).match(url, HOW);
        if (other) return other;
      }
    }
  } catch { /* then there is still the network */ }
  return fetch(request);
}

self.addEventListener('install', (e) => e.waitUntil(install()));
self.addEventListener('activate', (e) => e.waitUntil(activate()));
self.addEventListener('message', (e) => { if (e.data === 'version') e.ports[0]?.postMessage(VERSION); });
self.addEventListener('fetch', (e) => {
  const url = e.request.url.replace(/[?#].*/, '');
  if (e.request.method !== 'GET' || !url.startsWith(BASE)) return;
  const name = url.slice(BASE.length);
  if (name === '' || name === 'index.html') {
    if (e.request.mode === 'navigate') e.respondWith(answer(e.request, BASE));
  } else if (name in FILES || /^tmds-app-[0-9a-f]+(_bg)?\.(js|wasm)$/.test(name)) {
    e.respondWith(answer(e.request, url));
  }
});
