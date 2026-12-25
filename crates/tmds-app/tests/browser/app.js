// Put into the real page by run.py, before anything else: does what a visitor does, and reports what the app says of it in the browser's
// console. The game is read from this computer, by 127.0.0.1, if run.py was given one.
const run = new URLSearchParams(location.search).get('run');
const said = [];
const start = performance.now();
for (const kind of ['info', 'log', 'warn', 'error', 'debug']) {
  const before = console[kind].bind(console);
  console[kind] = (...a) => {
    said.push([Math.round(performance.now()), a.join(' ').replace(/%c|color:[^;]*;?/g, ' ').trim()]);
    before(...a);
  };
}
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (what, seconds = 40) => {
  const end = performance.now() + seconds * 1000;
  while (performance.now() < end) {
    const s = said.find(([, text]) => text.includes(what));
    if (s) return s[0];
    await wait(5);
  }
  return null;
};
// How long after `t` it was said. Null: never.
const since = async (what, t) => {
  const at = await until(what);
  return at === null ? null : Math.round(at - t);
};
const canvas = () => document.getElementById('tmds_canvas');
const drop = (file) => {
  const data = new DataTransfer();
  data.items.add(file);
  for (const type of ['dragenter', 'dragover', 'drop']) canvas().dispatchEvent(new DragEvent(type, { dataTransfer: data, bubbles: true, cancelable: true }));
};
const databases = async () => (indexedDB.databases ? (await indexedDB.databases()).map((d) => d.name).sort() : null);

window.tmdsRun = (async () => {
  const out = { run, agent: navigator.userAgent, page_ms: Math.round(start) };
  out.library_ms = await until('read the library', 20);
  // Without WebGPU the page says why, and the app never starts.
  if (out.library_ms === null) {
    out.home = [...document.querySelectorAll('#home_reason, #home_detail_text')].map((e) => e.textContent).join(' ');
    out.said = said.map(([, s]) => s).slice(0, 20);
    return fetch('/result', { method: 'POST', body: JSON.stringify(out) });
  }
  if (run === 'add') {
    await wait(500);
    const game = await (await fetch('/rom')).blob();
    const t = performance.now();
    drop(new File([game], 'PERSONAL NAME.nds'));
    out.open_ms = await since('opened the ROM', t);
    out.kept_ms = await since('It is stored in this browser', t);
    const save = await fetch('/save');
    if (save.ok) {
      const t = performance.now();
      drop(new File([await save.blob()], 'PERSONAL NAME.sav'));
      out.save_ms = await since('Your save is open, and stored on this device', t);
    }
  } else if (run === 'next') {
    out.game_ms = await until('opened the game out of the library');
    if ((await fetch('/save')).ok) out.save_ms = await until('opened a save out of the library');
  } else if (run === 'library') {
    await wait(500);
    const library = await (await fetch('/library')).blob();
    const t = performance.now();
    drop(new File([library], 'PERSONAL NAME.zip'));
    out.import_ms = await since('Your library is back: 1 save.', t);
    out.save_ms = await since('opened a save out of the library', t);
    drop(new File([library], 'PERSONAL NAME.zip'));
    out.again_ms = await since('Nothing new is in this library. 1 thing was here already.', t);
  } else if (run === 'without') {
    await wait(500);
  }
  await wait(1500);
  out.databases = await databases();
  out.said = said.map(([, t]) => t).filter((t) => t.includes('tmds'));
  out.personal = said.some(([, t]) => t.includes('PERSONAL'));
  await fetch('/result', { method: 'POST', body: JSON.stringify(out) });
})();
