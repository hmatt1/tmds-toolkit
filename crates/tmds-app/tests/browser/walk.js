// A visitor from the first visit to a ghost in somebody else's browser, with clicks and keys, in the real app. Put into its page by run.py before
// anything else. `window.tmdsSeen` (src/browser_eyes.rs, only in the build for tests) tells what is painted and where.
const run = new URLSearchParams(location.search).get('run');
// As a browser that has no AAC, like Firefox.
if (new URLSearchParams(location.search).has('silent')) delete window.AudioEncoder;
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
// The longest time between two pictures since somebody began to wait: after more than a second the app lets a drive wait, since nobody has looked.
// The same while the last click was made: a press that is let go after more than 0.8 s, by the pictures, is no click for egui.
let gap = 0, last_picture = performance.now(), click_gap = 0;
const picture = () => {
  const now = performance.now();
  gap = Math.max(gap, now - last_picture);
  last_picture = now;
  requestAnimationFrame(picture);
};
requestAnimationFrame(picture);
const until = async (what, seconds = 30) => {
  const end = performance.now() + seconds * 1000;
  gap = 0;
  const there = typeof what === 'function' ? what : () => texts().includes(what);
  while (performance.now() < end) {
    if (there()) return;
    await wait(10);
  }
  gap = Math.max(gap, performance.now() - last_picture);
  throw new Error(`never seen: ${what}\n(at most ${Math.round(gap)} ms between two pictures, and ${Math.round(click_gap)} during the last click)\n${texts().slice(0, 1500)}`);
};
const never = (what) => { if (texts().includes(what)) throw new Error(`there is: ${what}`); };
const point = (type, x, y, buttons) => {
  const how = { clientX: x, clientY: y, button: 0, buttons, pointerId: 1, isPrimary: true, bubbles: true, cancelable: true };
  canvas().dispatchEvent(type.startsWith('pointer') ? new PointerEvent(type, how) : new MouseEvent(type, how));
};
// Waits, and until the app has painted since: on a busy machine a press, a move and the release would else come between two of its pictures.
const painted = async (ms) => {
  await wait(ms);
  for (let i = 0; i < 2; i++) await new Promise(requestAnimationFrame);
};
// Clicks on the text that is exactly this, or begins with this line: the last one, or the one with this number. `right`: so far beside it. `busy`: for so many
// milliseconds the page stands still before it is let go, as on a slow device that is loading something.
const click = async (text, nth = -1, right = 0, busy = 0) => {
  const is = (t) => t === text || t.startsWith(`${text}\n`);
  await until(() => seen().filter(([t]) => is(t)).at(nth));
  await painted(120);
  const [, [middle, y]] = seen().filter(([t]) => is(t)).at(nth);
  const x = middle + right;
  gap = 0;
  point('mousemove', x, y, 0); await painted(60);
  point('pointerdown', x, y, 1); await painted(60);
  for (const until = performance.now() + busy; performance.now() < until;);
  point('pointerup', x, y, 0); await painted(60);
  click_gap = Math.max(gap, performance.now() - last_picture);
  point('mousemove', 5, 795, 0); await painted(120);
};
// Presses here, moves there, lets go.
const drag = async (way) => {
  point('mousemove', ...way[0], 0); await painted(60);
  point('pointerdown', ...way[0], 1); await painted(60);
  for (const at of way.slice(1)) { point('mousemove', ...at, 1); await painted(60); }
  point('pointerup', ...way.at(-1), 0); await painted(120);
};
// Unfolds this, and scrolls so that all of it can be seen, or on until this one of it can. Where it was.
const unfold = async (text, wanted = null) => {
  await click(text);
  const [x, y] = place(text);
  point('mousemove', x, y, 0); await wait(60);
  for (let n = 0; n === 0 || wanted && n < 10 && !seen().some(([t]) => t === wanted); n++) {
    canvas().dispatchEvent(new WheelEvent('wheel', { clientX: x, clientY: y, deltaY: 300, bubbles: true, cancelable: true }));
    await painted(400);
  }
  return [x, y];
};
// Chooses a camera: by its button, or out of the list that stands there when the buttons don't fit (Edge's window is a little narrower).
const camera = async (name, now) => {
  await until('Camera');
  if (!seen().some(([t]) => t === name)) await click(now, 0);
  await click(name);
};
const place = (text) => {
  const found = seen().filter(([t]) => t === text).at(-1);
  if (!found) throw new Error(`there is no ${text}:\n${texts().slice(0, 1500)}`);
  return found[1];
};
// From Home, where the app begins, to what somebody was at the last time.
const go_on = async () => {
  await until(() => /^Go on (with|building)$/m.test(texts()));
  await click(texts().match(/^Go on (with|building)$/m)[0]);
};
// To that from any other page.
const to_what_is_open = async () => { await click('Home', 0); await go_on(); };
const explore = async (part) => { await click('Explore the game', 0); await click(part); };
// The button at the top left, with where it leads. The bar above it has the same name, and comes first.
const back_to = (place) => click(place, 1);
// How many devices for sound the page has asked for.
let devices = 0;
const Context = window.AudioContext;
window.AudioContext = class extends Context { constructor(...a) { super(...a); devices++; } };
// That something of another time is being opened.
const OPENING = 'tmds-toolkit.opening';
// What is stored of what somebody has chosen.
const settings = () => new Promise((ok, no) => {
  const r = indexedDB.open('tmds-toolkit.library');
  r.onerror = () => no(r.error);
  r.onsuccess = () => {
    const get = r.result.transaction('lists').objectStore('lists').get('settings');
    get.onerror = () => no(get.error);
    get.onsuccess = () => { r.result.close(); ok(JSON.parse(get.result ?? '{}')); };
  };
});
const chosen = async (when) => {
  const s = await settings();
  const is = [s.sound?.on, s.countdown, s.lines?.shown, s.lines?.colour?.by, s.effects?.crash?.on].join();
  if (is !== 'true,true,true,speed,false') throw new Error(`${when}, stored is: ${JSON.stringify(s)}`);
  const t = s.tracks ?? {};
  const views = [s.app?.view, s.speed, t.track, t.time_of_day, t.camera, t.markers, t.list, s.cars?.turning].join();
  if (views !== 'cars,0.5,sta/practice/1,sunset,above,false,false,false') throw new Error(`${when}, of the views is stored: ${JSON.stringify(s)}`);
};
const key = (type, k) => (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent(type, { key: k, code: k, bubbles: true, cancelable: true }));
// Until the page would ask before it is left, or would not any more.
const safe = async (yes, what) => {
  await until(() => asks() !== yes, 10).catch(() => { throw new Error(`${yes ? 'it asks' : 'it does not ask'}: ${what}`); });
};
const undo = () => {
  const how = { key: 'z', code: 'KeyZ', ctrlKey: true, bubbles: true, cancelable: true };
  for (const type of ['keydown', 'keyup']) (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent(type, how));
};
const drop = (file) => {
  const data = new DataTransfer();
  data.items.add(file);
  for (const type of ['dragenter', 'dragover', 'drop']) canvas().dispatchEvent(new DragEvent(type, { dataTransfer: data, bubbles: true, cancelable: true }));
};
// What the browser would download goes to run.py.
const make = URL.createObjectURL.bind(URL);
let blob = null;
const blobs = [];
URL.createObjectURL = (b) => { blob = b; blobs.push(b); return make(b); };
const click_link = HTMLAnchorElement.prototype.click;
HTMLAnchorElement.prototype.click = function () { if (!this.download) return click_link.call(this); };

// Whether the browser would ask before the page is left.
const asks = () => {
  const leave = new Event('beforeunload', { cancelable: true });
  window.dispatchEvent(leave);
  return leave.defaultPrevented;
};

const drive = async (ms) => {
  for (let i = 0; i < 5; i++) {
    key('keydown', 'ArrowUp');
    await until(() => !texts().includes('How to drive') && texts().includes('Restart'));
    // Speed and time are the game's own pictures, not texts. The countdown takes three seconds, and longer on a busy machine.
    await wait(4000 + ms);
    key('keyup', 'ArrowUp');
    await click('Stop');
    await until(() => texts().includes('Stopped before the finish') || texts().includes('Not started yet'));
    if (!texts().includes('Not started yet')) return;
    await click('Drive on');
  }
  throw new Error('the race does not begin');
};

// The longest that anything has worked in a frame since this was set to 0.
let work = 0;
const next_frame = window.requestAnimationFrame.bind(window);
window.requestAnimationFrame = (then) => next_frame((now) => {
  const from = performance.now();
  then(now);
  work = Math.max(work, performance.now() - from);
});
// At the wheel, with the keys known and the clock running.
const take_the_wheel = async () => {
  await click('Drive');
  await until('How to drive');
  key('keydown', 'ArrowUp'); key('keyup', 'ArrowUp');
  await until(() => !texts().includes('How to drive') && texts().includes('Restart'));
};
// In the builder: about where the road goes on. A second click right after one is none of its own.
const put = async () => {
  const [x, y] = [334 + (innerWidth - 334) / 2, innerHeight / 2];
  await wait(500);
  point('mousemove', x, y, 0); await wait(60);
  point('pointerdown', x, y, 1); await wait(30);
  point('pointerup', x, y, 0); await wait(60);
  point('mousemove', 5, 795, 0); await wait(120);
};
// With the gas held until this is there. A browser that gets no turn for a second pauses the drive, as for a tab that was hidden, and a key that is still held
// does not go on with it.
const gas_until = async (text) => {
  let pauses = 0, pressed = performance.now();
  key('keydown', 'ArrowUp');
  await until(() => {
    if (texts().includes(text)) return true;
    if (/^Paused$/m.test(texts()) && performance.now() - pressed > 500) {
      if (++pauses > 5) throw new Error('the drive does not go on after a pause');
      pressed = performance.now();
      key('keyup', 'ArrowUp'); key('keydown', 'ArrowUp');
    }
    return false;
  }, 60);
  key('keyup', 'ArrowUp');
  if (pauses) steps[`until ${text} the browser had no turn, pauses`] = pauses;
};
// A storage that takes everything and never says that it is done, until what this gives is called.
const goes_silent = () => {
  const { transaction } = IDBDatabase.prototype;
  const goes_on = (store) => { try { store.get('').onsuccess = () => goes_on(store); } catch { /* It was taken back. */ } };
  IDBDatabase.prototype.transaction = function (...a) {
    const t = transaction.apply(this, a);
    if (a[1] === 'readwrite') goes_on(t.objectStore('lists'));
    return t;
  };
  return () => { IDBDatabase.prototype.transaction = transaction; };
};
// How often the first track was tried, as it is stored.
const tries_stored = () => new Promise((ok, no) => {
  const r = indexedDB.open('tmds-toolkit.library');
  r.onerror = () => no(r.error);
  r.onsuccess = () => {
    const get = r.result.transaction('lists').objectStore('lists').get('library');
    get.onerror = () => no(get.error);
    get.onsuccess = () => { r.result.close(); ok(JSON.parse(get.result ?? '{}').tries?.['sta/practice/0'] ?? 0); };
  };
});
const tried_so_far = () => Number(texts().match(/Try (\d+)/)?.[1] ?? 0);
// The time of the finish is gone. As the best one it stays beside the clock.
const begins_anew = () => !texts().replaceAll('best 0:16.70', '').includes('0:16.70');
const press_r = () => { key('keydown', 'r'); key('keyup', 'r'); };
// What a tab that went has left behind.
const left_behind = () => Object.keys(localStorage).filter((k) => k.startsWith('tmds-toolkit.finished.'));
// The drives on the page Library in their order: only what is in sight is painted, so somebody scrolls down.
const names_kept = async () => {
  const all = [];
  point('mousemove', 640, 600, 0);
  for (let end = 0; end < 4;) {
    const now = texts().split('\n').filter((t) => /^Drive \d+$/.test(t));
    if (new Set(now).size !== now.length) throw new Error(`twice: ${now}`);
    const more = now.filter((n) => !all.includes(n));
    all.push(...more);
    end = more.length ? 0 : end + 1;
    canvas().dispatchEvent(new WheelEvent('wheel', { clientX: 640, clientY: 600, deltaY: 200, bubbles: true, cancelable: true }));
    await wait(120);
  }
  return all.join();
};
const listed = async (...wanted) => {
  const names = await names_kept();
  const want = wanted.map((n) => `Drive ${n}`).join();
  if (names !== want) throw new Error(`listed: ${names}\nand not: ${want}`);
};

// The pieces of sound that the page has handed to the browser: when each begins and ends, and whether anything is in it.
const pieces = [];
const begin = AudioBufferSourceNode.prototype.start;
AudioBufferSourceNode.prototype.start = function (at = 0, ...a) {
  const loud = this.buffer.getChannelData(0).some((s) => Math.abs(s) > 0.01);
  pieces.push({ at, end: at + this.buffer.duration, sides: this.buffer.numberOfChannels, loud });
  return begin.call(this, at, ...a);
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
    await until(() => { asked ||= asks(); return texts().includes('It is stored in this browser'); });
    if (!asked) throw new Error('it does not ask while the game is being written');
    step('the game is kept');
    await click('OK');
    await go_on();
    await click('Drive');
    await until('How to drive');
    await until('Keys you choose are stored on this device.');
    await drive(2500);
    await click('Keep it');
    await until('Drive 1 is stored on this device.');
    await until('your browser may clear what it keeps');
    step('the drive is kept');
    // Another key for the horn, and a second drive.
    await click('Drive again');
    await wait(500);
    await click('Keys');
    await until('How to drive');
    // Behind it are Restart, Back 2 seconds, Pause and Next camera.
    await click('Change', -5);
    await until('press a key');
    key('keydown', 'q'); key('keyup', 'q');
    await until('Q');
    await click('Close').catch(() => click('Start'));
    await drive(1200);
    await click('Keep it');
    await until('Drive 2 is stored on this device.');
    step('another one');
    // Nothing would be lost: the page may be left without a question.
    // The page knows it with the picture after the one that says so.
    await safe(true, 'everything is stored');
  },
  // Comes back: watches it, races against it, gives it another name, saves it as a file.
  async back() {
    await until('Drive 2');
    await until('Drive 1');
    step('the drives are there');
    never('is not stored');
    never('Add your game');
    await go_on();
    await click('Ghosts and lines (5)');
    // The first one is in the list; the last is the name in the picture.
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
    await click('Watch');
    await until('Pause');
    step('watched out of the library');
  },
  // Hunts: finish after finish without a click, with a storage that is full for a while.
  async hunt() {
    await until('Add your game');
    drop(new File([await (await fetch('/rom')).blob()], 'PERSONAL NAME.nds'));
    await until('It is stored in this browser');
    await click('OK');
    await go_on();
    await take_the_wheel();
    tmdsFinish(1, true);
    await until('gold medal');
    await until('Your first time here: 0:16.70');
    await until('Stored as Drive 1');
    for (const card of ['Keep it', 'Leave', 'is not stored']) never(card);
    // From now on there is something to lose. That is said once.
    await until('Your first drive is stored in this browser.');
    await click('OK');
    await safe(true, 'it is stored');
    step('stored without a click');
    press_r();
    await until(() => !texts().includes('Stored as'));
    // Which try it is depends on how quickly the first clock ran.
    await until(() => /Try [2-9] \u00b7 best 0:16\.70/.test(texts()));
    step('R begins the next try');
    // A pause right behind the line: whoever stands there is done with it.
    tmdsFinish(2, false);
    await until('As fast as your best');
    await until('Stored as Drive 2');
    never('Your first drive');
    // R right behind the line: the car still rolls.
    tmdsFinish(3, true);
    await until('It is stored in a moment');
    press_r();
    await until(begins_anew);
    await safe(true, 'the third is stored as well');
    step('R right behind the line');
    const put = IDBObjectStore.prototype.put;
    let tried = 0;
    IDBObjectStore.prototype.put = function () { tried += 1; throw new DOMException('no room', 'QuotaExceededError'); };
    tmdsFinish(4, true);
    await until('1 finished drive is not stored: there is no room left on this device.');
    await until('Drive 4 is not stored');
    await safe(false, 'it is only here');
    press_r();
    await until(begins_anew);
    // Then a storage that takes everything and never says that it is done.
    const answers_again = goes_silent();
    IDBObjectStore.prototype.put = function (...a) { tried += 1; return put.apply(this, a); };
    tmdsFinish(5, true);
    const before = tried;
    // It is tried again with that one.
    await until("2 finished drives are not stored: your browser's storage doesn't answer.");
    await until(() => tried > before);
    never('Stored as Drive 5');
    await safe(false, 'both are only here');
    IDBObjectStore.prototype.put = put;
    answers_again();
    press_r();
    await until(begins_anew);
    tmdsFinish(6, true);
    await until('Stored as Drive 6');
    never('not stored');
    await safe(true, 'all of them are stored');
    step('those that had to wait are stored');
    await click('Watch');
    await until('Pause');
    await until('Drive 6');
    // While somebody watches it begins a drive.
    press_r();
    await until(() => tried_so_far() >= 7);
    // Another tab comes to the front underway: the try that has begun is written at once, since no picture comes any more.
    await wait(2500);
    const tries = await tries_stored();
    Object.defineProperty(document, 'hidden', { configurable: true, get: () => true });
    document.dispatchEvent(new Event('visibilitychange'));
    delete document.hidden;
    let now = tries;
    for (let n = 0; n < 100 && now <= tries; n++) { await wait(50); now = await tries_stored(); }
    if (now <= tries) throw new Error(`tries on the list: ${tries}, and after the page was hidden ${now}`);
    step('tries are written when the page is hidden');
    await click('Stop');
    await click('Leave');
    step('R while watching');
    await click('Library');
    await until('Your ghosts');
    await listed(6, 5, 4, 3, 2, 1);
    step('six, the newest first');
  },
  // The tab goes right behind the line: another address takes its place, and nothing of this page runs after that.
  async leaves() {
    // Three medals, the best and the newest five.
    await go_on();
    await until('Ghosts and lines (9)');
    await take_the_wheel();
    // Those of the visit before are on the list: each finish was one.
    await until(() => tried_so_far() >= 7);
    if (left_behind().length) throw new Error('something is left although all was stored');
    // Two of them: nothing gets into the library any more.
    IDBObjectStore.prototype.put = function () { throw new DOMException('no room', 'QuotaExceededError'); };
    tmdsFinish(8, true);
    await until('Drive 7 is not stored');
    press_r();
    await until(begins_anew);
    tmdsFinish(7, true);
    await until('It is stored in a moment');
    await safe(false, 'it is only here');
    location.replace('?run=finds');
    await new Promise(() => {});
  },
  // Another tab leaves one more while this one stores the first: that is not thrown away with it.
  async finds() {
    if (left_behind().length !== 1) throw new Error(`left behind: ${left_behind().length}`);
    const place = left_behind()[0];
    const [head, one, two, ...more] = localStorage.getItem(place).split('\n');
    if (head !== 'finished 1 2' || !two || more.length) throw new Error(`left behind: ${head}`);
    localStorage.setItem(place, `finished 1 1\n${one}`);
    // What a newer version has left is not for this one.
    localStorage.setItem('tmds-toolkit.finished.newer', 'finished 9 1\nwho knows');
    const put = IDBObjectStore.prototype.put;
    let tried = 0;
    IDBObjectStore.prototype.put = function () { tried += 1; throw new DOMException('no room', 'QuotaExceededError'); };
    await until('1 finished drive is not stored: there is no room left on this device.');
    await until(() => tried);
    // The other tab was still there.
    localStorage.setItem(place, `finished 1 2\n${one}\n${two}`);
    IDBObjectStore.prototype.put = put;
    await go_on();
    await take_the_wheel();
    tmdsFinish(9, true);
    await until('Stored as Drive 8');
    await click('Stop');
    await until(() => left_behind().join() === 'tmds-toolkit.finished.newer');
    await until('"Drive 9" was not stored yet when the page was closed the last time. It is now.');
    never('1 finished drive is not stored');
    await safe(true, 'it is stored');
    step('the next visit has stored both');
    await click('Library');
    await until('Your ghosts');
    await listed(9, 8, 7, 6, 5, 4, 3, 2, 1);
    step('once, before the others');
  },
  // Another person's browser: the game, and the file.
  async other() {
    await until('Add your game');
    const game = await (await fetch('/rom')).blob();
    drop(new File([game], 'PERSONAL NAME.nds'));
    await until('It is stored in this browser');
    drop(new File([await (await fetch('/ghost')).blob()], 'From a friend.ghost'));
    await until('It was driven on Stadium A1.');
    step('the ghost is there');
    await click('Watch');
    await click('Ghosts and lines (4)');
    await until('Checked: its buttons give exactly this drive.');
    await until('From a friend');
    step('and gives exactly this drive');
  },
  // Everything that takes a drive away, one after the other: each has a way back, and the page is not left without a question before.
  async gone() {
    await until('Add your game');
    drop(new File([await (await fetch('/rom')).blob()], 'PERSONAL NAME.nds'));
    await until('It is stored in this browser');
    await click('OK');
    await go_on();
    for (let n = 1; n <= 3; n++) {
      await click('Drive');
      if (n === 1) await until('How to drive');
      // With the same gas for the same time they would be the same file, and the library has each only once.
      await drive(200 * n);
      await click('Keep it');
      await until(`Drive ${n} is stored on this device.`);
    }
    await safe(true, 'three are kept');
    for (const said of ['Drive 3 was undone.', 'Drive 3 and Drive 2 were undone.', 'Drive 3, Drive 2 and Drive 1 were undone.']) {
      undo();
      await until(said);
      // It is in the recycle bin, and not lost: nobody asks before the page is left.
      await until('In the recycle bin.');
      await safe(true, said);
    }
    await click('Bring them back');
    await safe(true, 'they are back');
    step('three undone drives are back');
    await click('Stadium A2');
    await until('author 0:19.01');
    await wait(1500);
    undo();
    await until('(Stadium A1) was undone.');
    await until('In the recycle bin.');
    await safe(true, 'undone from another track');
    await click('Bring it back');
    await safe(true, 'it is back');
    step('one from another track, too');

    await click('Library');
    await until('Your ghosts');
    const ghosts = () => texts().split('\n').filter((t) => /^Drive \d$/.test(t)).sort().join();
    await until(() => ghosts() === 'Drive 1,Drive 2,Drive 3');
    await click('Move to the bin');
    await until('is in the recycle bin.');
    await wait(300);
    await click('Move to the bin');
    // Undo is for the last one, and the bin has both.
    await click('Open the recycle bin');
    await until('2 ghosts, ');
    await click('Put all back');
    await until('2 ghosts are back.');
    await back_to('Library');
    await until(() => ghosts() === 'Drive 1,Drive 2,Drive 3');
    step('two that were moved to the bin are back');
    await click('Move to the bin');
    await until('is in the recycle bin.');
    await click('OK');
    await click('Open the bin');
    await until('It stays here until you delete it.');
    await click('Empty the bin…');
    await until('Nobody can bring it back after that.');
    await click('Not now');
    await wait(300);
    await click('Put back');
    await until('is back.');
    await back_to('Library');
    await until(() => ghosts() === 'Drive 1,Drive 2,Drive 3');
    step('one is put back on the page of the bin');

    await click('Watch');
    await until('Pause');
    await click('Pause');
    await click('Ghosts and lines (6)');
    await click("Don't keep it", 0);
    await until('is in the recycle bin.');
    await safe(true, 'it is in the recycle bin');
    await click('Library');
    await click('Open the bin');
    await click('Empty the bin…');
    // Nobody can say that at once.
    await wait(700);
    await click('Delete it for good');
    await until('is deleted.');
    await to_what_is_open();
    await safe(false, 'it is only here');
    await click('Save as a file');
    await until('Check that it arrived.');
    await wait(300);
    if (!asks()) throw new Error('a download that has begun counts as a file');
    await click('Keep it on this device');
    await safe(true, 'it is kept again');
    step('a download is no proof');
  },
  // The game is closed, and a drive waits for it: what is done with it in the library counts.
  async closed() {
    await until('Add your game');
    await click('Keep my game, saves, drives and settings for next time');
    const game = async () => drop(new File([await (await fetch('/rom')).blob()], 'PERSONAL NAME.nds'));
    await game();
    await until('It is open until you close this tab.');
    await click('OK');
    await go_on();
    await click('Drive');
    await until('How to drive');
    await drive(300);
    await click('Keep it');
    await until('Drive 1 is a ghost now, and not stored on this device.');
    await safe(false, 'it is only here');
    await click('Library');
    await until('Your ghosts');
    // The first row is the game's.
    await click('Close', 0);
    await click('Close it anyway');
    await until(() => !texts().includes('TrackMania DS (USA)\n32 MB'));
    await safe(false, 'it waits for the game');
    await click('Keep it');
    await until('Your ghost is stored on this device.');
    await safe(true, 'it is kept');
    step('Keep it counts without the game');
    await click("Don't keep it");
    await until('Your ghost is in the recycle bin now.');
    await safe(true, 'it is in the recycle bin');
    await click('Open the bin');
    await click('Empty the bin…');
    // Nobody can say that at once.
    await wait(700);
    await click('Delete it for good');
    await until('is deleted.');
    await back_to('Library');
    await safe(false, 'it is not kept any more');
    await click('Close');
    await until('Closed. It was not stored.');
    await safe(true, 'it was closed');
    // Its message is the newest, on top of that about the game.
    await click('Undo', 0);
    await safe(false, 'it is back');
    step('and so do Close and Undo');
    await game();
    await until('Drive 1');
    await safe(false, 'it is on its track, and only here');
    undo();
    await wait(500);
    if (texts().includes('was undone')) throw new Error('how things are is no step of anybody');
    step('and it comes back with the game');
  },
  // Hears the race, colours the lines by speed, edits a drive.
  async evening() {
    await until('Add your game');
    drop(new File([await (await fetch('/rom')).blob()], 'PERSONAL NAME.nds'));
    await until('It is stored in this browser');
    await click('OK');
    await go_on();
    if (devices) throw new Error('a device for sound before anybody wants one');
    await click('Stadium A2');
    await until('Gold');
    // A press counts however long the page has no time for it: this one was lost now and then.
    await click('Sound', -1, 0, 1500);
    if (devices !== 1) throw new Error(`${devices} devices for sound`);
    // The small arrow beside it, which has no text (`TO_THE_ARROW` in src/sounds/panel.rs).
    await click('Sound', -1, 37);
    await until('What you hear');
    await click('Begin with the countdown');
    await click('Crashes');
    await click('Close');
    await click('Ghosts and lines (3)');
    await click('Lines');
    await click('By speed');
    await until('Speed, km/h');
    step('sound, and lines by speed');
    await click('Drive');
    await until('How to drive');
    await drive(2500);
    await click('Keep it');
    await until('Drive 1 is stored on this device.');
    await click('Edit');
    await until('Still the same as Drive 1.');
    await wait(500);
    const [[, y], [x]] = [place('Left'), place(seen().some(([t]) => t === '0:01') ? '0:01' : '0:01.0')];
    await drag([[x, y], [x + 20, y], [x + 60, y]]);
    await until('Not the same as Drive 1 from');
    step('a press is added');
    await click('Keep as a ghost');
    await until('Drive 1, edited is stored on this device.');
    await safe(true, 'both are kept');
    if (devices !== 1) throw new Error(`${devices} devices for sound`);
    step('the edit is kept');
    await camera('Above the car', 'Behind the car');
    // Read, and out of the way.
    await click('OK');
    await click('Track');
    await unfold('More options');
    await click('Sunset');
    await click('Start, checkpoints, finish');
    await click('Ghosts and lines (5)');
    await click('1x');
    await click('1/2x');
    await click('List');
    never('Names in');
    await explore('Cars');
    await click('Turn slowly');
    await wait(900);
    await chosen('in the evening');
    step('and how everything is set');
  },
  // The next time all of it is there, and nothing sounds before the first click.
  async morning() {
    await until('Go on with');
    never('Driven lines');
    await click('Cars');
    await until('Turn slowly');
    step('the view that was open');
    await wait(1500);
    if (devices) throw new Error('a device for sound before the first click');
    // Before anything is chosen: soon after *Tracks* that is stored instead.
    await chosen('in the morning');
    await click('Tracks', 0);
    await click('Stadium A2');
    await until('Drive 1, edited');
    never('Names in');
    await until('Speed, km/h');
    step('drives and lines are there');
    never('holds the sound back');
    // The button, not the name in the picture.
    await click('Drive 1, edited', 0);
    await until('Checked: its buttons give exactly this drive.');
    await until(() => devices === 1, 5);
    step('the sound is on after a click');
    await click('Library');
    await click('Usual settings');
    await until('Your settings are as in the beginning.');
    await wait(900);
    const kept = await settings();
    if (kept.speed || kept.sound || kept.cars || kept.tracks?.camera || kept.tracks?.track !== 'sta/practice/1') throw new Error(`after Usual settings: ${JSON.stringify(kept)}`);
    await click('Undo');
    await explore('Cars');
    await wait(900);
    await chosen('after Undo');
    step('Usual settings, and back');
    await click('Library');
    await click('Forget everything…');
    await until('Your settings are as in the beginning then.');
    // Nobody can say that at once.
    await wait(700);
    await click('Yes, forget everything');
    await until('Everything is forgotten.');
    await wait(500);
    const left = Object.keys(await settings()).filter((k) => !['format', 'version', 'keep'].includes(k));
    if (left.length) throw new Error(`left is: ${left}`);
    drop(new File([await (await fetch('/rom')).blob()], 'PERSONAL NAME.nds'));
    await until('It is stored in this browser');
    await wait(500);
    never('Drive 1');
    await go_on();
    await until('Gold');
    never('Speed, km/h');
    never('Drive 1');
    step('and forgotten with the rest');
  },
  // Listens to a piece of music, holds it, saves it, and hears it in a race.
  async music() {
    await until('Add your game');
    drop(new File([await (await fetch('/rom')).blob()], 'PERSONAL NAME.nds'));
    await until('It is stored in this browser');
    await click('OK');
    await explore('Sounds');
    await click('Stadium race music');
    await until("Played from the game's notes");
    if (devices) throw new Error('a device for sound before anybody wants one');
    await click('Play');
    await until('0:03 of 2:03');
    const whole = (all) => {
      const gaps = all.slice(1).map((p, i) => Math.abs(p.at - all[i].end));
      if (all.length < 10 || Math.max(...gaps) > 1e-6) throw new Error(`the pieces do not lie end to end: ${JSON.stringify(all)}`);
      if (!all.every((p) => p.sides === 2) || !all.some((p) => p.loud)) throw new Error('it is silent, or has one side');
    };
    whole(pieces);
    step('it plays without a gap');
    await click('Pause');
    await wait(300);
    const held = [texts().match(/0:0\d of 2:03/)[0], pieces.length];
    await wait(1500);
    if ([texts().match(/0:0\d of 2:03/)[0], pieces.length].join() !== held.join()) throw new Error('it goes on in a pause');
    await click('Play');
    await until('0:06 of 2:03');
    whole(pieces);
    step('it is held, and goes on');
    // The page does nothing else while it makes the file. What plays goes on.
    const before = performance.now();
    await click('Save as WAV…');
    for (let i = 0; i < 200 && !blob; i++) await wait(50);
    const busy = Math.round(performance.now() - before);
    await wait(1500);
    whole(pieces);
    await fetch('/ghost', { method: 'POST', body: blob });
    await click('Stop');
    step(`saved as a file in ${busy} ms while it plays, without a gap`);
    await click('Tracks', 0);
    await click('Stadium A1');
    await until('Gold');
    pieces.length = 0;
    await click('Sound');
    await click('Play');
    await until(() => pieces.length > 60);
    if (!pieces.some((p) => p.loud)) throw new Error('a silent race');
    // Only the music is left, and then nothing.
    const silent = async (is) => { await wait(1500); pieces.length = 0; await until(() => pieces.length > 60); return pieces.every((p) => !p.loud) === is; };
    await click('Sound', -1, 37);
    await click('Signals only');
    if (!await silent(true)) throw new Error('"Signals only" is loud');
    await click('Music');
    if (!await silent(false)) throw new Error('no music in a race');
    step('and it is there in a race, without the engine');
    // At the wheel, with the restart right behind the line, and once more. That there is no gap either is for `sound_tests.rs` to say: a busy computer has
    // some while somebody drives, whatever they do.
    const is_heard = async () => {
      await wait(300);
      pieces.length = 0;
      await until(() => {
        // The app holds the race if no picture came for a second, as on a busy computer. Whoever sits there drives on.
        if (texts().includes('Resume')) { key('keydown', 'ArrowUp'); key('keyup', 'ArrowUp'); }
        return pieces.length > 60 && pieces.slice(-30).some((p) => p.loud);
      });
    };
    await click('Close');
    await take_the_wheel();
    for (const n of [1, 2, 3]) {
      tmdsFinish(n, true);
      await until('0:16.70');
      await wait(300);
      press_r();
      await until(begins_anew);
      await wait(300);
      press_r();
      await is_heard();
    }
    step('it is there for whoever begins again and again');
    tmdsFinish(4, true);
    await until('Stored as Drive 4');
    await wait(2000);
    await click('Watch');
    await until('Pause');
    await is_heard();
    step('and is there while they watch it');
  },
  // Comes back, and saves the open track as a 3D model, with either light.
  async model() {
    await click('Tracks', 0);
    await click('Stadium A1');
    await until('Gold');
    await unfold('More options', 'Save as 3D model\u2026');
    await click('Save as 3D model\u2026');
    for (const [light, says] of [['Light as in the game', 'Light and reflections stay'], ['Light of the other program', 'Reflections stay']]) {
      await click(light);
      await until(says);
      blob = null;
      const before = performance.now();
      await click('Save\u2026');
      await until(() => blob, 10);
      const took = Math.round(performance.now() - before);
      const [magic, version, length] = new Uint32Array(await blob.slice(0, 12).arrayBuffer());
      if (magic !== 0x46546c67 || version !== 2 || length !== blob.size) throw new Error('that is no glTF file');
      await until('Stadium_A1.glb');
      await fetch('/ghost', { method: 'POST', body: blob });
      step(`${light}: ${blob.size} bytes, ${took} ms with the click`);
    }
    await click('Close');
    never('Blender');
    // The same file, dropped: it is told what it is.
    drop(new File([blob], 'PERSONAL NAME.glb'));
    await until('Saved from the game');
    await until("can't be kept or put on a track yet");
    never('Keep it');
    step('and opened again');
  },
  // Looks at the cars last, and at another track.
  async place() {
    await until('Add your game');
    drop(new File([await (await fetch('/rom')).blob()], 'PERSONAL NAME.nds'));
    await until('It is stored in this browser');
    await click('OK');
    await go_on();
    await click('Stadium A2');
    await until('Gold');
    await unfold('More options');
    await click('Start, checkpoints, finish');
    await explore('Cars');
    await until('Turn slowly');
    await wait(900);
    if (localStorage.getItem(OPENING) !== null) throw new Error('nothing of another time was opened');
    step('the cars were looked at last');
  },
  // One page after the other in one tab: somebody reloads quickly, the app stops, it is reloaded, and again.
  async stops() {
    const visit = Number(sessionStorage.getItem('visit') ?? 0);
    sessionStorage.setItem('visit', visit + 1);
    const again = () => { setTimeout(() => location.reload(), 0); return new Promise(() => {}); };
    const stopped = 'This page stopped the last time';
    if (visit < 3) {
      // Quickly, twice: each time it is as it was.
      await go_on();
      await until('Turn slowly');
      never(stopped);
      await until(() => localStorage.getItem(OPENING) !== null, 5);
      if (visit < 2) return again();
      // Now it stops, some moments after its first picture, and somebody does what the page says.
      await wait(1500);
      window.tmdsShowFailure('made up for a test');
      if (localStorage.getItem(OPENING) !== 'failed') throw new Error('nobody knows of it');
      return again();
    }
    if (visit === 3) {
      await until(stopped);
      await until('Stadium A1');
      never('Turn slowly');
      if (localStorage.getItem(OPENING) !== null) throw new Error('there is still a note');
      await wait(900);
      const s = await settings();
      if (s.app?.view || s.tracks?.track || s.tracks?.markers !== false) throw new Error(`stored is: ${JSON.stringify(s)}`);
      return again();
    }
    if (visit === 4) {
      await go_on();
      await until('Stadium A1');
      await until('More options');
      never(stopped);
      // A page that was killed: nobody has said anything, and it is long ago.
      await explore('Cars');
      await wait(900);
      // Leaving in good order takes the note away, so it is written behind that.
      const left = () => localStorage.setItem(OPENING, String(Math.round(Date.now() / 1000) - 60));
      window.addEventListener('pagehide', left);
      document.addEventListener('visibilitychange', left);
      return again();
    }
    await until(stopped);
    await until('Stadium A1');
    step('it stopped once, and not again');
    await explore('Cars');
    await wait(900);
    step('and what was chosen is still there');
  },
  // It runs for some time: then the note is gone.
  async runs() {
    await go_on();
    await until('Turn slowly');
    if (localStorage.getItem(OPENING) === null) throw new Error('nobody has noted it');
    await until(() => localStorage.getItem(OPENING) === null, 14);
    never('This page stopped the last time');
    step('all is well after ten seconds');
  },
  // Saves the race as a video, calls one off, and looks at the card in between. The film goes to films.py.
  async film() {
    await until('Add your game');
    drop(new File([await (await fetch('/rom')).blob()], 'PERSONAL NAME.nds'));
    await until('It is stored in this browser');
    await click('OK');
    await go_on();
    await click('Play');
    await until('Pause');
    // Longer than the tyres need to come out of the loading.
    await wait(1500);
    const open = async () => {
      if (!texts().includes('Save video')) await click('Save as video\u2026');
      await until(' long, ');
    };
    await open();
    await click('1920 x 1080');
    await click('1280 x 720');
    await until(' long, ');
    const silent = texts().includes('cannot put sound into');
    if (silent !== texts().includes('With the sound beside it')) throw new Error(`the sound: ${texts()}`);
    step('the card');
    await click('Save video');
    await until('Saving a video');
    await safe(false, 'a video is being made');
    await until(() => / [1-9]\d* of \d+ pictures/.test(texts()));
    await click('Cancel');
    await until('The video was cancelled.');
    await safe(true, 'it was called off');
    if (blobs.length) throw new Error('a cancelled film was handed over');
    step('cancelled');
    await click('OK');
    await open();
    const from = performance.now();
    await click('Save video');
    await until('Saving a video');
    // The app goes on: the race plays, on another track.
    await click('Stadium A2');
    await click('Play');
    await until('Your browser is downloading', 100);
    step(`the film after ${Math.round(performance.now() - from)} ms`);
    if (blobs[0].type !== 'video/mp4') throw new Error(`it is ${blobs[0].type}`);
    await fetch('/ghost', { method: 'POST', body: blobs[0] });
    if (silent) {
      await until('The sound is ready.');
      await click('Download the sound');
      await fetch('/ghost', { method: 'POST', body: blobs[1] });
      step('its sound');
    } else if (blobs.length !== 1) throw new Error(`${blobs.length} files`);
  },
  // Builds a first track and drives it to the finish. Then the page goes, right after a change: the next one has to find it (tracks.py).
  async builds() {
    await until('Add your game');
    drop(new File([await (await fetch('/rom')).blob()], 'PERSONAL NAME.nds'));
    await until('It is stored in this browser');
    await click('OK');
    await click('Build', 0);
    await until('New track:');
    await click('Stadium');
    await until('To be raced it still needs a finish.');
    step('a new track');
    // The app's own work in its longest frame, in ms: the time between two frames would have that of all other programs in it.
    const longest = async (what) => {
      work = 0;
      await what();
      await wait(600);
      return Math.round(work * 10) / 10;
    };
    steps['the longest frame, with a block that is there'] = await longest(() => click('Straight'));
    await put();
    await put();
    await until('3 of 126 blocks');
    for (const name of ['Checkpoint', 'Boost', 'Curve 2 x 2', 'Tight curve']) steps[`the longest frame with ${name}`] = await longest(() => click(name));
    await put();
    await put();
    await click('Show finish blocks');
    await put();
    await until('Your track is ready.');
    await until('6 of 126 blocks');
    step('it is ready');
    await safe(true, 'the track is stored by itself');
    const from = performance.now();
    await click('Test drive');
    await until('Back to building');
    steps['until the drive is there'] = Math.round(performance.now() - from);
    never('How to drive');
    await gas_until('Drive again');
    const time = texts().match(/^\d+:\d\d\.\d\d$/m)?.[0];
    if (!time) throw new Error(`no time: ${texts()}`);
    // A test drive is stored nowhere but in the track, and nobody is raced.
    for (const word of ['Keep', 'Stored as', 'Watch', 'Against']) never(word);
    await click('Back to building');
    await until(`Your best time: ${time}.`);
    step(`driven in ${time}`);
    // From the block in the middle of the picture: a try.
    for (const type of ['keydown', 'keyup']) (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent(type, { key: 'Enter', code: 'Enter', shiftKey: true, bubbles: true, cancelable: true }));
    await until('Just a try from here.');
    await wait(700);
    key('keydown', 'Escape'); key('keyup', 'Escape');
    await until(`Your best time: ${time}.`);
    step('a try from the middle');
    // The same track as a race: its finish is stored by itself, like any other.
    await click('More');
    await click('Race it');
    await take_the_wheel();
    never('Drive 1');
    await gas_until('Stored as Drive 1');
    await until('Your first time here');
    await until('Your first drive is stored in this browser.');
    await click('OK');
    await safe(true, 'the race is stored');
    await click('Stop');
    await click('Build on it');
    await until('6 of 126 blocks');
    step('raced, and stored without a click');
    // Again, and away with Escape.
    await click('Test drive');
    await until('Restart');
    await wait(700);
    key('keydown', 'Escape'); key('keyup', 'Escape');
    await until('Your track is ready.');
    await safe(true, 'the time is stored as well');
    never('not stored');
    // The page goes before that can be stored.
    await click('Undo');
    await until('5 of 126 blocks');
    // It is stored a second after the change: on a busy computer that can be over before anybody looks. Then once more.
    for (let i = 0; i < 5 && !asks(); i++) {
      await click('Redo');
      await until('6 of 126 blocks');
      await click('Undo');
      await until('5 of 126 blocks');
    }
    if (!asks()) throw new Error('it was stored already: this tries nothing');
    sessionStorage.setItem('steps', JSON.stringify(steps));
    location.href = '/walk/?run=found';
    await new Promise(() => {});
  },
  async found() {
    // The browser of the visit before was killed soon after it had opened this, which the app rightly takes for a page that stopped (`stops`). Here that was us.
    // This runs before the app does. To wait there until the note is gone is no help: a killed browser forgets that it has taken it away.
    localStorage.removeItem(OPENING);
    Object.assign(steps, JSON.parse(sessionStorage.getItem('steps') ?? '{}'));
    sessionStorage.removeItem('steps');
    // The page went while somebody was building: they go on there. Out of it, there is one track, however often somebody has been here.
    await until('Go on building');
    await click('Build', 0);
    await until('New track:');
    if (seen().filter(([t]) => t.startsWith('My track')).length !== 1) throw new Error(`not one track: ${texts()}`);
    await click('My track');
    await until('5 of 126 blocks');
    await until('To be raced it still needs a finish.');
    await until('Stored on this device');
    never('Not stored');
    await safe(true, 'the track is stored');
    const left = () => Object.keys(localStorage).filter((k) => k.startsWith('tmds-toolkit.tracks.'));
    await until(() => left().length === 0, 10).catch(() => { throw new Error(`still put aside: ${left()}`); });
    await click('Test drive');
    await until('Back to building');
    key('keydown', 'Escape'); key('keyup', 'Escape');
    await until('To be raced it still needs a finish.');
    step('found again');
    // The storage takes the next change and never says so: it is said that it is not stored, and tried again by itself.
    const answers_again = goes_silent();
    await put();
    await until('6 of 126 blocks');
    await until('Not stored', 40);
    await safe(false, 'the change is only here');
    answers_again();
    await until('Stored on this device', 40);
    never('Not stored');
    await click('Undo');
    await until('5 of 126 blocks');
    await safe(true, 'it is stored again');
    step('a storage without an answer');
    // What was driven on it as it was is still there, and once.
    await click('Library');
    await until('Your ghosts');
    await listed(1);
  },
  // With the box unticked nothing is kept, a track neither: the page asks before it is left, and three visits leave nothing behind (tracks.py).
  async unticked() {
    const visit = Number(sessionStorage.getItem('visit') ?? 1);
    await until('Add your game');
    await wait(300);
    const kept = () => Object.keys(localStorage).filter((k) => k.startsWith('tmds-toolkit.tracks.'));
    if (kept().length) throw new Error(`visit ${visit} finds ${kept()}`);
    if (visit === 1) await click('Keep my game, saves, drives and settings for next time');
    drop(new File([await (await fetch('/rom')).blob()], 'PERSONAL NAME.nds'));
    await click('Build', 0);
    await until('New track:');
    never('My track');
    await wait(1500);
    never('My track');
    await click('Stadium');
    await until('1 of 126 blocks');
    await until('Not stored');
    await safe(false, 'a track that is kept nowhere');
    step(`visit ${visit}`);
    if (visit === 3) return;
    Object.assign(steps, JSON.parse(sessionStorage.getItem('steps') ?? '{}'));
    sessionStorage.setItem('steps', JSON.stringify(steps));
    sessionStorage.setItem('visit', visit + 1);
    location.href = `/walk/?run=unticked&visit=${visit + 1}`;
    await new Promise(() => {});
  },
  async after() {
    // The storage needs long to begin. The app says so, and what is stored comes all the same, without a click.
    const { get, set } = Object.getOwnPropertyDescriptor(IDBRequest.prototype, 'onsuccess');
    let is_first = true;
    Object.defineProperty(IDBRequest.prototype, 'onsuccess', { configurable: true, enumerable: true, get, set(f) {
      if (!f || !is_first || !(this instanceof IDBOpenDBRequest)) return set.call(this, f);
      is_first = false;
      set.call(this, (e) => setTimeout(() => f.call(this, e), 12000));
    } });
    await until("storage doesn't answer", 60);
    step('nothing for ten seconds');
    for (const n of [1, 2, 3]) await until(`Drive ${n}`);
    step('all three the next time');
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
