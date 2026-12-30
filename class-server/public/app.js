'use strict';
const LK = LivekitClient;
const { Track, RoomEvent } = LK;
const $ = (id) => document.getElementById(id);
const show = (id, on) => { $(id).hidden = !on; };
const params = new URLSearchParams(location.hash.slice(1));
history.replaceState(null, '', '/'); // the ticket must not stay in the address
const isHost = params.get('role') === 'host';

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
async function call(name, data = {}) {
  let r;
  try {
    r = await fetch(`/api/${name}`, { method: 'POST', headers: { 'content-type': 'application/json', 'x-class-session': session }, body: JSON.stringify(data) });
  } catch { throw new Error('No connection to the class server. Check your internet.'); }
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

function explain(e, what) {
  switch (e?.name) {
    case 'NotAllowedError': return `Windows or the browser is blocking the ${what}. Open Windows Settings > Privacy & security > ${what === 'camera' ? 'Camera' : 'Microphone'}, turn on access for desktop apps, then open Live Class again.`;
    case 'NotFoundError': return `No ${what} was found. Connect one and it will appear here.`;
    case 'NotReadableError': return `The ${what} is being used by another program. Close that program, then choose the ${what} again.`;
    default: return `The ${what} did not start. Choose another one from the list.`;
  }
}
function problem(text) { $('dev-msg').textContent = text; show('dev-msg', !!text); if (text && room) toast(text, 10000); }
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
  } catch (e) { problem(explain(e, 'microphone')); return; }
  problem('');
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
    await refreshDevices();
  } catch (e) { $('use-cam').checked = false; show('cam-row', false); show('preview', false); problem(explain(e, 'camera')); }
}
function stopPreview() { meterStop?.(); stopStream(micStream); stopStream(camStream); micStream = camStream = null; $('preview').srcObject = null; }

async function useDevice(kind, id) {
  if (room) {
    try { await room.switchActiveDevice(kind, id || 'default'); }
    catch (e) { problem(explain(e, KINDS[kind])); }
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
      if (!items.length) { problem(`The ${KINDS[kind]} was disconnected and no other one was found.`); continue; }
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
const homeForm = () => (isHost ? 'host-form' : 'join-form');
async function finish(text) {
  clearInterval(timer); timer = 0;
  const r = room; room = null; people.clear(); known.clear();
  await r?.disconnect();
  if (document.fullscreenElement) document.exitFullscreen();
  $('dev-dialog').close(); $('audio').replaceChildren(); $('people').replaceChildren(); $('req-list').replaceChildren();
  $('screen').srcObject = null; document.title = 'ApnaDesk Live Class';
  $('over-text').textContent = text; lobby('over');
}
$('again').addEventListener('click', async () => { lobby(homeForm()); await startMicPreview(); await startCamPreview(); });

$('host-form').addEventListener('submit', act(async (ev) => {
  const f = new FormData(ev.target);
  store.set('name', f.get('name'));
  const r = await call('host/start', { name: f.get('name'), title: f.get('title') });
  $('title').textContent = r.title;
  await enter(r.token);
  poll();
}));
$('join-form').addEventListener('submit', act(async (ev) => {
  const f = new FormData(ev.target);
  store.set('name', f.get('name')); store.set('host', f.get('host'));
  const r = await call('student/join', { host: f.get('host'), name: f.get('name') });
  $('title').textContent = r.title;
  $('wait-text').textContent = `${r.hostName} has been asked to let you in. Keep this window open.`;
  lobby('waiting'); poll();
}));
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
      else if (s.status === 'allowed') { if (!room) { const t = await call('token'); hostPid = t.hostPid; await enter(t.token); } }
      else if (s.status === 'ended') await finish(s.reason);
      else if (s.status === 'rejected') await finish('The host did not let you in.');
      else if (s.status === 'removed') await finish('The host removed you from the class.');
      else if (s.status === 'replaced') await finish('You joined this class from another window.');
      else if (s.status !== 'waiting') await finish('You left the class.');
    } catch (e) {
      if (e.status === 401 || e.status === 410) await finish(e.message);
      else if (++misses === 5) toast(e.message);
    } finally { busy = false; }
  };
  timer = setInterval(tick, 2000); tick();
}

// ---- room -----------------------------------------------------------------
async function enter(token) {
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
    .on(RoomEvent.LocalTrackPublished, () => { limitMyCamera(); controls(); render(); })
    .on(RoomEvent.LocalTrackUnpublished, () => { controls(); render(); })
    .on(RoomEvent.ActiveSpeakersChanged, render)
    .on(RoomEvent.Reconnecting, () => toast('Connection is weak. Reconnecting…', 15000))
    .on(RoomEvent.Reconnected, () => toast('Connected again'))
    .on(RoomEvent.AudioPlaybackStatusChanged, () => { if (!r.canPlaybackAudio) toast('Click anywhere to turn on the sound.'); })
    .on(RoomEvent.MediaDevicesError, (e, kind) => problem(explain(e, KINDS[kind] || 'device')))
    .on(RoomEvent.Disconnected, () => { if (room === r && !closing) rejoin(); });
  await r.connect(location.origin.replace('http', 'ws'), token, { autoSubscribe: false });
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
  toast('Connection lost. Trying again…', 15000);
  const lost = room;
  for (let i = 0; i < 20 && room === lost && timer; i++) {
    await new Promise((f) => setTimeout(f, 3000));
    if (room !== lost || !timer) return;
    try { const t = await call('token'); $('audio').replaceChildren(); $('people').replaceChildren(); await enter(t.token); toast('Connected again'); return; }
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
  try { await lp[`set${what}Enabled`](on); if (on) await refreshDevices(); }
  catch (e) { problem(explain(e, what.toLowerCase())); }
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
  if (fresh.length) { chime(pick('audiooutput') === 'default' ? '' : pick('audiooutput')); toast(`${fresh[0].name} wants to join`); }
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

window.addEventListener('beforeunload', (e) => { if (isHost && room) e.preventDefault(); });
window.addEventListener('pagehide', () => { closing = true; room?.disconnect(); });

// ---- start ----------------------------------------------------------------
(async () => {
  show('host-form', isHost); show('join-form', !isHost);
  document.querySelectorAll('input[name=name]').forEach((i) => { i.value = store.get('name'); });
  $('join-form').host.value = params.get('host') || store.get('host');
  try {
    const t = Object.fromEntries(['id', 'pk', 'sig', 'nonce'].map((k) => [k, params.get(k)]));
    if (!t.nonce) throw new Error('Open Live Class from the ApnaDesk app.');
    const r = await call('login', t);
    session = r.session; me = r.id.replace(/(\d)(?=(\d{3})+$)/g, '$1 ');
    $('myid').textContent = `Your ApnaDesk ID: ${me}`;
  } catch (e) { $('over-text').textContent = e.message; lobby('over'); $('again').hidden = true; $('myid').textContent = ''; return; }
  await startMicPreview();
  await refreshDevices();
})();
