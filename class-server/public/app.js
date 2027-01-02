'use strict';
const LK = LivekitClient;
const { Track, RoomEvent } = LK;
const $ = (id) => document.getElementById(id);
const show = (id, on) => { $(id).hidden = !on; };
const params = new URLSearchParams(location.hash.slice(1));
const HOP = Number(/^r(\d+)\.localhost$/.exec(location.hostname)?.[1] || 0);
const hopUrl = (n, p) => `http://r${n}.localhost:${location.port}/#${p}`;
// See askAgain() below: this PC may have to use another local name.
let moving = false;
if (!HOP) {
  let n = Number(params.get('hop') || 0);
  try { if (n) localStorage.setItem('hop', n); else n = Number(localStorage.getItem('hop') || 0); } catch { /* not important */ }
  if (n > 0 && n < 1000) { moving = true; params.delete('hop'); location.replace(hopUrl(n, params)); }
}
history.replaceState(null, '', '/'); // the ticket must not stay in the address
const saved = (() => { try { return JSON.parse(sessionStorage.getItem('class') || 'null') || {}; } catch { return {}; } })();
const isHost = (params.get('role') || saved.role) === 'host';
const APP_VERSION = params.get('app') || saved.app || '';
// Small service of the ApnaDesk app on this PC, for the windows on the desktop.
const CTL = Number(params.get('ctl') || saved.ctl || 0), CTL_KEY = params.get('ck') || saved.ck || '';
const appIs = (n) => (([a, b, c]) => a > 0 || b > 1 || (b === 1 && c >= n))(APP_VERSION.split('.').map(Number));
const HIDES_CLASS = (([a, b, c]) => a > 0 || b > 3 || (b === 3 && c >= 1))(APP_VERSION.split('.').map(Number));
const NEW_APP = appIs(8), CAN_SIGN = appIs(9) && !!CTL;
// Asks the app to do something on this PC. Returns its answer as text.
async function app(action, body) {
  const r = await fetch(`http://127.0.0.1:${CTL}/${action}/${CTL_KEY}`, { method: 'POST', body });
  if (!r.ok) throw new Error((await r.text().catch(() => '')) || `status ${r.status}`);
  return r.text();
}
function windows(action) { // hide | show | flash, from app 0.1.8 also hide-app | show-class
  if (!CTL || !CTL_KEY) return;
  if (!NEW_APP && action === 'hide-app') return;
  if (!NEW_APP && action === 'show-class') action = 'show';
  fetch(`http://127.0.0.1:${CTL}/${action}/${CTL_KEY}`, { method: 'POST' })
    .then((r) => { if (!r.ok) throw new Error(`status ${r.status}`); })
    .catch((e) => {
      failed(`windows ${action}`, e);
      if (action === 'hide') toast('ApnaDesk windows could not be minimised. Please minimise them yourself.', 12000);
    });
}
let desktopCleared = false;
function clearDesktop(on) {
  if (!isHost || on === desktopCleared) return;
  desktopCleared = on;
  windows(on ? 'hide' : 'show-class');
}
const knock = () => { if (desktopCleared || document.hidden) windows('flash'); };

let session = '', me = '', room = null, hostPid = '', timer = 0, known = new Set(), busy = false, closing = false, changes = 0;
let people = new Map(); // host only: pid -> what the server knows about a student
let pollNow = () => {}, lastChat = 0, hands = new Set();
let mine = { camera: true, ask: null, wanted: false, stopped: false, hand: false }; // student only
const photos = new Map(); // host only: pid -> picture

// ---- small helpers --------------------------------------------------------
const store = {
  get(k) { try { return localStorage.getItem(k) || ''; } catch { return ''; } },
  set(k, v) { try { localStorage.setItem(k, v); } catch { /* not important */ } },
};
let toastTimer = 0;
function toast(text, ms = 6000) {
  $('toast').textContent = text; show('toast', true);
  clearTimeout(toastTimer); toastTimer = setTimeout(() => show('toast', false), ms);
}
// Every problem stays on the screen until it is solved, and the server owner can see it too.
function report(step, text) { if (session) call('report', { step, text }).catch(() => {}); }
function failed(step, e) {
  console.error(step, e);
  report(step, `${e?.name || 'Error'}: ${e?.message || e}`);
}
window.addEventListener('error', (e) => { failed('page', e.error || e.message); toast(`Something went wrong: ${e.message}`, 12000); });
window.addEventListener('unhandledrejection', (e) => { failed('page', e.reason); toast(`Something went wrong: ${e.reason?.message || e.reason}`, 12000); });

const STEPS = { server: 'Class server reached', signed: 'Signed in with your ApnaDesk ID', service: 'Sound and video service ready', created: 'Class created', media: 'Sound and screen connected' };
const steps = new Map();
function step(id, state, note = '') { // state: doing | ok | bad
  steps.set(id, { state, note });
  const words = { doing: 'working', ok: 'done', bad: 'failed' };
  $('steps').replaceChildren(...Object.keys(STEPS).filter((k) => steps.has(k) && (isHost || k !== 'created')).map((k) => {
    const v = steps.get(k);
    return el('li', { className: v.state }, el('span', { className: 'mark', textContent: words[v.state] }), STEPS[k], ...(v.note ? [el('small', { textContent: v.note })] : []));
  }));
  show('steps', steps.size > 0);
}
function formProblem(text) { $('form-msg').textContent = text; show('form-msg', !!text); }

// ---- talking to the class server ----------------------------------------------
// This page talks to ApnaDesk on this PC, and ApnaDesk talks to the class server. When
// something is in the way, say which part it is, and try again before giving up.
const sleep = (ms) => new Promise((f) => setTimeout(f, ms));
const WHY = {
  app: () => 'ApnaDesk on this PC stopped carrying the class. Your internet is not the problem. Keep this window open, go to ApnaDesk and open Live Class again.',
  slow: () => 'The class server is very slow to answer. Your connection or the server is busy.',
  offline: () => 'The ApnaDesk server does not answer. Check the internet on this PC. If websites open, the server is off: tell the host.',
  port: () => 'Your internet works, but the class server does not answer (port 7443). This network may block it, or the class server is stopped. If others are in the class, try another network, for example a phone hotspot.',
  stopped: () => 'Your internet works, but the class server is not running. Tell the host.',
  clock: () => 'The date or time of this PC is wrong, so the secure connection fails. Open Windows Settings > Time & language > Date & time and turn on "Set time automatically".',
  secure: () => 'Something on this PC or network changes the secure connection, often an antivirus with web scanning, a VPN or a proxy. Turn it off for ApnaDesk, or try another network.',
  other: () => 'The class server gave an unexpected answer.',
};
const trouble4 = (kind) => Object.assign(new Error((WHY[kind] || WHY.other)()), { kind });
async function ask(name, data = {}) {
  let r;
  try {
    r = await fetch(`/api/${name}`, { method: 'POST', headers: { 'content-type': 'application/json', 'x-class-session': session }, body: JSON.stringify(data), signal: AbortSignal.timeout(20000) });
  } catch (e) { throw trouble4(e?.name === 'TimeoutError' ? 'slow' : 'app'); }
  const o = await r.json().catch(() => ({}));
  if (r.ok) return o;
  if (r.headers.has('x-apnadesk-bridge')) throw trouble4(o.reason);
  throw Object.assign(new Error(o.error || 'Something went wrong.'), { status: r.status, reason: o.reason });
}
// These may run twice without harm. Others are repeated only if they never left this PC.
const ONCE = new Set(['chat', 'login', 'report']);
// Asked in the background, where the next round is the next try.
const QUIET = new Set(['state', 'report', 'host/photo', 'host/recording']);
const canRepeat = (name, e) => !!e.kind && (!ONCE.has(name) || !['app', 'slow'].includes(e.kind));
async function call(name, data = {}) {
  const tries = QUIET.has(name) ? 1 : 5;
  for (let n = 1, signed = false; ; n++) {
    try {
      const o = await ask(name, data);
      if (n > 1) step('server', 'ok');
      return o;
    } catch (e) {
      if (e.reason === 'session' && CAN_SIGN && !signed && name !== 'login' && name !== 'report') { signed = true; n--; await signIn(); continue; }
      if (n >= tries || !canRepeat(name, e)) { if (e.kind && tries > 1) step('server', 'bad'); throw e; }
      console.warn(name, e.message);
      step('server', 'doing', `${e.message} Trying again (${n + 1} of ${tries})…`);
      await sleep(Math.min(1000 * 2 ** (n - 1), 5000));
    }
  }
}
// The app gave this window one ticket. Later tickets come from the app's local service.
let ticket = Object.fromEntries(['id', 'pk', 'sig', 'nonce'].map((k) => [k, params.get(k)]));
let signing = null;
function signIn() {
  signing ||= (async () => {
    let t = ticket;
    if (!t?.nonce) {
      if (!CAN_SIGN) throw Object.assign(new Error('This window has expired. Close it and open Live Class again from ApnaDesk.'), { status: 401 });
      let r;
      try { r = await fetch('/api/challenge', { signal: AbortSignal.timeout(20000) }); } catch { throw trouble4('app'); }
      const o = await r.json().catch(() => ({}));
      if (!r.ok) throw r.headers.has('x-apnadesk-bridge') ? trouble4(o.reason) : Object.assign(new Error(o.error || 'The class server is busy.'), { status: r.status });
      const [id, pk, sig] = (await app('sign', o.nonce).catch(() => { throw trouble4('app'); })).split(',');
      t = { id, pk, sig, nonce: o.nonce };
    }
    let o;
    try { o = await ask('login', t); } catch (e) { if (!e.kind || (CAN_SIGN && ['app', 'slow'].includes(e.kind))) ticket = null; throw e; } // used up, or maybe
    ticket = null;
    session = o.session; me = o.id.replace(/(\d)(?=(\d{3})+$)/g, '$1 ');
    remember();
  })().finally(() => { signing = null; });
  return signing;
}
function remember() {
  try { sessionStorage.setItem('class', JSON.stringify({ session, me, role: isHost ? 'host' : 'student', app: APP_VERSION, ctl: CTL, ck: CTL_KEY })); } catch { /* not important */ }
}
// Nothing else talks to the server while a student waits for the lesson to begin. Without
// this, ApnaDesk 0.1.8 and older ends its helper after two minutes of silence.
setInterval(() => { if (session && !timer) call('state').then(() => { if (steps.get('server')?.state === 'bad') { step('server', 'ok'); formProblem(''); } }, (e) => { if (e.kind) step('server', 'bad', e.message); }); }, 15000);

const act = (fn) => async (ev) => {
  ev?.preventDefault?.();
  const b = ev?.submitter || ev?.currentTarget;
  if (b) b.disabled = true;
  try { await fn(ev); } catch (e) { toast(e.message); } finally { if (b) b.disabled = false; }
};
function el(tag, props = {}, ...kids) { const n = Object.assign(document.createElement(tag), props); n.append(...kids); return n; }
function chime(sink, notes = [660, 880]) {
  try {
    const a = new AudioContext(sink ? { sinkId: sink } : {});
    notes.forEach((f, i) => {
      const o = a.createOscillator(), g = a.createGain(), t = a.currentTime + i * 0.18;
      o.frequency.value = f; g.gain.setValueAtTime(0.2, t); g.gain.exponentialRampToValueAtTime(0.001, t + 0.3);
      o.connect(g).connect(a.destination); o.start(t); o.stop(t + 0.3);
    });
    setTimeout(() => a.close(), 1000);
  } catch (e) { console.warn(e); }
}

// ---- devices --------------------------------------------------------------
// ---- profile photo (students) ------------------------------------------------
const photo = () => store.get('photo');
function drawPhoto() {
  $('photo').src = photo() || 'data:,'; show('photo', !!photo()); show('photo-remove', !!photo());
}
$('photo-file').addEventListener('change', async (ev) => {
  const file = ev.target.files[0];
  ev.target.value = '';
  if (!file) return;
  try {
    const img = await createImageBitmap(file), side = Math.min(img.width, img.height), c = document.createElement('canvas');
    c.width = c.height = 160;
    c.getContext('2d').drawImage(img, (img.width - side) / 2, (img.height - side) / 2, side, side, 0, 0, 160, 160);
    store.set('photo', c.toDataURL('image/jpeg', 0.8));
    drawPhoto();
  } catch { toast('This picture cannot be used. Choose a JPG or PNG file.'); }
});
$('photo-remove').addEventListener('click', () => { store.set('photo', ''); drawPhoto(); });

const KINDS = { audioinput: 'microphone', audiooutput: 'speaker', videoinput: 'camera' };
const chosen = { audioinput: store.get('audioinput'), audiooutput: store.get('audiooutput'), videoinput: store.get('videoinput') };
let list = [], micStream = null, camStream = null, meterStop = null;

const HOWTO = {
  microphone: 'Windows Settings > Privacy & security > Microphone: turn on "Microphone access" and "Let desktop apps access your microphone".',
  camera: 'Windows Settings > Privacy & security > Camera: turn on "Camera access" and "Let desktop apps access your camera".',
};
async function explain(e, what) {
  if (e?.name === 'NotAllowedError') {
    if (/system/i.test(e.message)) return { text: `Windows is blocking the ${what}. Open ${HOWTO[what]} Then press "Try again".`, windows: true, button: 'Try again' };
    const state = await navigator.permissions.query({ name: what }).then((x) => x.state, () => 'denied');
    if (state === 'prompt') return { text: `The ${what} question was closed without an answer. Press "Ask again", then choose Allow.`, button: 'Ask again' };
    return { text: `The ${what} was blocked in this window. Press "Ask again" and choose Allow.`, button: 'Ask again', hop: true };
  }
  const text = e?.name === 'NotFoundError' ? `No ${what} was found. Connect one and press "Try again".`
    : e?.name === 'NotReadableError' ? `The ${what} is being used by another program, or Windows cannot open it. Close that program, then press "Try again".`
    : `The ${what} did not start. Choose another one from the list, or press "Try again".`;
  return { text, button: 'Try again' };
}
const trouble = new Map(); // microphone | camera -> what explain() returned
function drawTrouble() {
  for (const box of document.querySelectorAll('.trouble')) {
    box.replaceChildren(...[...trouble].map(([what, t]) => el('div', { className: 'problem' }, el('p', { textContent: t.text }),
      el('div', { className: 'row' }, el('button', { type: 'button', textContent: t.button, onclick: act(() => askAgain(what)) }),
        ...(t.windows ? [el('a', { href: `ms-settings:privacy-${what === 'camera' ? 'webcam' : 'microphone'}`, textContent: `Open Windows ${what} settings` })] : []),
        ...(what === 'camera' ? [el('button', { type: 'button', className: 'plain', textContent: 'Continue without camera', onclick: () => fine('camera') })] : [])))));
    box.hidden = !trouble.size;
  }
}
async function problem(e, what) {
  failed(what, e);
  trouble.set(what, await explain(e, what));
  drawTrouble();
}
function fine(what) { if (trouble.delete(what)) drawTrouble(); }

// After "Block", a browser never asks again for the same address. The next local
// name (r1.localhost, r2.localhost...) is a new address for it, on the same PC, so
// the question appears again. The class goes on: we carry our session across.
async function askAgain(what) {
  if (trouble.get(what)?.hop) {
    const p = new URLSearchParams({ hop: HOP + 1, role: isHost ? 'host' : 'student', session, me, app: APP_VERSION, ctl: CTL, ck: CTL_KEY, want: what,
      name: formOf().name.value, host: $('join-form').host.value, title: $('host-form').elements.title.value });
    moving = closing = true;
    await stopRecording();
    await room?.disconnect().catch(() => {});
    if (HOP) location.replace(`http://127.0.0.1:${location.port}/#${p}`); // it remembers the new name
    else { store.set('hop', 1); p.delete('hop'); location.replace(hopUrl(1, p)); }
    return;
  }
  if (room) return turnOn(what === 'camera' ? 'Camera' : 'Microphone', true);
  if (what === 'camera') { $('use-cam').checked = true; await startCamPreview(); } else await startMicPreview();
  await refreshDevices();
}
const has = (kind, id) => list.some((d) => d.kind === kind && d.deviceId === id);
const pick = (kind) => (has(kind, chosen[kind]) ? chosen[kind] : 'default');
async function refreshDevices() {
  const all = await navigator.mediaDevices.enumerateDevices();
  list = all.filter((d) => d.deviceId);
  for (const s of document.querySelectorAll('select[data-kind]')) {
    const kind = s.dataset.kind;
    const items = list.filter((d) => d.kind === kind);
    s.replaceChildren(...items.map((d, i) => new Option(d.label || `${KINDS[kind]} ${i + 1}`, d.deviceId)));
    // Until the person allows a device once, the browser tells only that there is one.
    if (!items.length) s.append(new Option(all.some((d) => d.kind === kind) ? `${KINDS[kind][0].toUpperCase()}${KINDS[kind].slice(1)} found. Its name appears after the test` : `No ${KINDS[kind]} found`, ''));
    s.disabled = !items.length;
    s.value = has(kind, pick(kind)) ? pick(kind) : items[0]?.deviceId || '';
  }
}
const want = (kind) => { const id = pick(kind); return id === 'default' && !has(kind, 'default') ? {} : { deviceId: { exact: id } }; };
const stopStream = (s) => s?.getTracks().forEach((t) => t.stop());

async function startMicPreview() {
  meterStop?.(); meterStop = null; stopStream(micStream); micStream = null;
  try {
    micStream = await navigator.mediaDevices.getUserMedia({ audio: want('audioinput') });
  } catch (e) { await problem(e, 'microphone'); return; }
  fine('microphone');
  meterStop = meter(micStream, $('level'));
}
// Moves a bar with the voice. Returns what ends it.
function meter(stream, bar, heard = () => {}) {
  const ctx = new AudioContext(), an = ctx.createAnalyser(), buf = new Uint8Array(an.fftSize = 512);
  ctx.createMediaStreamSource(stream).connect(an);
  const t = setInterval(() => {
    an.getByteTimeDomainData(buf);
    const peak = buf.reduce((m, v) => Math.max(m, Math.abs(v - 128)), 0) / 128;
    bar.style.transform = `scaleX(${Math.min(1, peak * 1.8)})`;
    if (peak > 0.04) heard();
  }, 80);
  return () => { clearInterval(t); ctx.close(); };
}
async function startCamPreview() {
  stopStream(camStream); camStream = null; $('preview').srcObject = null;
  show('cam-row', $('use-cam').checked); show('preview', $('use-cam').checked);
  if (!$('use-cam').checked) return;
  try {
    camStream = await navigator.mediaDevices.getUserMedia({ video: { ...want('videoinput'), width: 640, height: 360 } });
    $('preview').srcObject = camStream;
    fine('camera');
    await refreshDevices();
  } catch (e) { $('use-cam').checked = false; show('cam-row', false); show('preview', false); await problem(e, 'camera'); }
}
function stopPreview() { meterStop?.(); meterStop = null; stopStream(micStream); stopStream(camStream); micStream = camStream = null; $('preview').srcObject = null; }

// ---- device test during the class ------------------------------------------------
// In the host's side panel, and in the Devices window of a student. Nothing of it is sent.
const TEST = { videoinput: { button: 't-cam', word: 'Camera' }, audioinput: { button: 't-mic', word: 'Microphone' } };
const tests = { videoinput: null, audioinput: null }; // running ones: what ends them
function testSays(text) { $('t-text').textContent = text; show('t-text', !!text); }
function stopTest(kind) {
  tests[kind]?.(); tests[kind] = null;
  $(TEST[kind].button).textContent = TEST[kind].word; $(TEST[kind].button).setAttribute('aria-pressed', false);
  show(kind === 'videoinput' ? 't-video' : 't-meter', false);
}
function stopTests() { stopTest('videoinput'); stopTest('audioinput'); testSays(''); }
async function startTest(kind) {
  const what = KINDS[kind], { button, word } = TEST[kind];
  stopTests(); testSays(`Opening the ${what}…`);
  let stream;
  try {
    stream = await navigator.mediaDevices.getUserMedia(kind === 'videoinput' ? { video: { ...want(kind), width: 640, height: 360 } } : { audio: want(kind) });
  } catch (e) {
    failed(`test ${what}`, e);
    testSays(e.name === 'NotAllowedError' && !/system/i.test(e.message) ? `The ${what} was blocked in this window. Test it on the first page, before the class, and choose Allow.`
      : (await explain(e, what)).text.replace(/press "(Try|Ask) again"/, `press "${word}" again`));
    return;
  }
  await refreshDevices();
  const name = stream.getTracks()[0].label || what, timers = [setTimeout(() => stopTests(), 60000)];
  let end = () => {};
  if (kind === 'videoinput') {
    $('t-video').srcObject = stream; show('t-video', true);
    testSays(`Your camera works: ${name}. Only you see this picture.`);
  } else {
    let works = false;
    show('t-meter', true); testSays('Speak now. The bar moves when your microphone works.');
    end = meter(stream, $('t-level'), () => { if (!works) { works = true; testSays(`Your microphone works: ${name}. Nobody hears this test.`); } });
    timers.push(setTimeout(() => { if (!works) testSays(`No sound comes from ${name}. Check its mute switch, or choose another microphone under "Devices".`); }, 7000));
  }
  tests[kind] = () => { timers.forEach(clearTimeout); end(); stopStream(stream); $('t-video').srcObject = null; };
  $(button).textContent = `Stop ${what}`; $(button).setAttribute('aria-pressed', true);
  $('tests').scrollIntoView({ block: 'end' });
}
for (const kind of Object.keys(TEST)) $(TEST[kind].button).addEventListener('click', act(() => (tests[kind] ? stopTests() : startTest(kind))));
$('t-speaker').addEventListener('click', () => { stopTests(); ring(); testSays('You should hear two tones. If not, choose another speaker under "Devices".'); });
$('dev-dialog').addEventListener('close', () => { if (!isHost) stopTests(); });

async function useDevice(kind, id) {
  if (tests[kind]) await startTest(kind);
  if (room && isHost && kind === 'videoinput') return; // the host's camera is only tested, never sent
  if (room) {
    try { await room.switchActiveDevice(kind, id || 'default'); }
    catch (e) { if (kind === 'audiooutput') toast('That speaker could not be used. Choose another one.'); else await problem(e, KINDS[kind]); }
  } else if (kind === 'audioinput') await startMicPreview();
  else if (kind === 'videoinput') await startCamPreview();
}
document.querySelectorAll('select[data-kind]').forEach((s) => s.addEventListener('change', async () => {
  chosen[s.dataset.kind] = s.value; store.set(s.dataset.kind, s.value);
  await refreshDevices(); await useDevice(s.dataset.kind, s.value);
}));
let changeTimer = 0;
navigator.mediaDevices.addEventListener('devicechange', () => {
  clearTimeout(changeTimer); // one plug-in fires several events
  changeTimer = setTimeout(async () => {
    const before = Object.fromEntries(Object.keys(KINDS).map((k) => [k, { id: pick(k), all: list.filter((d) => d.kind === k).map((d) => d.label).join() }]));
    await refreshDevices();
    for (const kind of Object.keys(KINDS)) {
      const items = list.filter((d) => d.kind === kind);
      if (items.map((d) => d.label).join() === before[kind].all) continue;
      if (!items.length) { toast(`The ${KINDS[kind]} was disconnected and no other one was found.`, 12000); continue; }
      const cameraIdle = kind === 'videoinput' && !(room ? room.localParticipant.isCameraEnabled : $('use-cam').checked);
      if (cameraIdle) continue;
      await useDevice(kind, pick(kind));
      const now = items.find((d) => d.deviceId === pick(kind)) || items[0];
      toast(`Now using ${now.label || KINDS[kind]}`);
    }
  }, 700);
});
$('use-cam').addEventListener('change', startCamPreview);
const ring = (notes) => chime(pick('audiooutput') === 'default' ? '' : pick('audiooutput'), notes);
$('test-speaker').addEventListener('click', () => ring());

// ---- lobby ----------------------------------------------------------------
function lobby(part) {
  for (const id of ['host-form', 'join-form', 'waiting', 'over']) show(id, id === part);
  if (part !== homeForm()) formProblem('');
  show('lobby', true); show('room', false);
}
const formOf = () => $(isHost ? 'host-form' : 'join-form').elements;
const homeForm = () => (isHost ? 'host-form' : 'join-form');
async function finish(text) {
  clearInterval(timer); timer = 0;
  await stopRecording();
  await stopShare().catch(() => {});
  shareNote = ''; repairs = 0; Object.assign(look, { share: 'off', sees: '', frames: -1, tries: 0, next: 0 });
  if (NEW_APP) windows('show');
  lastChat = 0; hands.clear(); photos.clear(); $('messages').replaceChildren(); $('chat-text').value = '';
  mine = { camera: true, ask: null, wanted: false, stopped: false, hand: false };
  const r = room; room = null; people.clear(); known.clear();
  await r?.disconnect();
  if (document.fullscreenElement) document.exitFullscreen();
  stopTests(); classAt = null; drawTimes(); unread = 0;
  $('dev-dialog').close(); $('cam-dialog').close(); $('audio').replaceChildren(); $('people').replaceChildren(); $('req-list').replaceChildren();
  $('screen').srcObject = null; document.title = 'ApnaDesk Live Class';
  $('over-text').textContent = text; lobby('over');
}
$('again').addEventListener('click', async () => { lobby(homeForm()); await startMicPreview(); await startCamPreview(); });

// Runs a form. The button shows that it is working, and a failure stays on the screen.
const submit = (id, word, fn) => $(id).addEventListener('submit', async (ev) => {
  ev.preventDefault();
  const b = $(id).querySelector('button'), text = b.textContent;
  formProblem('');
  if (!$(id).elements.name.value.trim()) { formProblem('Enter your name first.'); $(id).elements.name.focus(); return; }
  b.disabled = true; b.textContent = word;
  try { await fn($(id).elements); }
  catch (e) {
    for (const [k, v] of steps) if (v.state !== 'ok') step(k, 'bad'); // the reason is shown once, below the button
    formProblem(`${e.message} Press "${text}" to try again.`);
    failed(id, e);
    if (e.status === 401) $('form-msg').textContent = e.message;
  } finally { b.disabled = false; b.textContent = text; }
});
async function beginClass(r) {
  $('title').textContent = r.title;
  step('media', 'doing');
  for (let n = 1; ; n++) {
    try { await enter(r); break; } catch (e) {
      if (!e.media || n === 3) throw e.media ? new Error('The class was found, but sound and screen could not connect in three tries. Try another network, for example a phone hotspot.') : e;
      step('media', 'doing', `Trying again in another way (${n + 1} of 3)…`);
      r = { ...r, ...await call('token') };
    }
  }
  poll();
}
submit('host-form', 'Starting…', async (f) => {
  store.set('name', f.name.value);
  await checkService();
  step('created', 'doing'); steps.delete('media');
  const r = await call('host/start', { name: f.name.value, title: f.title.value });
  step('created', 'ok');
  await beginClass(r);
});
submit('join-form', 'Asking…', async (f) => {
  if (!f.host.value.trim()) throw new Error("Enter the host's ApnaDesk ID.");
  store.set('name', f.name.value); store.set('host', f.host.value);
  const r = await call('student/join', { host: f.host.value, name: f.name.value, photo: photo() });
  $('title').textContent = r.title;
  $('wait-text').textContent = `${r.hostName} has been asked to let you in. Keep this window open.`;
  lobby('waiting'); poll();
});
$('cancel-wait').addEventListener('click', act(async () => { clearInterval(timer); timer = 0; await call('student/leave'); lobby(homeForm()); }));

// The connection was away so long that the server gave up the place. The host already let
// this student in, so the server opens the door again without a new question.
let rejoining = false;
async function comeBack() {
  rejoining = true;
  const r = room; room = null;
  await r?.disconnect().catch(() => {});
  $('audio').replaceChildren(); $('people').replaceChildren(); $('screen').srcObject = null;
  mine = { ...mine, camera: true, ask: null, stopped: false };
  $('wait-text').textContent = 'The connection was lost for a while. Joining again…';
  lobby('waiting');
  const f = $('join-form').elements;
  await call('student/join', { host: f.host.value, name: f.name.value, photo: photo() });
}

function poll() {
  clearInterval(timer);
  let misses = 0, again = false;
  const tick = async () => {
    if (busy) { again = true; return; }
    busy = true; again = false;
    const at = changes;
    try {
      const s = await call('state', { chat: lastChat, ...(isHost ? { share: shareState() } : { sees: look.sees }) }); if (misses) { misses = 0; step('server', 'ok'); }
      if (!timer || at !== changes) return; // answer from before the last Allow or Reject
      if (s.clock >= 0) setClock(s.clock);
      if (s.status === 'hosting') renderHost(s);
      else if (s.status === 'allowed') { drawChat(s); await obey(s); if (!room) { $('wait-text').textContent = 'You are in. Connecting sound and screen…'; const t = await call('token'); $('title').textContent = t.title; hostPid = t.hostPid; step('media', 'doing'); await enter(t); rejoining = false; } }
      else if (s.status === 'ended') await finish(s.reason);
      else if (s.status === 'rejected') await finish('The host did not let you in.');
      else if (s.status === 'removed') await finish('The host removed you from the class.');
      else if (s.status === 'replaced') await finish('You joined this class from another window.');
      else if (!isHost && (s.status === 'lost' || s.status === 'none')) await comeBack();
      else if (s.status === 'none') await finish('The class server was restarted or this PC was away too long. Please start the class again.');
      else if (s.status !== 'waiting') await finish('You left the class.');
      else rejoining = false;
    } catch (e) {
      if (e.status === 401 || e.status === 410) await finish(e.message);
      else if (rejoining && e.status) { rejoining = false; await finish(e.message); }
      else if (e.media) { step('media', 'bad'); $('wait-text').textContent = `${e.message} Trying again in another way…`; }
      else if (++misses >= 3) { if (misses % 5 === 3) toast(`${e.message} Trying again…`, 12000); step('server', 'bad', room ? '' : e.message); }
    } finally { busy = false; }
    if (again && timer) tick();
  };
  timer = setInterval(tick, 2000); pollNow = tick; tick();
}

// ---- room -----------------------------------------------------------------
// `media.username` opens the relay on the class server's own port. The browser uses
// it only when LiveKit's faster ports are blocked on the way.
let mediaFails = 0;
async function enter({ token, media }) {
  stopPreview();
  const r = new LK.Room({
    adaptiveStream: true, dynacast: true,
    audioCaptureDefaults: { ...want('audioinput'), echoCancellation: true, noiseSuppression: true, autoGainControl: true },
    audioOutput: { deviceId: pick('audiooutput') },
    videoCaptureDefaults: { ...want('videoinput'), resolution: { width: 320, height: 180, frameRate: 12 } },
    publishDefaults: { simulcast: false, videoEncoding: { maxBitrate: 150000, maxFramerate: 12 } },
  });
  r.on(RoomEvent.TrackPublished, (pub, p) => wantTrack(pub, p))
    .on(RoomEvent.TrackSubscribed, attach)
    .on(RoomEvent.TrackUnpublished, () => setTimeout(render))
    .on(RoomEvent.TrackUnsubscribed, (t) => { t.detach().forEach((n) => n.id !== 'screen' && n.remove()); render(); })
    .on(RoomEvent.ParticipantConnected, () => { limitMyCamera(); render(); })
    .on(RoomEvent.ParticipantDisconnected, () => { limitMyCamera(); render(); })
    .on(RoomEvent.TrackMuted, (pub, p) => { if (p === r.localParticipant && pub.source === Track.Source.Microphone) controls(); render(); })
    .on(RoomEvent.TrackUnmuted, render)
    .on(RoomEvent.LocalTrackPublished, (pub) => { if (pub.source === Track.Source.ScreenShare) clearDesktop(true); limitMyCamera(); controls(); render(); })
    .on(RoomEvent.LocalTrackUnpublished, (pub) => { if (pub.source === Track.Source.ScreenShare && !original) clearDesktop(false); controls(); render(); })
    .on(RoomEvent.ActiveSpeakersChanged, render)
    .on(RoomEvent.Reconnecting, () => toast('The sound and screen stopped for a moment. Reconnecting…', 15000))
    .on(RoomEvent.Reconnected, () => { calm(); toast('Connected again'); })
    .on(RoomEvent.AudioPlaybackStatusChanged, () => { if (!r.canPlaybackAudio) toast('Click anywhere to turn on the sound.'); })
    .on(RoomEvent.Disconnected, () => { if (room === r && !closing) rejoin(); });
  const slow = setTimeout(() => step('media', 'doing', 'This is taking longer than usual…'), 6000);
  try {
    await r.connect(location.origin.replace('http', 'ws'), token, { autoSubscribe: false, peerConnectionTimeout: 20000,
      rtcConfig: { iceServers: [{ urls: `turn:127.0.0.1:${location.port}?transport=tcp`, ...media }], ...((window.forceRelay || mediaFails % 2 === 1) && { iceTransportPolicy: 'relay' }) } });
    mediaFails = 0;
  } catch (e) {
    mediaFails++; // every second try goes only through the class server's own port
    failed('media', e);
    step('media', 'bad');
    r.disconnect().catch(() => {});
    if (!room) startMicPreview();
    throw Object.assign(new Error('The class was found, but sound and screen are not connected yet.'), { media: true });
  } finally { clearTimeout(slow); }
  step('media', 'ok');
  room = r; calm();
  for (const p of r.remoteParticipants.values()) for (const pub of p.trackPublications.values()) wantTrack(pub, p);
  show('lobby', false); show('room', true); show('share', isHost); show('mute-all', isHost); show('requests', false);
  show('cam', !isHost); show('hand', !isHost); show('record', isHost); show('chat-toggle', !isHost);
  if (isHost) { $('use-cam').checked = false; show('cam-row', false); show('preview', false); } else layChat();
  windows('hide-app'); // the other ApnaDesk windows
  $('leave').textContent = isHost ? 'End class' : 'Leave';
  render(); controls();
  await r.startAudio().catch(() => {});
  await turnOn('Microphone', true);
  // After a lost connection the host does not have to share again.
  if (isHost && original) await publishScreen().catch((e) => failed('share', e)); // guardShare() tries again
  if (!isHost && $('use-cam').checked && mine.camera) { mine.wanted = true; await turnOn('Camera', true); }
}
async function rejoin() {
  if (!original) clearDesktop(false);
  toast('Connection lost. Trying again…', 15000);
  const lost = room;
  for (let i = 0; i < 20 && room === lost && timer; i++) {
    await new Promise((f) => setTimeout(f, 3000));
    if (room !== lost || !timer) return;
    try { const t = await call('token'); $('audio').replaceChildren(); $('people').replaceChildren(); await enter(t); toast('Connected again'); return; }
    catch (e) { if (e.status === 410 || e.status === 403 || e.status === 401) return; }
  }
  if (room === lost) finish('The connection was lost.');
}
// Data saving: every student gets the host's screen and all voices. Student cameras go to
// the host only, and the host sends no camera at all.
function wantTrack(pub) {
  pub.setSubscribed(pub.source !== Track.Source.Camera || isHost);
}
function limitMyCamera() {
  if (!room || isHost) return;
  const mic = room.localParticipant.getTrackPublication(Track.Source.Microphone)?.trackSid;
  room.localParticipant.setTrackSubscriptionPermissions(false, [
    { participantIdentity: hostPid, allowAll: true },
    ...[...room.remoteParticipants.values()].filter((p) => p.identity !== hostPid)
      .map((p) => ({ participantIdentity: p.identity, allowAll: false, allowedTrackSids: mic ? [mic] : [] })),
  ]);
}
function attach(track, pub, p) {
  if (track.kind === Track.Kind.Audio) $('audio').append(track.attach());
  else if (pub.source === Track.Source.ScreenShare) track.attach($('screen'));
  render();
}
async function turnOn(what, on) {
  const lp = room.localParticipant;
  try { await lp[`set${what}Enabled`](on); fine(what.toLowerCase()); if (on) await refreshDevices(); }
  catch (e) { await problem(e, what.toLowerCase()); }
  controls();
}
function controls() {
  if (!room) return;
  const lp = room.localParticipant;
  const set = (id, on, a, b) => { $(id).textContent = on ? a : b; $(id).setAttribute('aria-pressed', on); };
  set('mic', lp.isMicrophoneEnabled, 'Mute mic', 'Unmute mic');
  set('cam', lp.isCameraEnabled, 'Camera off', mine.camera ? 'Camera on' : 'Camera stopped by host');
  $('cam').disabled = !mine.camera;
  set('hand', mine.hand, 'Lower hand', 'Raise hand');
  set('record', !!recorder, 'Stop recording', 'Record');
  set('share', !!original, 'Stop sharing', 'Share screen');
}
$('mic').addEventListener('click', act(() => turnOn('Microphone', !room.localParticipant.isMicrophoneEnabled)));
$('cam').addEventListener('click', async () => { mine.wanted = !room.localParticipant.isCameraEnabled; await turnOn('Camera', mine.wanted); });
$('cam-yes').addEventListener('click', async () => { $('cam-dialog').close(); mine.wanted = true; await turnOn('Camera', true); });
$('cam-dialog').addEventListener('cancel', () => call('student/no-camera').catch(() => {}));
$('cam-no').addEventListener('click', act(async () => { $('cam-dialog').close(); await call('student/no-camera'); }));
$('hand').addEventListener('click', act(async () => { await call('student/hand', { up: !mine.hand }); mine.hand = !mine.hand; controls(); }));
$('record').addEventListener('click', act(() => (recorder ? stopRecording() : startRecording())));
$('chat-form').addEventListener('submit', act(async () => {
  const text = $('chat-text').value.trim();
  if (!text) return;
  await call('chat', { text });
  $('chat-text').value = '';
  await pollNow();
  $('chat-text').focus();
}));

// The host decides about cameras; the server enforces it. A camera that the student
// never turned on starts only after the student says yes.
async function obey(s) {
  if (s.share === 'off' && look.share !== 'off') look.offAt = performance.now();
  look.share = s.share; look.others = s.others;
  show('rec-note', s.recording);
  mine.hand = s.hand;
  if (mine.camera && !s.camera) {
    mine.camera = false; mine.stopped = mine.wanted; mine.wanted = false;
    $('cam-dialog').close();
    if (room) await turnOn('Camera', false);
    toast('The host turned off your camera.');
  } else if (s.camera) mine.camera = true;
  const asked = mine.ask !== null && s.ask > mine.ask;
  mine.ask = s.ask;
  if (asked && s.camera && room && !room.localParticipant.isCameraEnabled) {
    if (mine.stopped) { mine.stopped = false; mine.wanted = true; await turnOn('Camera', true); toast('The host turned your camera on again.'); }
    else if (!$('cam-dialog').open) { $('cam-dialog').showModal(); knock(); }
  }
  controls();
}

// ---- chat -------------------------------------------------------------------
function drawChat(s) {
  const box = $('messages'), fresh = (s.chat || []).filter((m) => m.n > lastChat);
  if (!fresh.length) return;
  const atEnd = box.scrollHeight - box.scrollTop - box.clientHeight < 40;
  for (const m of fresh) {
    const own = m.from === s.me;
    box.append(el('li', { className: own ? 'mine' : m.host ? 'host' : '' }, el('b', { textContent: own ? 'You' : m.host ? `${m.name} (host)` : m.name }), m.text));
  }
  while (box.children.length > 300) box.firstChild.remove();
  lastChat = fresh.at(-1).n;
  if (atEnd || fresh.some((m) => m.from === s.me)) box.scrollTop = box.scrollHeight;
  const others = fresh.filter((m) => m.from !== s.me), m = others.at(-1);
  if (!m) return;
  knock();
  if (isHost || !room || !(chatHidden || document.hidden)) return;
  if (chatHidden) { unread += others.length; layChat(); }
  ring([880]);
  toast(`${m.name}${m.host ? ' (host)' : ''}: ${m.text.length > 140 ? `${m.text.slice(0, 140)}…` : m.text}`, 8000);
}
// Student: the chat is a side panel, or hidden, and then the shared screen fills the window.
let chatHidden = store.get('chat') === 'hidden', unread = 0;
function layChat() {
  if (isHost) return;
  if (!chatHidden) unread = 0;
  $('room').classList.toggle('wide', chatHidden);
  $('chat-toggle').textContent = chatHidden ? (unread ? `Show chat (${unread} new)` : 'Show chat') : 'Hide chat';
  $('chat-toggle').classList.toggle('news', unread > 0);
  $('chat-toggle').setAttribute('aria-expanded', !chatHidden);
}
$('chat-toggle').addEventListener('click', () => {
  chatHidden = !chatHidden; store.set('chat', chatHidden ? 'hidden' : '');
  layChat();
  if (!chatHidden) { $('messages').scrollTop = $('messages').scrollHeight; $('chat-text').focus(); }
});

// ---- times ------------------------------------------------------------------
// The class time comes from the server, so everybody sees the same one.
let classAt = null;
function setClock(ms) {
  const at = performance.now() - ms;
  if (classAt === null || Math.abs(at - classAt) > 1500) classAt = at;
  drawTimes();
}
const asTime = (ms) => { const t = Math.max(0, Math.floor(ms / 1000)), two = (n) => String(n).padStart(2, '0'); return `${Math.floor(t / 3600)}:${two(Math.floor(t / 60) % 60)}:${two(t % 60)}`; };
function drawTimes() {
  const t = performance.now();
  $('class-time').textContent = classAt === null ? '' : `Class time ${asTime(t - classAt)}`;
  $('rec-time').textContent = recorder ? `Recording ${asTime(t - recorder.begin)}` : ''; show('rec-time', !!recorder);
}
setInterval(drawTimes, 500);

// ---- class recording (host) ---------------------------------------------------
// Picture: the shared screen. Sound: only the host's microphone. Students are never
// in it. The app on this PC writes the file while the class runs.
let recorder = null;
async function startRecording() {
  if (!CTL || !NEW_APP) throw new Error('Recording needs ApnaDesk 0.1.8 or newer on this PC.');
  if (!window.MediaStreamTrackGenerator || !window.MediaStreamTrackProcessor) throw new Error('This browser cannot record the class. Update Microsoft Edge.');
  // The size stays the same for the whole file: the shared monitor, or this PC's main one.
  const shared = original?.getVideoTracks()[0]?.getSettings();
  let [W, H] = shared?.displaySurface === 'monitor' ? [shared.width, shared.height] : [screen.width * devicePixelRatio, screen.height * devicePixelRatio];
  const fit = Math.min(1, 2560 / Math.max(W, H));
  [W, H] = [W, H].map((n) => Math.max(2, Math.round((n * fit) / 2) * 2));
  const canvas = new OffscreenCanvas(W, H), g = canvas.getContext('2d', { alpha: false });
  g.imageSmoothingQuality = 'high';
  const picture = new MediaStreamTrackGenerator({ kind: 'video' }), out = picture.writable.getWriter();
  const sound = new AudioContext({ sampleRate: 48000 }), mix = sound.createMediaStreamDestination();
  const begin = performance.now();
  let last = 0, still = null, source = null, unfollow = null, clean = null, queue = Promise.resolve(), ended = false;
  const put = (frame) => { // keeps the frame, to repeat it while nothing moves
    if (frame !== still) { still?.close(); still = frame; }
    last = performance.now();
    const f = new VideoFrame(still, { timestamp: Math.round((last - begin) * 1000) });
    out.write(f).catch(() => f.close());
  };
  const drawn = () => new VideoFrame(canvas, { timestamp: 0 });
  const card = () => {
    g.fillStyle = '#0d151c'; g.fillRect(0, 0, W, H);
    g.fillStyle = '#dbe4ea'; g.textAlign = 'center'; g.font = `600 ${H / 18}px "Segoe UI",sans-serif`; g.fillText($('title').textContent, W / 2, H / 2, W * 0.9);
    g.font = `${H / 30}px "Segoe UI",sans-serif`; g.fillText('The screen is not shared right now', W / 2, H / 2 + H / 16);
    put(drawn());
  };
  function follow(track) { // returns what ends it
    const mine = cleaner(isMonitor(track));
    clean = mine;
    const end = watchScreen(track, { width: { max: W }, height: { max: H } }, async (value) => {
      const f = await mine.pass(value);
      if (f) await fitted(f);
    });
    return () => { end(); mine.close(); if (clean === mine) clean = null; };
  }
  async function fitted(f) {
    if (ended) { f.close(); return; }
    const { displayWidth: fw, displayHeight: fh } = f;
    if (fw === W && fh === H) { put(f); return; } // untouched, the usual case
    if (planar(f) && fw <= W && fh <= H) { // a shared window: in the middle, in its own size
      const p = await bytesOf(f), all = blank(p, W, H); f.close();
      paste(all, p, 0, 0, fw, fh, Math.round((W - fw) / 4) * 2, Math.round((H - fh) / 4) * 2);
      if (!ended) put(fromBytes(all, 0));
      return;
    }
    const k = Math.min(1, W / fw, H / fh), w = Math.round(fw * k), h = Math.round(fh * k);
    g.fillStyle = '#000'; g.fillRect(0, 0, W, H); g.drawImage(f, Math.floor((W - w) / 2), Math.floor((H - h) / 2), w, h);
    f.close(); put(drawn());
  }
  // The host's voice comes straight from the microphone of this PC, not from the class
  // connection. So it goes on while the internet is away. "Mute mic" silences it here too.
  const gate = sound.createGain(); gate.gain.value = 0; gate.connect(mix);
  let voice = null, voiceNode = null, voiceOf = '', opening = false, retryAt = 0, micOn = !!room?.localParticipant.isMicrophoneEnabled;
  async function listen(which) {
    opening = true;
    try {
      const s = await navigator.mediaDevices.getUserMedia({ audio: { ...want('audioinput'), echoCancellation: true, noiseSuppression: true, autoGainControl: true } });
      if (ended) { stopStream(s); return; }
      voiceNode?.disconnect(); stopStream(voice);
      voice = s; voiceOf = which; voiceNode = sound.createMediaStreamSource(s); voiceNode.connect(gate);
    } catch (e) { retryAt = performance.now() + 5000; if (voiceOf !== 'failed') failed('recording microphone', e); voiceOf = 'failed'; } finally { opening = false; }
  }
  const check = () => {
    const lp = room?.localParticipant;
    const s = original?.getVideoTracks()[0];
    const screen = s?.readyState === 'live' ? s : null;
    if (screen !== source) { source = screen; unfollow?.(); unfollow = null; if (screen) unfollow = follow(screen); else card(); }
    if (room?.state === 'connected' && lp.getTrackPublication(Track.Source.Microphone)) micOn = lp.isMicrophoneEnabled; // else as it was before the connection was lost
    if (gate.gain.value !== +micOn) gate.gain.value = +micOn;
    const which = `${pick('audioinput')} ${list.find((d) => d.kind === 'audioinput' && d.deviceId === pick('audioinput'))?.label || ''}`;
    if (micOn && !opening && performance.now() > retryAt && (which !== voiceOf || voice?.getTracks()[0].readyState !== 'live')) listen(which);
    clean?.late().then((f) => f && fitted(f)).catch((e) => console.warn(e));
    if (still && performance.now() - last > 900) put(still); // a still screen sends no frames
  };
  await app('rec-start');
  const rec = new MediaRecorder(new MediaStream([picture, mix.stream.getAudioTracks()[0]]),
    { mimeType: 'video/webm;codecs=vp8,opus', videoBitsPerSecond: Math.min(20e6, Math.max(8e6, W * H * 6)), audioBitsPerSecond: 128000, videoKeyFrameIntervalDuration: 5000 });
  const tidy = () => { ended = true; clearInterval(beat); stopStream(voice); unfollow?.(); unfollow = null; out.close().catch(() => {}); picture.stop(); still?.close(); still = null; sound.close(); };
  rec.ondataavailable = ({ data }) => {
    if (data.size) queue = queue.then(() => app('rec-data', data.slice())).catch((e) => { // a Blob without a type needs no extra question from the browser
      if (ended) return;
      failed('recording', e); toast(`The recording stopped: ${e.message}`, 15000); stopRecording();
    });
  };
  rec.onerror = (e) => { failed('recording', e.error || e); stopRecording(); };
  card(); check();
  const beat = setInterval(check, 300);
  recorder = { begin: performance.now(), async stop() {
    if (rec.state !== 'inactive') { const over = new Promise((f) => { rec.onstop = f; }); rec.stop(); await over; }
    tidy(); await queue;
    return app('rec-stop');
  } };
  rec.start(2000);
  controls();
  call('host/recording', { on: true }).catch(() => {});
  toast('Recording the shared screen and your voice. Students are not recorded.');
}
async function stopRecording() {
  const r = recorder;
  if (!r) return;
  recorder = null; controls();
  call('host/recording', { on: false }).catch(() => {});
  toast('Saving the recording…', 120000);
  try { const name = await r.stop(); if (name) toast(/[\\/]/.test(name) ? `Windows refused the Videos folder. Recording saved here: ${name}` : `Recording saved in Videos\\ApnaDesk: ${name}`, 20000); }
  catch (e) { failed('recording', e); toast(`The recording could not be finished: ${e.message}`, 15000); }
}
// The screen is captured once in full quality. Students get a small copy, which saves data
// for everyone; the recording on this PC uses the original.
let original = null; // MediaStream
async function shareScreen() {
  told = false;
  original = await navigator.mediaDevices.getDisplayMedia({ video: { frameRate: { ideal: 30, max: 30 } }, audio: true, selfBrowserSurface: 'exclude' });
  const picture = original.getVideoTracks()[0];
  picture.contentHint = 'detail';
  // The browser's own "Stop sharing", a closed window, or a screen that was unplugged.
  // Only a click can start a new share, so the host must know at once.
  picture.addEventListener('ended', () => {
    shareNote = 'Screen sharing has stopped. Students do not see your screen now. Press "Share screen" to share again.';
    report('share', 'the browser ended the screen capture');
    windows('flash');
    stopShare().catch((e) => failed('share', e));
  });
  // Out of the way before the first picture goes out, not after it.
  if (isMonitor(picture) && CTL) { clearDesktop(true); for (let n = 0; n < 15 && !document.hidden; n++) await sleep(100); }
  if (!original) return;
  pollNow(); // students hear about it at once
  await publishScreen();
  pollNow();
}
const isMonitor = (track) => track?.getSettings().displaySurface === 'monitor';

// ---- the class window in the shared picture ------------------------------------------
// Names, IDs, photos and cameras of the students are only for the host. When the host opens
// this window while the whole screen is shared, students and the recording keep the picture
// that was there before, in the place of this window.
let shownAt = -1e9, hiddenAt = -1e9, inPicture = false, told = false, inFront = document.hasFocus();
window.addEventListener('focus', () => { inFront = true; shownAt = performance.now(); });
document.addEventListener('visibilitychange', () => { if (document.hidden) hiddenAt = performance.now(); else shownAt = performance.now(); });
const MOVING = 450; // Windows fades a window in and out for about a quarter of a second
const probe = new OffscreenCanvas(6, 1).getContext('2d', { willReadFrequently: true });
// null: not in this picture. 'wait': it is just opening or closing. Else the place to cover.
function classWindowIn(f) {
  const t = performance.now();
  if (t - hiddenAt < MOVING) return 'wait';
  if (document.hidden) { inPicture = false; return null; }
  if (t - shownAt < MOVING) return 'wait';
  // The first monitor starts at 0. There, a value above 0 is only the taskbar.
  const from = (at, all, free) => (Math.abs(at || 0) <= all - free ? 0 : at);
  const k = f.displayWidth / screen.width, x = screenX - from(screen.availLeft, screen.width, screen.availWidth), y = screenY - from(screen.availTop, screen.height, screen.availHeight);
  // The dark edge of this page, left and right. So a window that is behind another one, or on
  // another monitor, is not covered.
  [[10, 0.4], [10, 0.6], [10, 0.8], [outerWidth - 10, 0.4], [outerWidth - 10, 0.6], [outerWidth - 10, 0.8]]
    .forEach(([px, part], n) => probe.drawImage(f, (x + px) * k, (y + outerHeight * part) * k, 1, 1, n, 0, 1, 1));
  const c = probe.getImageData(0, 0, 6, 1).data;
  let same = 0;
  for (let n = 0; n < 24; n += 4) if (Math.abs(c[n] - 15) < 12 && Math.abs(c[n + 1] - 26) < 12 && Math.abs(c[n + 2] - 48) < 14) same++;
  inPicture = same >= 4 || (!screen.isExtended && inFront);
  if (!inPicture) return null;
  const m = 14, even = (n, max) => Math.round(Math.min(max, Math.max(0, n * k)) / 2) * 2;
  const left = even(x - m, f.displayWidth), top = even(y - m, f.displayHeight);
  return { left, top, width: even(x + outerWidth + m, f.displayWidth) - left, height: even(y + outerHeight + m, f.displayHeight) - top };
}
// A picture of the screen as bytes, in the format that Windows gave (I420 or NV12). Going
// through a canvas would change the colours a little.
const PLANES = { I420: [[1, 1], [2, 2], [2, 2]], NV12: [[1, 1], [1, 2]] }; // bytes per line and lines, as parts of width and height
const planar = (f) => f.format in PLANES && f.visibleRect.width % 2 === 0 && f.visibleRect.height % 2 === 0;
async function bytesOf(f) {
  const data = new Uint8Array(f.allocationSize()), { width: w, height: h } = f.visibleRect, { format, colorSpace } = f;
  return { data, layout: await f.copyTo(data), w, h, format, colorSpace };
}
const fromBytes = (p, timestamp) => new VideoFrame(p.data, { format: p.format, codedWidth: p.w, codedHeight: p.h, layout: p.layout, colorSpace: p.colorSpace, timestamp });
// Copies a part of `from` to another place in `to`. All numbers are even.
function paste(to, from, x, y, w, h, toX = x, toY = y) {
  PLANES[to.format].forEach(([a, b], n) => {
    const A = from.layout[n], B = to.layout[n];
    for (let line = 0; line < h / b; line++) {
      const at = A.offset + (y / b + line) * A.stride + x / a;
      to.data.set(from.data.subarray(at, at + w / a), B.offset + (toY / b + line) * B.stride + toX / a);
    }
  });
}
function blank(like, w, h) {
  let size = 0;
  const layout = PLANES[like.format].map(([a, b]) => { const one = { offset: size, stride: w / a }; size += (w / a) * (h / b); return one; });
  const data = new Uint8Array(size).fill(128); data.fill(16, 0, w * h);
  return { ...like, data, layout, w, h };
}
// Reads a shared screen picture by picture, one after the other, also while this window is
// minimised. Returns what ends it. A video element holds only one picture at a time. Two
// MediaStreamTrackProcessors held so many that the browser stopped capturing. One of them is
// the second way here, if the element gives nothing although the screen does.
function watchScreen(track, limit, take, pause = () => 20, second = true) {
  const copy = track.clone(), v = el('video', { muted: true, autoplay: true, playsInline: true, srcObject: new MediaStream([copy]) });
  copy.applyConstraints(limit).catch((e) => console.warn(e));
  v.play().catch(() => {});
  let count = -1, last = 0, busy = false, over = false, reader = null, seenAt = performance.now(), came = 0;
  const offer = async (f) => {
    busy = true; last = performance.now();
    try { await take(f); } catch (e) { f.close(); console.warn(e); } finally { busy = false; } // the size can change just now
  };
  const t = setInterval(() => {
    const n = v.getVideoPlaybackQuality().totalVideoFrames, now = performance.now();
    if (n !== count && v.readyState >= 2) {
      if (busy || now - last < pause()) return;
      count = n; seenAt = now; came = copy.stats?.deliveredFrames || 0;
      offer(new VideoFrame(v));
    } else if (second && now - seenAt > 4000 && (copy.stats?.deliveredFrames || 0) - came > 40) { clearInterval(t); other(); }
  }, 12);
  async function other() {
    report('capture', 'the video element stood still');
    v.srcObject = null;
    reader = new MediaStreamTrackProcessor({ track: copy, maxBufferSize: 1 }).readable.getReader();
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      if (over || performance.now() - last < pause()) value.close(); else await offer(value);
    }
  }
  return () => { over = true; clearInterval(t); reader?.cancel().catch(() => {}); copy.stop(); v.srcObject = null; };
}
// Takes every picture over and gives back the one to show, or null: keep the last one.
// It keeps copies only: the browser has few pictures of the screen, and stops when they are held.
function cleaner(monitor) {
  let good = null, older = null, at = 0, held = null, c = null, over = false;
  const canvas = (f) => { const g = new OffscreenCanvas(f.displayWidth, f.displayHeight).getContext('2d', { alpha: false }); g.drawImage(f, 0, 0); return g; };
  const pass = async (f) => {
    const where = monitor && isHost ? classWindowIn(f) : null, t = performance.now();
    held?.close(); held = null;
    if (!where) {
      if (monitor && isHost && t - at > 300) { const copy = planar(f) ? await bytesOf(f) : canvas(f); older = good; good = copy; at = t; }
      return f;
    }
    // The newest copy may already show the window opening. Use the one before.
    if (good) { older ||= good; good = null; at = 0; }
    if (over) { f.close(); return null; }
    if (where === 'wait') { held = f; return null; }
    if (!told && !screen.isExtended) { told = true; toast('Students and the recording do not show this window. While you share, it closes when you click somewhere else.', 9000); }
    const { displayWidth: w, displayHeight: h, timestamp } = f, { left, top, width, height } = where, some = width > 0 && height > 0;
    if (planar(f)) {
      const p = await bytesOf(f); f.close();
      if (some) paste(p, older?.w === p.w && older.h === p.h && older.format === p.format ? older : blank(p, p.w, p.h), left, top, width, height);
      return fromBytes(p, timestamp);
    }
    c = canvas(f); f.close();
    if (some && older?.canvas?.width === w && older.canvas.height === h) c.drawImage(older.canvas, left, top, width, height, left, top, width, height);
    else if (some) { c.fillStyle = '#0b1324'; c.fillRect(left, top, width, height); }
    return new VideoFrame(c.canvas, { timestamp });
  };
  return {
    pass,
    async late() { const f = held; if (!f || Math.max(shownAt, hiddenAt) + MOVING > performance.now()) return null; held = null; return pass(f); }, // a still screen sends no newer one
    close() { over = true; held?.close(); held = good = older = null; },
  };
}
// Behind another window it would be half covered and half not. So it goes back to the taskbar.
window.addEventListener('blur', () => { inFront = false; const was = inPicture || performance.now() - shownAt < MOVING; setTimeout(() => {
  if (original && isMonitor(original.getVideoTracks()[0]) && was && !document.hidden && !inFront) windows(HIDES_CLASS ? 'hide-class' : 'hide');
}, 700); });
// What students get: the plain copy of the screen while this window is minimised, and the
// covered one while it is open. Only the sending side changes, so nothing stops.
let shield = null;
const FOR_STUDENTS = { width: { max: 1280 }, height: { max: 720 }, frameRate: { max: 15 } };
function startShield(from) {
  const track = new MediaStreamTrackGenerator({ kind: 'video' }), out = track.writable.getWriter(), clean = cleaner(true);
  track.contentHint = 'detail';
  let still = null, last = 0, over = false;
  const send = () => {
    last = performance.now();
    const one = new VideoFrame(still, { timestamp: Math.round(last * 1000) });
    out.write(one).catch(() => one.close());
  };
  const put = (f) => { if (over) { f.close(); return; } still?.close(); still = f; send(); };
  // Minimised: a few pictures a second are enough, to know what was there before.
  const end = watchScreen(from, FOR_STUDENTS, async (value) => { const f = await clean.pass(value); if (f) put(f); }, () => (document.hidden ? 250 : 60), false); // the recording comes first
  const beat = setInterval(async () => { const f = await clean.late(); if (f) put(f); else if (still && performance.now() - last > 900) send(); }, 300);
  return { from, track, close() { over = true; clearInterval(beat); end(); clean.close(); still?.close(); still = null; track.stop(); } };
}
function guardWindow() {
  const from = isHost && original?.getVideoTracks()[0];
  const on = from && from.readyState === 'live' && isMonitor(from) && !!window.MediaStreamTrackGenerator && !!window.MediaStreamTrackProcessor;
  if (shield && shield.from !== (on ? from : null)) { shield.close(); shield = null; }
  if (!on) return;
  shield ||= startShield(from);
  const sent = room?.localParticipant.getTrackPublication(Track.Source.ScreenShare)?.track, sender = sent?.sender;
  if (!sender?.track || sent.isUpstreamPaused) return;
  const open = !document.hidden || performance.now() - hiddenAt < MOVING + 300, wish = open ? shield.track : sent.mediaStreamTrack;
  if (sender.track !== wish && wish.readyState === 'live') sender.replaceTrack(wish).catch((e) => failed('share', e));
}
setInterval(guardWindow, 250);
document.addEventListener('visibilitychange', guardWindow);
// When the capture is silent for 5 seconds (a minimised window, a locked screen, a Windows
// question), LiveKit would tell everybody that the screen is muted, while this PC still says
// "sharing". When the small copy ends, LiveKit would take the screen out of the class. We keep
// both to ourselves: students keep the last picture, and guardShare() repairs the rest.
function ownCopy(track) {
  const copy = track.clone();
  for (const name of ['mute', 'unmute', 'ended']) copy.addEventListener(name, (e) => e.stopImmediatePropagation());
  return copy;
}
let publishing = false;
async function publishScreen() {
  if (publishing || !original || !room) return;
  publishing = true;
  const from = original, lp = room.localParticipant;
  try {
    await takeDown(lp);
    const [picture] = from.getVideoTracks(), [sound] = from.getAudioTracks();
    const copy = ownCopy(picture);
    await copy.applyConstraints(FOR_STUDENTS);
    copy.contentHint = 'detail';
    guardWindow();
    await lp.publishTrack(copy, { source: Track.Source.ScreenShare, simulcast: false, screenShareEncoding: { maxBitrate: 1200000, maxFramerate: 15 }, videoEncoding: { maxBitrate: 1200000, maxFramerate: 15 } });
    guardWindow();
    if (sound?.readyState === 'live') await lp.publishTrack(ownCopy(sound), { source: Track.Source.ScreenShareAudio });
  } finally {
    publishing = false; calm();
    if (original !== from) await takeDown(lp).catch(() => {}); // the host stopped meanwhile
  }
}
async function takeDown(lp) {
  for (const source of [Track.Source.ScreenShare, Track.Source.ScreenShareAudio]) {
    const t = lp?.getTrackPublication(source)?.track;
    if (t) await lp.unpublishTrack(t, true);
  }
}
async function stopShare() {
  const s = original; original = null;
  stopStream(s);
  await takeDown(room?.localParticipant);
  clearDesktop(false); controls(); render();
}

// ---- keeps the shared screen alive ------------------------------------------------
// A still screen sends one picture a second, so ten silent seconds mean a fault.
let quietUntil = 0; // after a connect or a new share, give it time before judging
function calm(ms = 8000) { quietUntil = performance.now() + ms; }

// Host: every student's window tells whether the picture arrives. If the share fell out of
// the class, or nobody gets a picture, it is sent again without the host doing anything.
let shareNote = '', repairs = 0, nextRepair = 0, silentSince = 0, blindSince = 0;
function shareState() {
  if (!original) return 'off';
  return silentSince && performance.now() - silentSince > 4000 ? 'still' : 'on';
}
async function guardShare() {
  const picture = original?.getVideoTracks()[0], t = performance.now();
  silentSince = picture?.muted ? silentSince || t : 0;
  const all = [...people.values()], no = all.filter((m) => m.sees === 'no'), yes = all.filter((m) => m.sees === 'yes');
  blindSince = original && no.length && !yes.length ? blindSince || t : 0;
  if (yes.length) repairs = 0;
  if (!original || publishing || room.state !== 'connected' || t < quietUntil || t < nextRepair) return;
  const pub = room.localParticipant.getTrackPublication(Track.Source.ScreenShare), sent = pub?.track;
  const why = !sent ? 'it had fallen out of the class' : sent.mediaStreamTrack.readyState !== 'live' ? 'its copy had ended'
    : sent.isUpstreamPaused || pub.isMuted ? 'it was paused'
    : blindSince && t - blindSince > 6000 && shareState() === 'on' ? `no picture at ${no.length} of ${all.length} students` : '';
  if (!why) return;
  repairs++;
  nextRepair = t + Math.min(15000 * repairs, 60000);
  report('share', `sent again (${repairs}): ${why}`);
  // Two new shares did not help: the connection itself is bad. Disconnected starts rejoin().
  if (sent && repairs % 3 === 0) return room.disconnect();
  await publishScreen();
}
function drawShareNote() {
  const all = [...people.values()], no = all.filter((m) => ['no', 'wait'].includes(m.sees)), away = all.filter((m) => m.sees === 'away').length;
  const text = !original ? shareNote
    : shareState() === 'still' ? 'Windows gives no new picture of what you share. Is the shared window minimised, or the screen locked? Students see the last picture. It goes on by itself.'
    : !all.length ? '' : !no.some((m) => m.sees === 'no') && no.length ? `Your screen is connecting for: ${no.map((m) => m.name).join(', ')}.` : no.length ? `${all.length - no.length - away} of ${all.length} students see your screen. Connecting it again for: ${no.map((m) => m.name).join(', ')}.`
    : `Your screen arrives at ${all.length - away === 1 ? '1 student' : `${all.length - away} students`}.${away ? ` ${away === 1 ? '1 has' : `${away} have`} the class window hidden or minimised.` : ''} To stop, press "Stop sharing" here.`;
  if ($('share-note').textContent !== text) $('share-note').textContent = text;
  $('share-note').classList.toggle('alert', !!text && !original);
  show('share-note', !!text);
}

// Student: knows from the server that the host shares, so a missing picture is a fault here
// or on the way. First ask for the picture again, then connect again.
const look = { share: 'off', offAt: -1e9, others: false, sees: '', frames: -1, at: 0, tries: 0, next: 0 };
const screenOf = (p) => p?.getTrackPublication(Track.Source.ScreenShare);
async function guardPicture() {
  const t = performance.now(), pub = screenOf(room.remoteParticipants.get(hostPid)), track = pub?.track;
  const fresh = () => { look.at = t; look.tries = 0; look.next = 0; };
  if (look.share === 'off') { look.sees = ''; look.frames = -1; fresh(); return; }
  // A minimised or covered window gets no picture on purpose. That saves data.
  if (document.hidden) { look.sees = 'away'; look.frames = -1; fresh(); return; }
  if (room.state !== 'connected' || t < quietUntil) { if (look.sees !== 'yes') look.sees = 'wait'; look.at = t; return; }
  const n = track && !pub.isMuted ? (await track.getReceiverStats().catch(() => null))?.framesDecoded ?? -1 : -1;
  if (n >= 0 && n !== look.frames) { if (look.frames >= 0 || n > 0) { if (look.sees === 'no') report('picture', `back after ${look.tries} tries`); look.sees = 'yes'; } look.frames = n; fresh(); return; }
  const gone = t - look.at, limit = look.share === 'still' && look.frames > 0 ? Infinity : track ? 10000 : 5000;
  if (gone < limit) { if (look.sees !== 'yes') look.sees = 'wait'; return; }
  // Nothing to fetch until Windows gives the host a picture again.
  if (look.share === 'still') { look.sees = 'wait'; look.at = t - limit; return; }
  if (look.sees !== 'no') report('picture', `missing: ${!pub ? 'no screen in the class' : !track ? 'not received' : pub.isMuted ? 'muted' : track.streamState === 'paused' ? 'connection too slow' : 'no new pictures'}; others ${look.others ? 'see it' : 'do not'}`);
  look.sees = 'no';
  if (t < look.next || track?.streamState === 'paused') return; // too slow: the server sends it again as soon as it fits
  look.tries++; look.next = t + Math.min(8000 * look.tries, 60000);
  if (look.tries >= 3 && (look.others || look.tries >= 5)) { mediaFails = 1 - (mediaFails % 2); await room.disconnect(); return; } // the other way, see enter()
  if (pub) { pub.setSubscribed(false); await new Promise((f) => setTimeout(f, 400)); pub.setSubscribed(true); }
}
function drawLook() {
  const live = !$('screen').hidden;
  const text = look.share === 'still' ? 'The host\'s picture is standing still: their shared window is minimised or their screen is locked.'
    : look.share === 'on' && look.sees === 'no' && live ? (screenOf(room.remoteParticipants.get(hostPid))?.track?.streamState === 'paused' ? 'Your internet is too slow for the screen right now. It comes back by itself.' : 'The host\'s screen stopped arriving. Connecting it again…') : '';
  if ($('stage-note').textContent !== text) $('stage-note').textContent = text;
  show('stage-note', !!text && live);
}
let guarding = false;
async function guard() {
  if (!room || guarding || closing) return;
  guarding = true;
  try { await (isHost ? guardShare() : guardPicture()); if (room) { render(); if (isHost) controls(); } }
  catch (e) { failed(isHost ? 'share' : 'picture', e); } finally { guarding = false; }
}
setInterval(guard, 2000);
$('screen').addEventListener('playing', () => { if (!isHost) guard().then(() => pollNow()); });
$('share').addEventListener('click', act(async () => {
  shareNote = '';
  try { if (original) { await stopShare(); pollNow(); } else await shareScreen(); }
  catch (e) {
    await stopShare().catch(() => {});
    if (e.name !== 'NotAllowedError') { failed('share', e); toast('The screen could not be shared. Try again.'); }
  }
  controls(); render();
}));
$('dev').addEventListener('click', () => $('dev-dialog').showModal());
$('full').addEventListener('click', () => (document.fullscreenElement ? document.exitFullscreen() : document.documentElement.requestFullscreen())); // the whole page, so that notices show too
document.addEventListener('fullscreenchange', () => { $('full').textContent = document.fullscreenElement ? 'Exit full screen' : 'Full screen'; });
$('leave').addEventListener('click', act(async () => {
  if (isHost && !confirm('End the class for everyone?')) return;
  await call(isHost ? 'host/end' : 'student/leave');
  await finish(isHost ? 'You ended the class.' : 'You left the class.');
}));
$('mute-all').addEventListener('click', act(async () => { await call('host/mute-all'); toast('Everyone is muted. Students can unmute themselves.'); }));
document.addEventListener('click', () => { if (room && !room.canPlaybackAudio) room.startAudio(); });

function renderHost(s) {
  people = new Map(s.members.map((m) => [m.pid, m]));
  const fresh = s.waiting.filter((w) => !known.has(w.pid));
  known = new Set(s.waiting.map((w) => w.pid));
  const call4 = () => { ring(); knock(); };
  if (fresh.length) { call4(); toast(`${fresh[0].name} wants to join`); }
  const raised = s.members.filter((m) => m.hand), up = raised.find((m) => !hands.has(m.pid));
  hands = new Set(raised.map((m) => m.pid));
  if (up) { call4(); toast(`${up.name} raised a hand`); }
  drawChat(s);
  for (const m of [...s.waiting, ...s.members]) {
    if (!m.photo || photos.has(m.pid)) continue;
    photos.set(m.pid, '');
    call('host/photo', { pid: m.pid }).then((r) => { photos.set(m.pid, r.photo); render(); }, () => photos.delete(m.pid));
  }
  document.title = s.waiting.length ? `(${s.waiting.length}) wants to join - Live Class` : raised.length ? `(${raised.length}) hand raised - Live Class` : 'ApnaDesk Live Class';
  show('requests', s.waiting.length > 0); $('req-count').textContent = `(${s.waiting.length})`;
  if ([...$('req-list').children].map((n) => n.dataset.pid).join() !== s.waiting.map((w) => w.pid).join()) {
    $('req-list').replaceChildren(...s.waiting.map((w) => {
      const go = (name) => act(async () => { changes++; try { await call(name, { pid: w.pid }); } finally { changes++; li.remove(); } });
      const li = el('li', {}, el('div', { className: 'person' }, el('img', { className: 'face', alt: '', hidden: true }), el('span', { className: 'who' }, w.name, el('small', { textContent: `ID ${w.id}` }))),
        el('div', { className: 'row' }, el('button', { type: 'button', textContent: 'Allow', onclick: go('host/allow') }),
          el('button', { type: 'button', className: 'plain', textContent: 'Reject', onclick: go('host/reject') })));
      li.dataset.pid = w.pid;
      return li;
    }));
  }
  render();
}
function render() {
  if (!room) return;
  for (const li of $('req-list').children) {
    const pic = photos.get(li.dataset.pid), img = li.querySelector('img');
    if (pic && img.hidden) { img.src = pic; img.hidden = false; }
  }
  const remote = [...room.remoteParticipants.values()];
  const host = isHost ? room.localParticipant : room.remoteParticipants.get(hostPid);
  const screen = host?.getTrackPublication(Track.Source.ScreenShare);
  const live = isHost ? !!original : !!screen?.track && (!screen.isMuted || look.share !== 'off');
  if (isHost && live && screen?.track && $('screen').srcObject?.getVideoTracks()[0] !== screen.track.mediaStreamTrack) screen.track.attach($('screen'));
  show('screen', live); show('stage-text', !live);
  $('stage-text').textContent = isHost
    ? `Your class is open. Tell students to enter your ID ${me} in ApnaDesk > Live Class > Join a class. Press "Share screen" when you are ready.`
    : !host ? 'Waiting for the host to connect.'
    : look.share === 'off' ? (performance.now() - look.offAt < 5000 ? 'Waiting for the host\'s screen…' : 'The host is not sharing a screen right now.') : look.share === 'still' ? 'The host is sharing the screen, but their PC gives no picture right now. It comes by itself.' : 'The host is sharing the screen. Connecting the picture…';
  if (isHost) drawShareNote(); else drawLook();
  $('room-info').textContent = isHost ? `Your ID ${me}` : host ? `Host: ${host.name}` : '';
  if (!isHost) return; // who is in the class is for the host only
  const students = remote.filter((p) => p.identity !== hostPid);
  $('people-h').textContent = `Students (${students.length})`;

  const hand = (p) => people.get(p.identity)?.hand || Infinity; // first raised, first in the list
  const rows = students.sort((a, b) => hand(a) - hand(b) || 0);
  const box = $('people');
  for (const li of [...box.children]) if (!rows.some((p) => p.identity === li.dataset.pid)) li.remove();
  rows.forEach((p, at) => {
    const pid = p.identity, m = people.get(pid);
    let li = [...box.children].find((n) => n.dataset.pid === pid);
    if (!li) {
      li = el('li', {}, el('div', { className: 'person' }, el('span', { className: 'face' }), el('span', { className: 'who' })));
      li.dataset.pid = pid;
      {
        const button = (name, text, fn) => { const b = el('button', { type: 'button', className: 'plain', textContent: text, onclick: act(async () => { await fn(); await pollNow(); }) }); b.dataset.do = name; return b; };
        li.append(el('div', { className: 'row' },
          button('hand', 'Lower hand', () => call('host/hand', { pid })),
          button('mute', 'Mute', () => call('host/mute', { pid })),
          button('camera', '', () => call('host/camera', { pid, on: !room.remoteParticipants.get(pid)?.isCameraEnabled })),
          button('remove', 'Remove', async () => { if (confirm(`Remove ${p.name}? They cannot join this class again.`)) await call('host/remove', { pid }); })));
      }
    }
    if (box.children[at] !== li) { box.insertBefore(li, box.children[at] || null); li.querySelector('video')?.play().catch(() => {}); }
    const cam = p.getTrackPublication(Track.Source.Camera);
    const v = li.querySelector('video'), live = !!cam?.track && !cam.isMuted;
    if (live) { if (!v) li.firstChild.prepend(cam.track.attach()); } else v?.remove();
    li.classList.toggle('seen', live);
    li.classList.toggle('speaking', p.isSpeaking);
    {
      const face = li.querySelector('.face'), pic = photos.get(pid) || '';
      if ((face.firstElementChild?.src || '') !== pic || !face.firstChild) face.replaceChildren(pic ? el('img', { className: 'face', src: pic, alt: '' }) : [...p.name][0] || '?');
      const b = (name) => li.querySelector(`[data-do=${name}]`);
      li.classList.toggle('hand', !!m?.hand);
      b('hand').hidden = !m?.hand; b('mute').hidden = !p.isMicrophoneEnabled;
      b('camera').textContent = p.isCameraEnabled ? 'Camera off' : m?.camera === false ? 'Camera on' : 'Ask for camera';
    }
    const text = p.name;
    const note = [m && `ID ${m.id}`, m?.hand && 'hand raised', p.isMicrophoneEnabled ? 'mic on' : 'muted', m?.camera === false ? 'camera off by you' : m?.declined && 'said no to camera',
      original && { yes: 'sees your screen', wait: 'screen is connecting', no: 'screen is connecting again', away: 'class window hidden' }[m?.sees]].filter(Boolean).join(' · ');
    const who = li.querySelector('.who');
    if (who.textContent !== text + note) who.replaceChildren(text, el('small', { textContent: note }));
  });
}

window.addEventListener('beforeunload', (e) => { if (isHost && room && !moving) e.preventDefault(); });
window.addEventListener('pagehide', () => {
  closing = true;
  // The window was closed: finish the recording and bring the ApnaDesk windows back.
  if (CTL && NEW_APP && room) for (const a of [...(recorder ? ['rec-stop'] : []), ...(moving ? [] : ['show'])]) fetch(`http://127.0.0.1:${CTL}/${a}/${CTL_KEY}`, { method: 'POST', keepalive: true }).catch(() => {});
  room?.disconnect();
});

// ---- start ----------------------------------------------------------------
async function checkService() {
  step('service', 'doing');
  try { await call('check'); step('service', 'ok'); } catch (e) { step('service', 'bad', e.message); throw e; }
}
// Keeps trying until the class server is there. The list shows what it is doing.
async function connectServer() {
  session = params.get('session') || (ticket.nonce ? '' : saved.session) || '';
  me = params.get('me') || saved.me || '';
  for (let n = 1; ; n++) {
    try {
      step('server', 'doing', n > 1 ? `Trying again (${n})…` : '');
      if (!session) await signIn(); // else the page was reloaded, or moved to ask for the microphone again
      const now = await call('state');
      step('server', 'ok'); step('signed', 'ok');
      remember();
      $('myid').textContent = `Your ApnaDesk ID: ${me}`;
      if (n > 1) lobby(homeForm());
      return now;
    } catch (e) {
      if (e.kind) step('server', 'bad'); else { step('server', 'ok'); step('signed', 'bad'); }
      const again = e.kind || e.status >= 500 || e.status === 429 || (e.reason === 'unregistered' && CAN_SIGN);
      $('over-text').textContent = e.message;
      $('over-note').textContent = again ? 'This window tries again by itself. You do not have to close it.' : '';
      $('again').hidden = true; $('myid').textContent = '';
      lobby('over');
      if (!again) return new Promise(() => {}); // nothing more can be done in this window
      await sleep(Math.min(2000 * n, 10000));
    } finally { if (steps.get('signed')?.state === 'ok') { $('over-note').textContent = ''; $('again').hidden = false; } }
  }
}
async function start() {
  const app = $('versions').textContent;
  if (APP_VERSION) $('versions').textContent = `ApnaDesk v${APP_VERSION} · ${app}`;
  $('room-version').textContent = APP_VERSION ? `v${APP_VERSION}` : app;
  show('host-form', isHost); show('join-form', !isHost); show('photo-row', !isHost); drawPhoto();
  if (isHost) { $('use-cam-text').textContent = 'Test my camera'; $('cam-hint').textContent = 'Only you see this picture. The class gets your screen and voice, not your camera.'; }
  document.body.classList.toggle('student', !isHost);
  if (!isHost) $('dev-dialog').querySelector('form').insertBefore($('tests'), $('dev-done'));
  document.querySelectorAll('input[name=name]').forEach((i) => { i.value = params.get('name') || store.get('name'); });
  $('join-form').elements.host.value = params.get('host') || store.get('host');
  $('host-form').elements.title.value = params.get('title') || '';
  const now = await connectServer();
  checkService().catch(() => {}); // the reason is shown in the list
  if (now.status === 'hosting' || now.status === 'allowed') {
    try { const t = await call('token'); hostPid = t.hostPid || ''; await beginClass(t); if (params.get('want') === 'camera' && !isHost) { mine.wanted = true; await turnOn('Camera', true); } return; }
    catch (e) { formProblem(e.message); }
  } else if (now.status === 'waiting') { $('wait-text').textContent = `${now.hostName} has been asked to let you in. Keep this window open.`; lobby('waiting'); poll(); }
  await startMicPreview();
  if (params.get('want') === 'camera') { $('use-cam').checked = true; await startCamPreview(); }
  await refreshDevices();
}
if (!moving) start();
