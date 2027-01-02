// ApnaDesk Live Class server. No dependencies. Needs Node 24 (or 22.13+).
//
// - Serves the class page and its API over TLS on one port.
// - Proves who the caller is: the app signs a one-time number with its ApnaDesk
//   device key, and we check that key against the hbbs database for that ID.
//   So only the PC that owns an ID can host a class on it. No accounts, no password.
// - Passes LiveKit signalling (/rtc) through, only for people allowed right now.
import { createHmac, createPublicKey, randomBytes, verify, timingSafeEqual } from 'node:crypto';
import { readFileSync } from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import tls from 'node:tls';
import { DatabaseSync } from 'node:sqlite';
import { fileURLToPath } from 'node:url';
import path from 'node:path';
import { createRelay, parsePorts, splitter } from './relay.mjs';

const env = process.env;
const need = (k) => { if (!env[k]) { console.error(`Missing ${k}`); process.exit(1); } return env[k]; };
const VERSION = '0.3.1';
const LK_KEY = need('LIVEKIT_API_KEY');
const LK_SECRET = need('LIVEKIT_API_SECRET');
const LK_URL = new URL(env.LIVEKIT_URL || 'http://127.0.0.1:7880');
const HBBS_DB = need('HBBS_DB');
const PORT = Number(env.PORT || 7443);
const MAX_STUDENTS = Number(env.MAX_STUDENTS || 15);
const MAX_CLASSES = Number(env.MAX_CLASSES || 3);
const MAX_WAITING = 40;
const MAX_CLASS_MS = Number(env.MAX_CLASS_HOURS || 3) * 3600e3;
const HOST_GONE_MS = Number(env.HOST_GONE_MS || 180e3);
const STUDENT_GONE_MS = Number(env.STUDENT_GONE_MS || 90e3);
const SESSION_MS = Number(env.SESSION_MS || 3600e3); // a laptop may sleep during a break
const PUBLIC = path.join(path.dirname(fileURLToPath(import.meta.url)), 'public');

const nonces = new Map();   // nonce -> expiry
const sessions = new Map(); // token -> { id, seen, classId, pid }
const classes = new Map();  // host id -> class
const now = () => Date.now();
const rnd = (n = 24) => randomBytes(n).toString('base64url');
const log = (...a) => console.log(new Date().toISOString(), ...a);

class Fail extends Error { constructor(code, msg, reason) { super(msg); this.code = code; this.reason = reason; } }
// The window signs in again by itself when it sees this reason.
const expired = () => new Fail(401, 'This window has expired. Open Live Class again from ApnaDesk.', 'session');
const cleanId = (v) => String(v || '').replace(/[\s-]/g, '');
const cleanName = (v) => String(v || '').replace(/[\p{C}<>]/gu, '').replace(/\s+/g, ' ').trim().slice(0, 40);

// ---- identity -------------------------------------------------------------
const PREFIX = Buffer.from('ApnaDesk-LiveClass-v1\0');
const SPKI = Buffer.from('302a300506032b6570032100', 'hex'); // Ed25519 public key header

function registeredKey(id) {
  const db = new DatabaseSync(HBBS_DB, { readOnly: true });
  try {
    db.exec('PRAGMA busy_timeout = 2000');
    const row = db.prepare('select pk from peer where id = ?').get(id);
    return row ? Buffer.from(row.pk) : null;
  } finally { db.close(); }
}

function login({ id, pk, sig, nonce }) {
  const exp = nonces.get(nonce);
  nonces.delete(nonce); // one use only, whatever happens next
  if (!exp || exp < now()) throw expired();
  id = cleanId(id);
  const key = Buffer.from(String(pk || ''), 'base64');
  const signature = Buffer.from(String(sig || ''), 'base64');
  if (!id || key.length !== 32 || signature.length !== 64) throw new Fail(401, 'Could not verify this PC.');
  let known;
  try { known = registeredKey(id); } catch (e) { log('hbbs database error:', e.message); throw new Fail(503, 'The class server cannot check IDs right now.'); }
  if (!known || known.length !== 32 || !timingSafeEqual(known, key)) {
    throw new Fail(401, 'This ApnaDesk ID is not registered yet. Check that ApnaDesk shows "Ready", then try again.', 'unregistered');
  }
  const pub = createPublicKey({ key: Buffer.concat([SPKI, key]), format: 'der', type: 'spki' });
  if (!verify(null, Buffer.concat([PREFIX, Buffer.from(nonce)]), pub, signature)) throw new Fail(401, 'Could not verify this PC.');
  const token = rnd();
  sessions.set(token, { id, seen: now() });
  return { session: token, id };
}

// ---- LiveKit --------------------------------------------------------------
const b64 = (o) => Buffer.from(JSON.stringify(o)).toString('base64url');
function jwt(claims, ttl) {
  const t = Math.floor(now() / 1000);
  const body = `${b64({ alg: 'HS256', typ: 'JWT' })}.${b64({ iss: LK_KEY, nbf: t - 10, exp: t + ttl, ...claims })}`;
  return `${body}.${createHmac('sha256', LK_SECRET).update(body).digest('base64url')}`;
}
// The message says what the teacher can do; the code tells the server owner what broke.
async function livekit(method, data, grant) {
  let r;
  try {
    r = await fetch(new URL(`/twirp/livekit.RoomService/${method}`, LK_URL), {
      method: 'POST',
      headers: { 'content-type': 'application/json', authorization: `Bearer ${jwt({ video: grant }, 60)}` },
      body: JSON.stringify(data),
      signal: AbortSignal.timeout(8000),
    });
  } catch (e) {
    log(`PROBLEM M1: LiveKit does not answer at ${LK_URL.origin} (${e.cause?.code || e.name}). Is it running?`);
    throw new Fail(503, 'The class server is on, but its sound and video service is not running. The server owner must start it. (M1)');
  }
  if (r.status === 401) {
    log('PROBLEM M2: LiveKit refused our key. LIVEKIT_API_KEY / LIVEKIT_API_SECRET in .env must match livekit.yaml "keys:".');
    throw new Fail(502, 'The class server has the wrong key for its sound and video service. The server owner must fix it. (M2)');
  }
  if (!r.ok) {
    log(`PROBLEM M3: LiveKit ${method} answered ${r.status}: ${(await r.text().catch(() => '')).slice(0, 200)}`);
    throw new Fail(502, `The sound and video service gave an error. Try again. (M3-${r.status})`);
  }
  return r.json();
}
const admin = (c) => ({ roomAdmin: true, room: c.room });
// The host has no camera in the class. A student's camera goes only to the host, and
// not at all while the host has it turned off (m.camera === false).
const joinToken = (c, pid, name, m) => jwt({
  sub: pid, name,
  video: { roomJoin: true, room: c.room, canPublish: true, canSubscribe: true, canPublishData: false,
    canPublishSources: m ? ['microphone', ...(m.camera ? ['camera'] : [])] : ['microphone', 'screen_share', 'screen_share_audio'] },
}, 120);
const hostToken = (c) => joinToken(c, c.hostPid, c.hostName);

// ---- media through our own port ---------------------------------------------
// LiveKit's UDP ports on this server. Add yours here if livekit.yaml uses others.
const relay = createRelay({
  secret: LK_SECRET, log, ports: parsePorts(env.MEDIA_UDP || '7882,50000-60000'),
  person(user) {
    const [name, pid] = user.split(':');
    for (const c of classes.values()) if (c.room === name && (pid === c.hostPid || c.members.has(pid))) return socketsOf(c, pid);
    return null;
  },
});
const mediaLogin = (c, pid) => ({ username: `${c.room}:${pid}`, credential: relay.password(`${c.room}:${pid}`) });

// ---- classes --------------------------------------------------------------
function socketsOf(c, pid) {
  let set = c.sockets.get(pid);
  if (!set) c.sockets.set(pid, (set = new Set()));
  return set;
}
function endClass(c, reason) {
  if (c.ended) return;
  c.ended = reason;
  classes.delete(c.host);
  for (const s of c.sockets.values()) for (const k of s) k.destroy();
  livekit('DeleteRoom', { room: c.room }, { roomCreate: true }).catch((e) => log(e.message));
  log(`class ${c.room} ended: ${reason}`);
}
function hostClass(s) {
  const c = s.cls;
  if (!c || c.ended || c.host !== s.id || c.hostSession !== s) throw new Fail(409, 'You are not hosting a class.');
  return c;
}
const memberOf = (c, pid) => { const m = c.members.get(pid); if (!m) throw new Fail(404, 'That student has left.'); return m; };
function dropSockets(c, pid) { for (const k of c.sockets.get(pid) || []) k.destroy(); c.sockets.delete(pid); }
async function removeMember(c, m, status) {
  m.status = status;
  dropSockets(c, m.pid);
  c.members.delete(m.pid);
  await livekit('RemoveParticipant', { room: c.room, identity: m.pid }, admin(c)).catch(() => {});
}
async function muteMic(c, pid) {
  const p = await livekit('GetParticipant', { room: c.room, identity: pid }, admin(c));
  for (const t of p.tracks || []) {
    if (['MICROPHONE', 2].includes(t.source) && !t.muted) {
      await livekit('MutePublishedTrack', { room: c.room, identity: pid, track_sid: t.sid, muted: true }, admin(c));
    }
  }
}

// ---- chat and photos ------------------------------------------------------------
// Only in the memory of this server, and gone when the class ends.
const MAX_MESSAGES = 200;
// Keeps the joiners that Urdu and emoji need; removes control and reordering marks.
const cleanText = (v) => String(v || '').replace(/[\u0000-\u0009\u000b-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/g, '').trim().slice(0, 500);
const messagesAfter = (c, n, from = 0) => c.chat.filter((m) => m.n > Math.max(Number(n) || 0, from));
// A small JPEG that the class page made. Nothing else is passed on to the host.
function cleanPhoto(v) {
  if (typeof v !== 'string' || v.length > 30000 || !/^data:image\/jpeg;base64,[A-Za-z0-9+/]+={0,2}$/.test(v)) return '';
  return Buffer.from(v.slice(23, 31), 'base64').subarray(0, 3).toString('hex') === 'ffd8ff' ? v : '';
}

function allowedStudent(s) {
  const { cls: c, me: m } = s;
  if (!c || c.ended || !m || m.status !== 'allowed') throw new Fail(403, 'You are not in a class.');
  return m;
}

// Nothing was heard from this student for a while. Their window joins again by itself.
async function lostStudent(s) {
  const { cls: c, me: m } = s;
  s.me = undefined;
  c.waiting.delete(m.pid);
  if (c.members.has(m.pid)) await removeMember(c, m, 'lost');
  m.status = 'lost';
}

// Does the host's screen arrive? '' = nothing to see now, away = the class window is minimised.
const SHARE = new Set(['off', 'on', 'still']), SEES = new Set(['', 'yes', 'wait', 'no', 'away']);
const checked = { at: 0, result: null };
const api = {
  async 'host/start'(s, b) {
    const old = classes.get(s.id);
    if (old) endClass(old, 'The host started a new class.');
    if (classes.size >= MAX_CLASSES) throw new Fail(503, 'Too many classes are running. Try again later.');
    const c = {
      room: `class-${rnd(9)}`, host: s.id, hostSession: s, hostPid: `h-${rnd(6)}`,
      hostName: cleanName(b.name) || 'Host', title: cleanName(b.title) || 'Live class',
      started: now(), waiting: new Map(), members: new Map(), banned: new Set(), sockets: new Map(), ended: '',
      chat: [], chatNumber: 0, recording: false,
      share: 'off', // what the host's window says: off | on | still (Windows gives it no new picture)
      approved: new Map(), // student ID -> who the host let in; for a way back after a lost connection
    };
    await livekit('CreateRoom', { name: c.room, empty_timeout: 300, max_participants: MAX_STUDENTS + 1 }, { roomCreate: true });
    classes.set(s.id, c);
    s.cls = c;
    log(`class ${c.room} started`);
    return { token: hostToken(c), title: c.title, max: MAX_STUDENTS, media: mediaLogin(c, c.hostPid) };
  },
  async 'host/allow'(s, b) {
    const c = hostClass(s);
    const m = c.waiting.get(b.pid);
    if (!m) throw new Fail(404, 'That student is no longer waiting.');
    if (c.members.size >= MAX_STUDENTS) throw new Fail(409, `The class is full (${MAX_STUDENTS} students).`);
    c.waiting.delete(m.pid);
    m.status = 'allowed';
    m.chatFrom = c.chatNumber; // sees what is written from now on
    c.members.set(m.pid, m);
    c.approved.set(m.id, m);
    return {};
  },
  async 'host/reject'(s, b) {
    const c = hostClass(s);
    const m = c.waiting.get(b.pid);
    if (m) { m.status = 'rejected'; c.waiting.delete(m.pid); }
    return {};
  },
  async 'host/mute'(s, b) {
    const c = hostClass(s);
    await muteMic(c, memberOf(c, b.pid).pid);
    return {};
  },
  // Off: the camera stops and the student cannot start it. On: the student may use
  // it again, and their window asks them, unless it was on when the host stopped it.
  async 'host/camera'(s, b) {
    const c = hostClass(s);
    const m = memberOf(c, b.pid);
    m.camera = !!b.on;
    m.declined = false;
    if (m.camera) m.ask++;
    await livekit('UpdateParticipant', { room: c.room, identity: m.pid, permission: {
      can_subscribe: true, can_publish: true, can_publish_data: false,
      can_publish_sources: ['MICROPHONE', ...(m.camera ? ['CAMERA'] : [])] } }, admin(c));
    return {};
  },
  async 'host/hand'(s, b) { const c = hostClass(s); memberOf(c, b.pid).hand = 0; return {}; },
  async 'host/photo'(s, b) {
    const c = hostClass(s);
    return { photo: (c.members.get(b.pid) || c.waiting.get(b.pid))?.photo || '' };
  },
  async 'host/recording'(s, b) { hostClass(s).recording = !!b.on; return {}; },
  async 'host/mute-all'(s) {
    const c = hostClass(s);
    await Promise.allSettled([...c.members.keys()].map((pid) => muteMic(c, pid)));
    return {};
  },
  async 'host/remove'(s, b) {
    const c = hostClass(s);
    const m = memberOf(c, b.pid);
    c.banned.add(m.id); c.approved.delete(m.id);
    await removeMember(c, m, 'removed');
    return {};
  },
  async 'host/end'(s) { endClass(hostClass(s), 'The host ended the class.'); return {}; },

  async 'student/join'(s, b) {
    const c = classes.get(cleanId(b.host));
    if (!c) throw new Fail(404, 'No class is running on this ID. Check the ID, or wait for the host to start.');
    if (c.host === s.id) throw new Fail(409, 'This is your own ID. Use "Start a class" to host.');
    if (c.banned.has(s.id)) throw new Fail(403, 'The host removed you from this class.');
    const name = cleanName(b.name);
    if (!name) throw new Fail(400, 'Enter your name.');
    if (c.waiting.size >= MAX_WAITING) throw new Fail(503, 'Too many people are waiting. Try again soon.');
    for (const m of [...c.waiting.values()]) if (m.id === s.id) c.waiting.delete(m.pid);
    for (const m of [...c.members.values()]) if (m.id === s.id) await removeMember(c, m, 'replaced');
    const m = { pid: `s-${rnd(6)}`, id: s.id, name, status: 'waiting', since: now(), photo: cleanPhoto(b.photo), camera: true, ask: 0, declined: false, hand: 0, chatFrom: 0, sees: '' };
    // The host already let this ID in, and the ID is proven at the login. So a student
    // who lost the connection comes back without a second question to the host.
    const before = c.approved.get(s.id);
    if (before && c.members.size < MAX_STUDENTS) {
      m.status = 'allowed'; m.camera = before.camera; m.chatFrom = before.chatFrom; m.hand = before.hand;
      c.members.set(m.pid, m); c.approved.set(s.id, m);
    } else c.waiting.set(m.pid, m);
    s.cls = c; s.me = m;
    return { title: c.title, hostName: c.hostName };
  },
  async 'student/leave'(s) {
    const { cls: c, me: m } = s;
    if (c && m) { c.waiting.delete(m.pid); if (c.approved.get(m.id) === m) c.approved.delete(m.id); if (c.members.has(m.pid)) await removeMember(c, m, 'left'); }
    s.cls = s.me = undefined;
    return {};
  },
  async 'student/hand'(s, b) { const m = allowedStudent(s); m.hand = b.up ? m.hand || now() : 0; return {}; },
  async 'student/no-camera'(s) { allowedStudent(s).declined = true; return {}; },
  async chat(s, b) {
    const c = s.cls;
    const host = c && !c.ended && c.hostSession === s;
    const m = host ? null : allowedStudent(s);
    const text = cleanText(b.text);
    if (!text) throw new Fail(400, 'Write a message first.');
    if (now() - (s.wrote || 0) < 700) throw new Fail(429, 'Please wait a moment before the next message.');
    s.wrote = now();
    c.chat.push({ n: ++c.chatNumber, from: host ? c.hostPid : m.pid, name: host ? c.hostName : m.name, host, text });
    if (c.chat.length > MAX_MESSAGES) c.chat.shift();
    return {};
  },
  // The window asks this before "Start class", so a server fault is seen early.
  async check(s) {
    if (now() - checked.at > 10e3) {
      checked.at = now();
      checked.result = livekit('ListRooms', {}, { roomList: true }).then(() => null, (e) => e);
    }
    const e = await checked.result;
    if (e) { checked.at = 0; throw new Fail(e.code || 503, e.message); }
    return { id: s.id, server: VERSION };
  },
  // Problems in the window are written to our log, so the owner can see the reason.
  async report(s, b) {
    s.reports = (s.reports || 0) + 1;
    if (s.reports <= 30) log(`WINDOW ${s.id} [${cleanName(b.step)}] ${String(b.text || '').replace(/[\p{C}]/gu, ' ').slice(0, 300)}`);
    return {};
  },
  // Polled every 2 seconds by both sides.
  async state(s, b) {
    const c = s.cls;
    if (!c) return { status: 'none' };
    if (c.ended) return { status: 'ended', reason: c.ended };
    if (c.hostSession === s) {
      if (SHARE.has(b.share)) c.share = b.share;
      const show = (m) => ({ sees: m.sees, pid: m.pid, id: m.id, name: m.name, since: m.since, photo: !!m.photo, camera: m.camera, declined: m.declined, hand: m.hand });
      return { status: 'hosting', clock: now() - c.started, chat: messagesAfter(c, b.chat), me: c.hostPid, waiting: [...c.waiting.values()].map(show), members: [...c.members.values()].map(show) };
    }
    const m = s.me;
    if (!m) return { status: 'lost' };
    if (SEES.has(b.sees)) m.sees = b.sees;
    const inside = m.status === 'allowed' && { clock: now() - c.started, share: c.share, others: [...c.members.values()].some((o) => o !== m && o.sees === 'yes'), chat: messagesAfter(c, b.chat, m.chatFrom), me: m.pid, camera: m.camera, ask: m.ask, hand: m.hand > 0, recording: c.recording };
    return { status: m.status, hostPid: c.hostPid, hostName: c.hostName, title: c.title, ...inside };
  },
  async token(s) {
    const { cls: c, me: m } = s;
    if (!c || c.ended) throw new Fail(410, 'The class has ended.');
    if (c.hostSession === s) return { token: hostToken(c), title: c.title, media: mediaLogin(c, c.hostPid) };
    if (m?.status !== 'allowed') throw new Fail(403, 'The host has not allowed you yet.');
    return { token: joinToken(c, m.pid, m.name, m), title: c.title, hostPid: c.hostPid, media: mediaLogin(c, m.pid) };
  },
};

setInterval(() => {
  const t = now();
  for (const [n, e] of nonces) if (e < t) nonces.delete(n);
  for (const [k, s] of sessions) {
    const idle = t - s.seen;
    const c = s.cls;
    if (c && !c.ended) {
      if (c.hostSession === s) { if (idle > HOST_GONE_MS) endClass(c, 'The host left the class.'); }
      else if (s.me && idle > STUDENT_GONE_MS) lostStudent(s).catch((e) => log(e.message));
    }
    if (idle > SESSION_MS) sessions.delete(k);
  }
  for (const c of classes.values()) if (t - c.started > MAX_CLASS_MS) endClass(c, 'The class reached its time limit.');
}, 5000).unref();

// ---- HTTP -----------------------------------------------------------------
const TYPES = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8', '.svg': 'image/svg+xml' };
const FILES = new Map([['/', 'index.html'], ['/app.js', 'app.js'], ['/style.css', 'style.css'], ['/livekit-client.umd.js', 'livekit-client.umd.js']]
  .map(([u, f]) => [u, { body: readFileSync(path.join(PUBLIC, f)), type: TYPES[path.extname(f)] }]));
const SECURE = {
  'x-content-type-options': 'nosniff', 'referrer-policy': 'no-referrer', 'cache-control': 'no-store', 'x-frame-options': 'DENY',
  'content-security-policy': "default-src 'self'; connect-src 'self' http://127.0.0.1:* ws://127.0.0.1:* ws://*.localhost:*; media-src 'self' blob: mediastream:; img-src 'self' data:; worker-src 'self' blob:; style-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
};

// Only the app's local bridge may talk to us. This stops a website in the
// user's normal browser from driving the class through the open local port.
// r1.localhost, r2.localhost... are the same PC. The window uses them to ask for
// the microphone again after someone pressed Block.
const localHost = (req) => /^(127\.0\.0\.1|r\d{1,3}\.localhost):\d{1,5}$/.test(req.headers.host || '');
const sameOrigin = (req) => !req.headers.origin || req.headers.origin === `http://${req.headers.host}`;

const hits = new Map(); // ip -> [count, windowStart]
function limited(ip) {
  const t = now();
  let h = hits.get(ip);
  if (!h || t - h[1] > 60e3) hits.set(ip, (h = [0, t]));
  if (hits.size > 5000) hits.clear();
  // A whole school can share one address, so this only stops floods.
  return ++h[0] > 3000;
}
async function body(req, max) {
  let n = 0; const parts = [];
  for await (const p of req) { n += p.length; if (n > max) throw new Fail(413, 'Too large'); parts.push(p); }
  try { const o = JSON.parse(Buffer.concat(parts).toString() || '{}'); return o && typeof o === 'object' ? o : {}; }
  catch { throw new Fail(400, 'Bad request'); }
}
async function handle(req, res) {
  const send = (code, obj) => res.writeHead(code, { ...SECURE, 'content-type': TYPES['.js'].replace('text/javascript', 'application/json') }).end(JSON.stringify(obj));
  try {
    if (!localHost(req) || !sameOrigin(req)) throw new Fail(403, 'Open Live Class from the ApnaDesk app.');
    if (limited(req.socket.remoteAddress)) throw new Fail(429, 'Too many requests. Wait a minute.');
    const url = new URL(req.url, 'http://x');
    if (req.method === 'GET') {
      if (url.pathname === '/api/challenge') {
        if (nonces.size > 5000) throw new Fail(503, 'Busy. Try again.');
        const nonce = randomBytes(32).toString('hex');
        nonces.set(nonce, now() + 120e3);
        return send(200, { nonce });
      }
      const f = FILES.get(url.pathname);
      if (!f) throw new Fail(404, 'Not found');
      return res.writeHead(200, { ...SECURE, 'content-type': f.type }).end(f.type.startsWith('text/html') ? f.body.toString().replace('{SERVER_VERSION}', VERSION) : f.body);
    }
    if (req.method !== 'POST' || !url.pathname.startsWith('/api/')) throw new Fail(404, 'Not found');
    const name = url.pathname.slice(5);
    const data = await body(req, name === 'student/join' ? 40000 : 8192); // a join may bring a photo
    if (name === 'login') return send(200, login(data));
    const s = sessions.get(req.headers['x-class-session']);
    if (!s) throw expired();
    if (!Object.hasOwn(api, name)) throw new Fail(404, 'Not found');
    s.seen = now();
    return send(200, await api[name](s, data));
  } catch (e) {
    if (!(e instanceof Fail)) log('error', e);
    else if (e.code !== 404 || req.method === 'POST') log(`refused ${req.url.split('?')[0]}: ${e.code} ${e.message}`);
    if (!res.headersSent) send(e.code >= 400 ? e.code : 500, { reason: e.reason, error: e instanceof Fail ? e.message : 'The class server had an error. Try again.' });
  }
}

// LiveKit signalling. The token is checked by LiveKit; here we also require
// that its owner is in the class right now, so a removed student cannot return.
function findMember(req) {
  try {
    const q = new URL(req.url, 'http://x').searchParams;
    const tok = q.get('access_token') || (req.headers.authorization || '').replace(/^Bearer /, '');
    const p = JSON.parse(Buffer.from(tok.split('.')[1], 'base64url').toString());
    for (const c of classes.values()) {
      if (c.room === p.video?.room && (p.sub === c.hostPid || c.members.has(p.sub))) return { c, pid: p.sub };
    }
  } catch { /* not a valid token */ }
  return null;
}
function upgrade(req, sock, head) {
  sock.on('error', () => {});
  const m = localHost(req) && sameOrigin(req) && /^\/rtc(\/|\?|$)/.test(req.url) && findMember(req);
  if (!m) return sock.end('HTTP/1.1 403 Forbidden\r\nconnection: close\r\n\r\n');
  const up = net.connect(Number(LK_URL.port || 80), LK_URL.hostname, () => {
    const h = [`${req.method} ${req.url} HTTP/1.1`];
    for (let i = 0; i < req.rawHeaders.length; i += 2) {
      if (!/^(host|origin|x-forwarded-)/i.test(req.rawHeaders[i])) h.push(`${req.rawHeaders[i]}: ${req.rawHeaders[i + 1]}`);
    }
    h.push(`host: ${LK_URL.host}`);
    up.write(h.join('\r\n') + '\r\n\r\n');
    up.write(head);
    up.pipe(sock).pipe(up);
  });
  const set = socketsOf(m.c, m.pid).add(sock);
  const done = () => { set.delete(sock); sock.destroy(); up.destroy(); };
  up.on('error', done).on('close', done);
  sock.on('close', done);
}
// The browser asks this when a connection fails, to explain why.
function validate(req, res) {
  if (!localHost(req) || !sameOrigin(req) || !findMember(req)) return res.writeHead(403, SECURE).end('not allowed');
  const r = http.request(LK_URL, { path: req.url, headers: { authorization: req.headers.authorization || '' } }, (u) => { res.writeHead(u.statusCode, SECURE); u.pipe(res); });
  r.on('error', () => res.writeHead(502, SECURE).end('unavailable'));
  r.end();
}

const onRequest = (req, res) => (req.method === 'GET' && /^\/rtc\/.*validate/.test(req.url) ? validate(req, res) : handle(req, res));
const web = http.createServer(onRequest).on('upgrade', upgrade);
web.keepAliveTimeout = 65e3;
if (!env.TLS_CERT && env.ALLOW_PLAIN !== '1') { console.error('Set TLS_CERT and TLS_KEY'); process.exit(1); }
const pass = splitter(web, relay);
// Notices within minutes when a laptop left the Wi-Fi without saying goodbye.
const incoming = (sock) => { sock.setKeepAlive?.(true, 30e3); pass(sock); };
const server = env.TLS_CERT
  ? tls.createServer({ cert: readFileSync(env.TLS_CERT), key: readFileSync(need('TLS_KEY')), minVersion: 'TLSv1.2', ALPNProtocols: ['http/1.1'] }, incoming)
  : net.createServer(incoming);
server.on('tlsClientError', () => {});
server.listen(PORT, env.BIND || '0.0.0.0', () => {
  log(`ApnaDesk Live Class ${VERSION} on port ${PORT}`);
  livekit('ListRooms', {}, { roomList: true }).then(() => log('LiveKit answers and the key is right.'), () => {});
  try { registeredKey('0'); log('hbbs database can be read.'); } catch (e) { log('PROBLEM M4: hbbs database:', e.message); }
});
