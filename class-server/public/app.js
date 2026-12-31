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
function windows(action) { // hide | show | flash
  if (!CTL || !CTL_KEY) return;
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
  windows(on ? 'hide' : 'show');
}

let session = '', me = '', room = null, hostPid = '', timer = 0, known = new Set(), busy = false, closing = false, changes = 0;
let people = new Map(); // host only: pid -> { name, id }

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

async function call(name, data = {}) {
  let r;
  try {
    r = await fetch(`/api/${name}`, { method: 'POST', headers: { 'content-type': 'application/json', 'x-class-session': session }, body: JSON.stringify(data) });
  } catch { throw new Error('No connection to the class server. Check your internet. If ApnaDesk was closed or updated, open Live Class again.'); }
  const o = await r.json().catch(() => ({}));
  if (!r.ok) { const e = new Error(o.error || 'Something went wrong.'); e.status = r.status; throw e; }
  return o;
}
const act = (fn) => async (ev) => {
  ev?.preventDefault?.();
  const b = ev?.submitter || ev?.currentTarget;
  if (b) b.disabled = true;
  try { await fn(ev); } catch (e) { toast(e.message); } finally { if (b) b.disabled = false; }
};
function el(tag, props = {}, ...kids) { const n = Object.assign(document.createElement(tag), props); n.append(...kids); return n; }
function chime(sink) {
  try {
    const a = new AudioContext(sink ? { sinkId: sink } : {});
    [660, 880].forEach((f, i) => {
      const o = a.createOscillator(), g = a.createGain(), t = a.currentTime + i * 0.18;
      o.frequency.value = f; g.gain.setValueAtTime(0.2, t); g.gain.exponentialRampToValueAtTime(0.001, t + 0.3);
      o.connect(g).connect(a.destination); o.start(t); o.stop(t + 0.3);
    });
    setTimeout(() => a.close(), 1000);
  } catch (e) { console.warn(e); }
}

// ---- devices --------------------------------------------------------------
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
  list = (await navigator.mediaDevices.enumerateDevices()).filter((d) => d.deviceId);
  for (const s of document.querySelectorAll('select[data-kind]')) {
    const kind = s.dataset.kind;
    const items = list.filter((d) => d.kind === kind);
    s.replaceChildren(...items.map((d, i) => new Option(d.label || `${KINDS[kind]} ${i + 1}`, d.deviceId)));
    if (!items.length) s.append(new Option(`No ${KINDS[kind]} found`, ''));
    s.disabled = !items.length;
    s.value = has(kind, pick(kind)) ? pick(kind) : items[0]?.deviceId || '';
  }
}
const want = (kind) => { const id = pick(kind); return id === 'default' && !has(kind, 'default') ? {} : { deviceId: { exact: id } }; };
const stopStream = (s) => s?.getTracks().forEach((t) => t.stop());

async function startMicPreview() {
  meterStop?.(); stopStream(micStream); micStream = null;
  try {
    micStream = await navigator.mediaDevices.getUserMedia({ audio: want('audioinput') });
  } catch (e) { await problem(e, 'microphone'); return; }
  fine('microphone');
  const ctx = new AudioContext(), an = ctx.createAnalyser(), buf = new Uint8Array(an.fftSize = 512);
  ctx.createMediaStreamSource(micStream).connect(an);
  const t = setInterval(() => {
    an.getByteTimeDomainData(buf);
    const peak = buf.reduce((m, v) => Math.max(m, Math.abs(v - 128)), 0) / 128;
    $('level').style.transform = `scaleX(${Math.min(1, peak * 1.8)})`;
  }, 80);
  meterStop = () => { clearInterval(t); ctx.close(); meterStop = null; };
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
function stopPreview() { meterStop?.(); stopStream(micStream); stopStream(camStream); micStream = camStream = null; $('preview').srcObject = null; }

async function useDevice(kind, id) {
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
$('test-speaker').addEventListener('click', () => chime(pick('audiooutput') === 'default' ? '' : pick('audiooutput')));

// ---- lobby ----------------------------------------------------------------
function lobby(part) {
  for (const id of ['host-form', 'join-form', 'waiting', 'over']) show(id, id === part);
  show('lobby', true); show('room', false);
}
const formOf = () => $(isHost ? 'host-form' : 'join-form').elements;
const homeForm = () => (isHost ? 'host-form' : 'join-form');
async function finish(text) {
  clearInterval(timer); timer = 0;
  clearDesktop(false);
  const r = room; room = null; people.clear(); known.clear();
  await r?.disconnect();
  if (document.fullscreenElement) document.exitFullscreen();
  $('dev-dialog').close(); $('audio').replaceChildren(); $('people').replaceChildren(); $('req-list').replaceChildren();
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
    formProblem(`${e.message} Then press "${text}" again.`);
    failed(id, e);
    if (e.status === 401) $('form-msg').textContent = e.message;
  } finally { b.disabled = false; b.textContent = text; }
});
async function beginClass(r) {
  $('title').textContent = r.title;
  step('media', 'doing');
  await enter(r);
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
  const r = await call('student/join', { host: f.host.value, name: f.name.value });
  $('title').textContent = r.title;
  $('wait-text').textContent = `${r.hostName} has been asked to let you in. Keep this window open.`;
  lobby('waiting'); poll();
});
$('cancel-wait').addEventListener('click', act(async () => { clearInterval(timer); timer = 0; await call('student/leave'); lobby(homeForm()); }));

function poll() {
  clearInterval(timer);
  let misses = 0;
  const tick = async () => {
    if (busy) return;
    busy = true;
    const at = changes;
    try {
      const s = await call('state'); misses = 0;
      if (!timer || at !== changes) return; // answer from before the last Allow or Reject
      if (s.status === 'hosting') renderHost(s);
      else if (s.status === 'allowed') { if (!room) { $('wait-text').textContent = 'You are in. Connecting sound and screen…'; const t = await call('token'); $('title').textContent = t.title; hostPid = t.hostPid; step('media', 'doing'); await enter(t); } }
      else if (s.status === 'ended') await finish(s.reason);
      else if (s.status === 'rejected') await finish('The host did not let you in.');
      else if (s.status === 'removed') await finish('The host removed you from the class.');
      else if (s.status === 'replaced') await finish('You joined this class from another window.');
      else if (s.status !== 'waiting') await finish('You left the class.');
    } catch (e) {
      if (e.status === 401 || e.status === 410) await finish(e.message);
      else if (e.media) { step('media', 'bad'); $('wait-text').textContent = `${e.message} Trying again…`; }
      else if (++misses % 5 === 0) toast(e.message);
    } finally { busy = false; }
  };
  timer = setInterval(tick, 2000); tick();
}

// ---- room -----------------------------------------------------------------
// `media.username` opens the relay on the class server's own port. The browser uses
// it only when LiveKit's faster ports are blocked on the way.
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
    .on(RoomEvent.TrackUnsubscribed, (t) => { t.detach().forEach((n) => n.id !== 'screen' && n.remove()); render(); })
    .on(RoomEvent.ParticipantConnected, () => { limitMyCamera(); render(); })
    .on(RoomEvent.ParticipantDisconnected, () => { limitMyCamera(); render(); })
    .on(RoomEvent.TrackMuted, (pub, p) => { if (p === r.localParticipant && pub.source === Track.Source.Microphone) controls(); render(); })
    .on(RoomEvent.TrackUnmuted, render)
    .on(RoomEvent.LocalTrackPublished, (pub) => { if (pub.source === Track.Source.ScreenShare) clearDesktop(true); limitMyCamera(); controls(); render(); })
    .on(RoomEvent.LocalTrackUnpublished, (pub) => { if (pub.source === Track.Source.ScreenShare) clearDesktop(false); controls(); render(); })
    .on(RoomEvent.ActiveSpeakersChanged, render)
    .on(RoomEvent.Reconnecting, () => toast('Connection is weak. Reconnecting…', 15000))
    .on(RoomEvent.Reconnected, () => toast('Connected again'))
    .on(RoomEvent.AudioPlaybackStatusChanged, () => { if (!r.canPlaybackAudio) toast('Click anywhere to turn on the sound.'); })
        .on(RoomEvent.Disconnected, () => { if (room === r && !closing) rejoin(); });
  const slow = setTimeout(() => step('media', 'doing', 'This is taking longer than usual…'), 6000);
  try {
    await r.connect(location.origin.replace('http', 'ws'), token, { autoSubscribe: false, peerConnectionTimeout: 20000,
      rtcConfig: { iceServers: [{ urls: `turn:127.0.0.1:${location.port}?transport=tcp`, ...media }], ...(window.forceRelay && { iceTransportPolicy: 'relay' }) } });
  } catch (e) {
    failed('media', e);
    step('media', 'bad');
    r.disconnect().catch(() => {});
    if (!room) startMicPreview();
    throw Object.assign(new Error('The class was found, but sound and screen could not connect. Check your internet or try another network.'), { media: true });
  } finally { clearTimeout(slow); }
  step('media', 'ok');
  room = r;
  for (const p of r.remoteParticipants.values()) for (const pub of p.trackPublications.values()) wantTrack(pub, p);
  show('lobby', false); show('room', true); show('share', isHost); show('mute-all', isHost); show('requests', false);
  $('leave').textContent = isHost ? 'End class' : 'Leave';
  render(); controls();
  await r.startAudio().catch(() => {});
  await turnOn('Microphone', true);
  if ($('use-cam').checked) await turnOn('Camera', true);
}
async function rejoin() {
  clearDesktop(false); // the screen is not shared any more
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
// Data saving: every student gets the host and all voices. Student cameras go to the host only.
function wantTrack(pub, p) {
  const camera = pub.source === Track.Source.Camera;
  pub.setSubscribed(!camera || isHost || p.identity === hostPid);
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
  set('cam', lp.isCameraEnabled, 'Camera off', 'Camera on');
  set('share', lp.isScreenShareEnabled, 'Stop sharing', 'Share screen');
}
$('mic').addEventListener('click', act(() => turnOn('Microphone', !room.localParticipant.isMicrophoneEnabled)));
$('cam').addEventListener('click', act(() => turnOn('Camera', !room.localParticipant.isCameraEnabled)));
$('share').addEventListener('click', act(async () => {
  const on = !room.localParticipant.isScreenShareEnabled;
  try {
    await room.localParticipant.setScreenShareEnabled(on,
      { audio: true, contentHint: 'detail', resolution: { width: 1280, height: 720, frameRate: 15 }, selfBrowserSurface: 'exclude', surfaceSwitching: 'include' },
      { simulcast: false, screenShareEncoding: { maxBitrate: 1200000, maxFramerate: 15 } });
  } catch (e) { if (e.name !== 'NotAllowedError') toast('The screen could not be shared. Try again.'); }
  controls(); render();
}));
$('dev').addEventListener('click', () => $('dev-dialog').showModal());
$('full').addEventListener('click', () => (document.fullscreenElement ? document.exitFullscreen() : $('room').requestFullscreen()));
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
  if (fresh.length) { chime(pick('audiooutput') === 'default' ? '' : pick('audiooutput')); toast(`${fresh[0].name} wants to join`); if (desktopCleared) windows('flash'); }
  document.title = s.waiting.length ? `(${s.waiting.length}) wants to join - Live Class` : 'ApnaDesk Live Class';
  show('requests', s.waiting.length > 0); $('req-count').textContent = `(${s.waiting.length})`;
  if ([...$('req-list').children].map((n) => n.dataset.pid).join() !== s.waiting.map((w) => w.pid).join()) {
    $('req-list').replaceChildren(...s.waiting.map((w) => {
      const go = (name) => act(async () => { changes++; try { await call(name, { pid: w.pid }); } finally { changes++; li.remove(); } });
      const li = el('li', {}, el('span', { className: 'who' }, w.name, el('small', { textContent: `ID ${w.id}` })),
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
  const remote = [...room.remoteParticipants.values()];
  const host = isHost ? room.localParticipant : room.remoteParticipants.get(hostPid);
  const screen = host?.getTrackPublication(Track.Source.ScreenShare);
  const live = !!screen?.track && !screen.isMuted;
  if (isHost && live && $('screen').srcObject?.getVideoTracks()[0] !== screen.track.mediaStreamTrack) screen.track.attach($('screen'));
  show('screen', live); show('stage-text', !live);
  $('stage-text').textContent = isHost
    ? `Your class is open. Tell students to enter your ID ${me} in ApnaDesk > Live Class > Join a class. Press "Share screen" when you are ready.`
    : host ? 'The host is not sharing a screen right now.' : 'Waiting for the host to connect.';
  const students = remote.filter((p) => p.identity !== hostPid);
  $('people-h').textContent = isHost ? `Students (${students.length})` : `In class (${remote.length + 1})`;
  $('room-info').textContent = isHost ? `Your ID ${me}` : host ? `Host: ${host.name}` : '';

  const rows = isHost ? students : [...remote, room.localParticipant];
  const box = $('people');
  for (const li of [...box.children]) if (!rows.some((p) => p.identity === li.dataset.pid)) li.remove();
  for (const p of rows) {
    let li = [...box.children].find((n) => n.dataset.pid === p.identity);
    if (!li) {
      li = el('li', {}, el('span', { className: 'who' }), el('div', { className: 'row' }));
      li.dataset.pid = p.identity;
      if (isHost) {
        const pid = p.identity;
        li.lastChild.append(
          el('button', { type: 'button', className: 'plain', textContent: 'Mute', onclick: act(() => call('host/mute', { pid, kind: 'microphone' })) }),
          el('button', { type: 'button', className: 'plain', textContent: 'Camera off', onclick: act(() => call('host/mute', { pid, kind: 'camera' })) }),
          el('button', { type: 'button', className: 'plain', textContent: 'Remove', onclick: act(async () => { if (confirm(`Remove ${p.name}? They cannot join this class again.`)) await call('host/remove', { pid }); }) }));
      }
      box.append(li);
    }
    const local = p === room.localParticipant;
    const cam = p.getTrackPublication(Track.Source.Camera);
    const v = li.querySelector('video');
    if (cam?.track && !cam.isMuted && (isHost || p.identity === hostPid || local)) { if (!v) li.prepend(cam.track.attach()); } else v?.remove();
    li.classList.toggle('speaking', p.isSpeaking);
    const role = local ? ' (you)' : p.identity === hostPid ? ' (host)' : '';
    const text = `${p.name}${role}`, note = [people.get(p.identity) && `ID ${people.get(p.identity).id}`, p.isMicrophoneEnabled ? 'mic on' : 'muted'].filter(Boolean).join(' · ');
    const who = li.querySelector('.who');
    if (who.textContent !== text + note) who.replaceChildren(text, el('small', { textContent: note }));
  }
}

window.addEventListener('beforeunload', (e) => { if (isHost && room && !moving) e.preventDefault(); });
window.addEventListener('pagehide', () => { closing = true; room?.disconnect(); });

// ---- start ----------------------------------------------------------------
async function checkService() {
  step('service', 'doing');
  try { await call('check'); step('service', 'ok'); } catch (e) { step('service', 'bad', e.message); throw e; }
}
async function start() {
  const app = $('versions').textContent;
  if (APP_VERSION) $('versions').textContent = `ApnaDesk v${APP_VERSION} · ${app}`;
  $('room-version').textContent = APP_VERSION ? `v${APP_VERSION}` : app;
  show('host-form', isHost); show('join-form', !isHost);
  document.querySelectorAll('input[name=name]').forEach((i) => { i.value = params.get('name') || store.get('name'); });
  $('join-form').elements.host.value = params.get('host') || store.get('host');
  $('host-form').elements.title.value = params.get('title') || '';
  let now = { status: 'none' };
  try {
    session = params.get('session') || (params.get('nonce') ? '' : saved.session) || '';
    step('server', 'doing');
    if (session) { // the page was reloaded, or moved to ask for the microphone again
      me = params.get('me') || saved.me || '';
      now = await call('state');
    } else {
      const t = Object.fromEntries(['id', 'pk', 'sig', 'nonce'].map((k) => [k, params.get(k)]));
      if (!t.nonce) throw new Error('Open Live Class from the ApnaDesk app.');
      const r = await call('login', t);
      session = r.session; me = r.id.replace(/(\d)(?=(\d{3})+$)/g, '$1 ');
    }
    step('server', 'ok'); step('signed', 'ok');
    try { sessionStorage.setItem('class', JSON.stringify({ session, me, role: isHost ? 'host' : 'student', app: APP_VERSION, ctl: CTL, ck: CTL_KEY })); } catch { /* not important */ }
    $('myid').textContent = `Your ApnaDesk ID: ${me}`;
  } catch (e) {
    if (e.status) { step('server', 'ok'); step('signed', 'bad'); } else step('server', 'bad');
    $('over-text').textContent = e.message; lobby('over'); $('again').hidden = true; $('myid').textContent = '';
    return;
  }
  checkService().catch(() => {}); // the reason is shown in the list
  if (now.status === 'hosting' || now.status === 'allowed') {
    try { const t = await call('token'); hostPid = t.hostPid || ''; await beginClass(t); if (params.get('want') === 'camera') await turnOn('Camera', true); return; }
    catch (e) { formProblem(e.message); }
  } else if (now.status === 'waiting') { $('wait-text').textContent = `${now.hostName} has been asked to let you in. Keep this window open.`; lobby('waiting'); poll(); }
  await startMicPreview();
  if (params.get('want') === 'camera') { $('use-cam').checked = true; await startCamPreview(); }
  await refreshDevices();
}
if (!moving) start();
