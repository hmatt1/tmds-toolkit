// A visitor from the first visit to a ghost in somebody else's browser, with clicks and keys, in the real app. Put into its page by run.py before
// anything else. `window.tmdsSeen` (src/browser_eyes.rs, only in the build for tests) tells what is painted and where.
const run = new URLSearchParams(location.search).get('run');
const said = [], steps = {}, start = performance.now();
for (const kind of ['info', 'log', 'warn', 'error', 'debug']) {
  const before = console[kind].bind(console);
  console[kind] = (...a) => { said.push(a.join(' ').replace(/%c|color:[^;]*;?/g, ' ').trim()); before(...a); };
}
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const canvas = () => document.getElementById('tmds_canvas');
const seen = () => (window.tmdsSeen ? JSON.parse(window.tmdsSeen()) : []);
const texts = () => seen().map(([t]) => t).join('\n');
const step = (name) => { steps[name] = Math.round(performance.now() - start); };
const until = async (what, seconds = 30) => {
  const end = performance.now() + seconds * 1000;
  const there = typeof what === 'function' ? what : () => texts().includes(what);
  while (performance.now() < end) {
    if (there()) return;
    await wait(10);
  }
  throw new Error(`never seen: ${what}\n${texts().slice(0, 1500)}`);
};
const never = (what) => { if (texts().includes(what)) throw new Error(`there is: ${what}`); };
const point = (type, x, y, buttons) => {
  const how = { clientX: x, clientY: y, button: 0, buttons, pointerId: 1, isPrimary: true, bubbles: true, cancelable: true };
  canvas().dispatchEvent(type.startsWith('pointer') ? new PointerEvent(type, how) : new MouseEvent(type, how));
};
// Clicks on the text that is exactly this: the last one, or the one with this number.
const click = async (text, nth = -1) => {
  await until(() => seen().filter(([t]) => t === text).at(nth));
  await wait(120);
  const [, [x, y]] = seen().filter(([t]) => t === text).at(nth);
  point('mousemove', x, y, 0); await wait(60);
  point('pointerdown', x, y, 1); await wait(60);
  point('pointerup', x, y, 0); await wait(60);
  point('mousemove', 5, 795, 0); await wait(120);
};
const key = (type, k) => (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent(type, { key: k, code: k, bubbles: true, cancelable: true }));
const drop = (file) => {
  const data = new DataTransfer();
  data.items.add(file);
  for (const type of ['dragenter', 'dragover', 'drop']) canvas().dispatchEvent(new DragEvent(type, { dataTransfer: data, bubbles: true, cancelable: true }));
};
// What the browser would download goes to run.py.
const make = URL.createObjectURL.bind(URL);
let blob = null;
URL.createObjectURL = (b) => { blob = b; return make(b); };
const click_link = HTMLAnchorElement.prototype.click;
HTMLAnchorElement.prototype.click = function () { if (!this.download) return click_link.call(this); };

// Whether the browser would ask before the page is left.
const asks = () => {
  const leave = new Event('beforeunload', { cancelable: true });
  window.dispatchEvent(leave);
  return leave.defaultPrevented;
};

const drive = async (ms) => {
  key('keydown', 'ArrowUp');
  await until('km/h');
  await until(() => /^[1-9]\d* km\/h$/m.test(texts()));
  await wait(ms);
  key('keyup', 'ArrowUp');
  await click('Stop');
  await until('Stopped before the finish');
};

const walks = {
  // Adds the game, drives, keeps the drive.
  async first() {
    await until('Add your game');
    step('the start page');
    const game = await (await fetch('/rom')).blob();
    if (asks()) throw new Error('it asks before there is anything');
    drop(new File([game], 'PERSONAL NAME.nds'));
    let asked = false;
    await until(() => { asked ||= asks(); return texts().includes('It is kept in this browser'); });
    if (!asked) throw new Error('it does not ask while the game is being written');
    step('the game is kept');
    await click('OK');
    await click('Drive');
    await until('How to drive');
    await until('Keys you choose are kept on this device.');
    await drive(2500);
    await click('Keep it');
    await until('Drive 1 is kept on this device.');
    step('the drive is kept');
    // Another key for the horn, and a second drive.
    await click('Drive again');
    await wait(500);
    await click('Keys');
    await until('How to drive');
    await click('Change', -4);
    await until('press a key');
    key('keydown', 'q'); key('keyup', 'q');
    await until('Q');
    await click('Close').catch(() => click('Start'));
    await drive(1200);
    await click('Keep it');
    await until('Drive 2 is kept on this device.');
    step('another one');
    // Nothing would be lost: the page may be left without a question.
    if (asks()) throw new Error('it asks although everything is kept');
  },
  // Comes back: watches it, races against it, gives it another name, saves it as a file.
  async back() {
    await until('Drive 2');
    await until('Drive 1');
    step('the drives are there');
    never('is not kept');
    never('Add your game');
    // The first one is the button; the last is the name in the picture.
    await click('Drive 2', 0);
    await until('Checked: its buttons give exactly this drive.');
    step('its buttons are tried');
    await click('Play');
    await until('Pause');
    await wait(400);
    await click('Pause');
    await click('Drive');
    // The keys that were chosen are still there; nobody has pressed one in this visit, so they are shown.
    await until('How to drive');
    await until('Q');
    await drive(600);
    await click('Leave');
    await click('Rename');
    await until('Save name');
    await wait(100);
    await click('Cancel');
    await click('Save as a file');
    for (let i = 0; i < 100 && !blob; i++) await wait(50);
    await fetch('/ghost', { method: 'POST', body: blob });
    step('saved as a file');
    await click('Library');
    await until('Your ghosts');
    await until('Stadium A1');
    await click('Watch it');
    await until('Pause');
    step('watched out of the library');
  },
  // Another person's browser: the game, and the file.
  async other() {
    await until('Add your game');
    const game = await (await fetch('/rom')).blob();
    drop(new File([game], 'PERSONAL NAME.nds'));
    await until('It is kept in this browser');
    drop(new File([await (await fetch('/ghost')).blob()], 'From a friend.ghost'));
    await until('It was driven on Stadium A1.');
    step('the ghost is there');
    await click('Watch it');
    await until('Checked: its buttons give exactly this drive.');
    await until('From a friend');
    step('and gives exactly this drive');
  },
};

window.tmdsWalk = (async () => {
  let failed = null;
  try { await walks[run](); } catch (e) { failed = String(e.message ?? e); }
  if (failed && !window.tmdsSeen) {
    const home = [...document.querySelectorAll('#home_reason, #home_detail_text')].map((e) => e.textContent).join(' ');
    if (home) return fetch('/result', { method: 'POST', body: JSON.stringify({ run, home }) });
  }
  await wait(1200);
  const personal = said.some((t) => t.includes('PERSONAL') || t.includes('friend'));
  await fetch('/result', { method: 'POST', body: JSON.stringify({ run, steps, failed, personal, said: failed ? said.filter((t) => t.includes('tmds')).slice(-12) : [] }) });
})();
