// Put into the page by offline.py before anything else: does what it is told by it, and answers. What it asks for is not the site's, so no worker sees it.
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (what, seconds = 40) => {
  const end = performance.now() + seconds * 1000;
  const there = typeof what === 'function' ? what : () => texts().includes(what);
  while (performance.now() < end) {
    if (await there()) return true;
    await wait(20);
  }
  throw new Error(`never seen: ${what}\n${texts().slice(0, 300)}`);
};
// `window.tmdsSeen` is only in the build for tests (src/browser_eyes.rs).
const seen = () => (window.tmdsSeen ? JSON.parse(window.tmdsSeen()) : []);
const texts = () => seen().map(([t]) => t).join('\n');
const canvas = () => document.getElementById('tmds_canvas');
const point = (type, x, y, buttons) => {
  const how = { clientX: x, clientY: y, button: 0, buttons, pointerId: 1, isPrimary: true, bubbles: true, cancelable: true };
  canvas().dispatchEvent(type.startsWith('pointer') ? new PointerEvent(type, how) : new MouseEvent(type, how));
};
const click = async (text) => {
  const all = () => seen().filter(([t]) => t === text || t.startsWith(`${text}\n`));
  await until(() => all().length);
  await wait(150);
  const [x, y] = all().at(-1)[1];
  point('mousemove', x, y, 0); await wait(60);
  point('pointerdown', x, y, 1); await wait(60);
  point('pointerup', x, y, 0); await wait(60);
  point('mousemove', 5, 400, 0); await wait(120);
};
const key = (type, k) => (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent(type, { key: k, code: k, bubbles: true, cancelable: true }));
const add_game = async () => {
  await until('Add your game');
  const data = new DataTransfer();
  data.items.add(new File([await (await fetch('/test/rom')).blob()], 'game.nds'));
  for (const type of ['dragenter', 'dragover', 'drop']) canvas().dispatchEvent(new DragEvent(type, { dataTransfer: data, bubbles: true, cancelable: true }));
  await until('It is stored in this browser');
  await click('OK');
};
const begin_drive = async () => {
  // The app begins on Home, unless somebody has gone on from there already.
  await until(() => texts().includes('Go on with') || texts().includes('Restart'));
  if (texts().includes('Go on with')) await click('Go on with');
  await until('Restart');
  await click('Drive');
  await until('How to drive').catch(() => {});
  key('keydown', 'ArrowUp');
  await until(() => !texts().includes('How to drive') && texts().includes('Restart'));
  await wait(4500);
};
const end_drive = async () => {
  key('keyup', 'ArrowUp');
  await click('Stop');
  await until('Stopped before the finish');
};
const meta = () => document.querySelector('meta[name="tmds-version"]')?.content;
const started = () => until(() => document.getElementById('loading').hidden && !!window.tmdsSeen && seen().length > 0, 60);
const registration = () => navigator.serviceWorker?.getRegistration();
// The version that answers for this page.
const worker_version = () => new Promise((ok) => {
  const c = navigator.serviceWorker?.controller;
  if (!c) return ok(null);
  const { port1, port2 } = new MessageChannel();
  port1.onmessage = (e) => ok(e.data);
  c.postMessage('version', [port2]);
  setTimeout(() => ok('silent'), 3000);
});
const SITE = 'tmds-toolkit.site./tmds-toolkit/.';
// How often another worker has taken this page over. The old one is not to be asked again and again until it does: a browser waits until it has nothing to do.
let changes = 0;
navigator.serviceWorker?.addEventListener('controllerchange', () => changes++);
// Whether the page's `register` is through. Only from then on does the page look every hour.
let is_registered = false;
const container = window.ServiceWorkerContainer?.prototype;
if (container) {
  const { register } = container;
  container.register = async function (...a) {
    const kept = await register.apply(this, a);
    is_registered = true;
    return kept;
  };
}
const site_caches = async () => (window.caches ? (await caches.keys()).filter((k) => k.startsWith(SITE)) : []);
const is_there = (id) => !document.getElementById('home').hidden && !document.getElementById(id).hidden;
// As if the page had found out long ago that there is something newer.
const long_known = (looks = 0) => localStorage.setItem(`${SITE}old`, `${meta()} ${Date.now() - 3600e3} ${looks}`);
// As if the page had been open for more than an hour, and is looked at again.
const an_hour_later = () => {
  const real = Date.now.bind(Date);
  Date.now = () => real() + 3700e3;
  document.dispatchEvent(new Event('visibilitychange'));
  Date.now = real;
};

(async () => {
  const id = Math.random().toString(36).slice(2);
  for (;;) {
    try {
      const r = await fetch(`/test/next?page=${id}&tab=${encodeURIComponent(window.name || 'a')}`, { cache: 'no-store' });
      if (r.status !== 200) continue;
      const { n, code } = await r.json();
      let said;
      try { said = { n, is: (await eval(`(async () => {${code}\n})()`)) ?? null }; } catch (e) { said = { n, error: String(e?.stack || e) }; }
      await fetch('/test/said', { method: 'POST', body: JSON.stringify(said) });
    } catch {
      await wait(300);
    }
  }
})();
