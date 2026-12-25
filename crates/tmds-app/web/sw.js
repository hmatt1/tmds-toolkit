// The page's service worker: with it the site works without a network. Design, and how to be rid of it: docs/studio/offline.md.
//
// It has one version of the page and its program, which belong together, and answers for these files only. Everything else goes on as if it were not
// there. Your files are never fetched, so it cannot see them. tools/site/worker.py writes the next two lines.
const VERSION = '{VERSION}';
const FILES = {FILES};

const BASE = new URL('./', self.location).href;
// Other pages share this address and its storage, a copy of this one in another folder perhaps. Whatever does not begin like this is theirs.
const OURS = `tmds-toolkit.site.${new URL(BASE).pathname}.`;
const CACHE = OURS + VERSION;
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

async function fill() {
  const cache = await caches.open(CACHE);
  for (const name of Object.keys(FILES)) {
    if (!await cache.match(BASE + name, HOW)) await cache.put(BASE + name, await load(name));
  }
}

// All of them, or this version is not there: then the one before goes on, and the browser tries again another time.
async function install() {
  try {
    await fill();
  } catch (e) {
    await caches.delete(CACHE);
    throw e;
  }
  // Without waiting for old pages: they have loaded all they need. Nor does the installation wait for that.
  self.skipWaiting();
}

// Those that were made before this one: a newer one may just be coming.
async function older() {
  const ours = (await caches.keys()).filter((k) => k.startsWith(OURS));
  return ours.slice(0, Math.max(0, ours.indexOf(CACHE)));
}

// The version before stays, for pages that are just being loaded; older ones go.
async function activate() {
  await Promise.all((await older()).slice(0, -1).map((k) => caches.delete(k)));
  await self.clients.claim();
}

// A page of this version runs. What the browser has cleared is stored again, and nobody needs the version before any more.
async function started() {
  await fill();
  await Promise.all((await older()).map((k) => caches.delete(k)));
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
self.addEventListener('message', (e) => {
  // This one has to stay as it is for good: older pages ask it (docs/studio/offline.md, "For good").
  if (e.data === 'version') e.ports[0]?.postMessage(VERSION);
  if (e.data === 'started') e.waitUntil(started().catch(() => { /* another time */ }));
});
self.addEventListener('fetch', (e) => {
  const url = e.request.url.replace(/[?#].*/, '');
  if (e.request.method !== 'GET' || !url.startsWith(BASE)) return;
  const name = url.slice(BASE.length);
  const isPage = name === '' || name === 'index.html';
  if (e.request.mode === 'navigate') {
    if (isPage) e.respondWith(answer(e.request, BASE));
  } else if (!isPage && !name.includes('/') && name !== 'sw.js' && name !== 'repair.html') {
    // Whatever one of our versions has stored. The page itself, asked for by a page, is a question about what the server has now.
    e.respondWith(answer(e.request, url));
  }
});
