// Small TURN relay (RFC 8656, TCP to the browser, UDP to LiveKit).
//
// Many offices, hotels and security groups block LiveKit's own media ports.
// The class window can always reach port 7443, so sound and screen can travel
// through that same connection. This is not a general relay: it only serves
// people who are in a class now, and only talks to LiveKit on this server.
import { createHash, createHmac, randomBytes, timingSafeEqual } from 'node:crypto';
import dgram from 'node:dgram';
import os from 'node:os';

const MAGIC = 0x2112a442;
const REALM = 'apnadesk';
const LIFE = 600; // seconds
const MAX_PER_PERSON = 8;
const MAX_BACKLOG = 512 * 1024; // drop media instead of building up delay
const M = { BIND: 1, ALLOCATE: 3, REFRESH: 4, SEND: 6, DATA: 7, PERMISSION: 8, CHANNEL: 9 };
const A = { USER: 6, INTEGRITY: 8, ERROR: 9, CHANNEL: 0xc, LIFETIME: 0xd, PEER: 0x12, DATA: 0x13, REALM: 0x14, NONCE: 0x15, RELAYED: 0x16, TRANSPORT: 0x19, MAPPED: 0x20 };

const ip4 = (s) => s.split('.').reduce((n, b) => n * 256 + Number(b), 0) >>> 0;
const ipText = (n) => [n >>> 24, (n >>> 16) & 255, (n >>> 8) & 255, n & 255].join('.');
const v4 = () => Object.entries(os.networkInterfaces()).flatMap(([name, list]) => list.filter((a) => a.family === 'IPv4' && !a.internal).map((a) => ({ name, ...a })));
const isDocker = (name) => /^(docker|br-|veth)/.test(name);
function mainAddress() {
  const all = v4();
  return (all.find((a) => !isDocker(a.name)) || all[0])?.address || '127.0.0.1';
}

export function parsePorts(text) {
  return text.split(',').map((p) => p.trim().split('-').map(Number)).map(([a, b = a]) => [a, b]);
}

function attr(type, value) {
  const b = Buffer.alloc(4 + Math.ceil(value.length / 4) * 4);
  b.writeUInt16BE(type, 0); b.writeUInt16BE(value.length, 2); value.copy(b, 4);
  return b;
}
function address(type, host, port) {
  const v = Buffer.alloc(8);
  v[1] = 1; v.writeUInt16BE(port ^ (MAGIC >>> 16), 2); v.writeUInt32BE((ip4(host) ^ MAGIC) >>> 0, 4);
  return attr(type, v);
}
const u32 = (n) => { const b = Buffer.alloc(4); b.writeUInt32BE(n); return b; };

function readMessage(buf) {
  const t = buf.readUInt16BE(0);
  const attrs = new Map();
  let i = 20, integrityAt = 0;
  while (i + 4 <= buf.length) {
    const type = buf.readUInt16BE(i), len = buf.readUInt16BE(i + 2);
    if (i + 4 + len > buf.length) return null;
    if (!attrs.has(type)) attrs.set(type, buf.subarray(i + 4, i + 4 + len));
    if (type === A.INTEGRITY) { integrityAt = i; break; }
    i += 4 + Math.ceil(len / 4) * 4;
  }
  return {
    method: (t & 0xf) | ((t & 0xe0) >> 1) | ((t & 0x3e00) >> 2), cls: ((t & 0x10) >> 4) | ((t & 0x100) >> 7),
    tid: buf.subarray(4, 20), attrs, integrityAt, buf,
  };
}
function peerOf(v) {
  if (!v || v.length < 8 || v[1] !== 1) return null; // IPv4 only
  return { port: v.readUInt16BE(2) ^ (MAGIC >>> 16), host: ipText((v.readUInt32BE(4) ^ MAGIC) >>> 0) };
}

/**
 * person(user) returns an object that owns the sockets ({ add, delete }) while
 * that person is in a class, or null.
 */
export function createRelay({ secret, ports, person, log }) {
  const perUser = new Map();
  const password = (user) => createHmac('sha256', secret).update(`apnadesk-relay\0${user}`).digest('base64url');
  const allowedPort = (p) => ports.some(([a, b]) => p >= a && p <= b);

  // Everything goes to this server, whatever public address LiveKit announced.
  function target(host) {
    const n = ip4(host);
    for (const a of v4()) {
      if (a.address === host) return host;
      const mask = ip4(a.netmask);
      if (isDocker(a.name) && ((n & mask) >>> 0) === ((ip4(a.address) & mask) >>> 0)) return host;
    }
    return mainAddress();
  }

  function serve(sock) {
    const nonce = randomBytes(16).toString('hex');
    let pending = Buffer.alloc(0), relay = null, user = '', key = null, owner = null, expires = 0;
    const channels = new Map(); // number -> peer
    const byPeer = new Map();   // "host:port" as sent on the wire -> { host, port, channel }
    const permits = new Map();  // host -> expiry
    const close = () => sock.destroy();
    const timer = setInterval(() => { if (Date.now() > expires || (user && !person(user))) close(); }, 5000);
    expires = Date.now() + 20e3;
    sock.on('error', () => {}).on('close', () => {
      clearInterval(timer);
      relay?.close(); relay = null;
      if (owner) { owner.delete(sock); const n = (perUser.get(user) || 1) - 1; if (n) perUser.set(user, n); else perUser.delete(user); }
    });

    function write(b) { if (!sock.destroyed) sock.write(b); }
    function reply(m, ok, attrs, sign = true) {
      const type = ((m.method & 0xf80) << 2) | ((m.method & 0x70) << 1) | (m.method & 0xf) | (ok ? 0x100 : 0x110);
      let body = Buffer.concat(attrs);
      const head = Buffer.alloc(20);
      head.writeUInt16BE(type, 0); m.tid.copy(head, 4);
      if (sign && key) {
        head.writeUInt16BE(body.length + 24, 2);
        body = Buffer.concat([body, attr(A.INTEGRITY, createHmac('sha1', key).update(head).update(body).digest())]);
      }
      head.writeUInt16BE(body.length, 2);
      write(Buffer.concat([head, body]));
    }
    function fail(m, code, text, extra = []) {
      reply(m, false, [attr(A.ERROR, Buffer.concat([Buffer.from([0, 0, Math.floor(code / 100), code % 100]), Buffer.from(text)])), ...extra], false);
    }
    const challenge = (m) => fail(m, 401, 'Unauthorized', [attr(A.REALM, Buffer.from(REALM)), attr(A.NONCE, Buffer.from(nonce))]);

    function authorised(m) {
      const mac = m.attrs.get(A.INTEGRITY), u = m.attrs.get(A.USER)?.toString();
      if (!mac || !u || m.attrs.get(A.NONCE)?.toString() !== nonce || (user && u !== user) || !person(u)) return false;
      const k = createHash('md5').update(`${u}:${REALM}:${password(u)}`).digest();
      const signed = Buffer.from(m.buf.subarray(0, m.integrityAt));
      signed.writeUInt16BE(m.integrityAt - 20 + 24, 2);
      const good = createHmac('sha1', k).update(signed).digest();
      if (mac.length !== 20 || !timingSafeEqual(good, mac)) return false;
      if (!user) { user = u; key = k; }
      return true;
    }

    function allocate(m) {
      if (relay) return fail(m, 437, 'Allocation Mismatch');
      if (m.attrs.get(A.TRANSPORT)?.[0] !== 17) return fail(m, 442, 'Unsupported Transport');
      if ((perUser.get(user) || 0) >= MAX_PER_PERSON) return fail(m, 486, 'Allocation Quota Reached');
      perUser.set(user, (perUser.get(user) || 0) + 1);
      owner = person(user); owner.add(sock);
      relay = dgram.createSocket({ type: 'udp4', recvBufferSize: 1 << 20 });
      relay.on('error', (e) => { log('relay:', e.message); close(); });
      relay.on('message', (data, from) => {
        const p = byPeer.get(`${from.address}:${from.port}`);
        if (!p || sock.writableLength > MAX_BACKLOG) return;
        if (p.channel) {
          const b = Buffer.alloc(4 + Math.ceil(data.length / 4) * 4);
          b.writeUInt16BE(p.channel, 0); b.writeUInt16BE(data.length, 2); data.copy(b, 4);
          return write(b);
        }
        const body = Buffer.concat([address(A.PEER, p.host, p.port), attr(A.DATA, data)]);
        const head = Buffer.alloc(20);
        head.writeUInt16BE(0x0017, 0); head.writeUInt16BE(body.length, 2); head.writeUInt32BE(MAGIC, 4); randomBytes(12).copy(head, 8);
        write(Buffer.concat([head, body]));
      });
      relay.bind(0, () => {
        if (!relay) return;
        expires = Date.now() + LIFE * 1000;
        reply(m, true, [address(A.RELAYED, mainAddress(), relay.address().port), address(A.MAPPED, '127.0.0.1', sock.remotePort || 1), attr(A.LIFETIME, u32(LIFE))]);
      });
    }
    function peer(p) {
      const host = target(p.host), id = `${host}:${p.port}`;
      const old = byPeer.get(id);
      if (old) return old;
      if (byPeer.size > 64) byPeer.clear();
      const e = { ...p, to: host, channel: 0 };
      byPeer.set(id, e);
      return e;
    }
    const ok = (p) => p && allowedPort(p.port) && permits.get(p.host) > Date.now();
    const send = (p, data) => relay?.send(data, p.port, p.to, () => {});

    function onMessage(buf) {
      const m = readMessage(buf);
      if (!m) return close();
      if (m.cls === 1) {
        const p = peerOf(m.attrs.get(A.PEER)), d = m.attrs.get(A.DATA);
        if (m.method === M.SEND && relay && d && ok(p)) send(peer(p), d);
        return;
      }
      if (m.cls !== 0) return;
      if (m.method === M.BIND) return reply(m, true, [address(A.MAPPED, '127.0.0.1', sock.remotePort || 1)], false);
      if (!authorised(m)) return challenge(m);
      if (m.method === M.ALLOCATE) return allocate(m);
      if (!relay) return fail(m, 437, 'Allocation Mismatch');
      if (m.method === M.REFRESH) {
        const life = m.attrs.get(A.LIFETIME)?.readUInt32BE(0) === 0 ? 0 : LIFE;
        reply(m, true, [attr(A.LIFETIME, u32(life))]);
        if (!life) return sock.end();
        expires = Date.now() + life * 1000;
        return;
      }
      const p = peerOf(m.attrs.get(A.PEER));
      if (!p) return fail(m, 443, 'Peer Address Family Mismatch');
      if (m.method === M.PERMISSION) {
        if (permits.size > 64) permits.clear();
        permits.set(p.host, Date.now() + 310e3);
        return reply(m, true, []);
      }
      if (m.method === M.CHANNEL) {
        const n = m.attrs.get(A.CHANNEL)?.readUInt16BE(0) || 0;
        if (n < 0x4000 || n > 0x4fff || !allowedPort(p.port)) return fail(m, 403, 'Forbidden');
        permits.set(p.host, Date.now() + 610e3);
        const e = peer(p);
        e.channel = n; channels.set(n, e);
        return reply(m, true, []);
      }
      fail(m, 400, 'Bad Request');
    }

    sock.on('data', (chunk) => {
      pending = pending.length ? Buffer.concat([pending, chunk]) : chunk;
      while (pending.length >= 4) {
        const len = pending.readUInt16BE(2);
        if (pending[0] >= 0x40 && pending[0] < 0x50) {
          const total = 4 + Math.ceil(len / 4) * 4;
          if (pending.length < total) return;
          const e = channels.get(pending.readUInt16BE(0));
          if (e && ok(e)) send(e, pending.subarray(4, 4 + len));
          pending = pending.subarray(total);
        } else if (pending[0] < 4) {
          if (pending.length < 20 + len) return;
          const one = pending.subarray(0, 20 + len);
          pending = pending.subarray(20 + len);
          if (one.readUInt32BE(4) !== MAGIC) return close();
          onMessage(one);
          if (sock.destroyed) return;
        } else return close();
      }
    });
  }
  return { serve, password };
}

/** One port for two things: web traffic goes to `web`, relay traffic to `relay`. */
export function splitter(web, relay) {
  return (sock) => {
    sock.on('error', () => {});
    const quiet = setTimeout(() => sock.destroy(), 75e3);
    sock.once('close', () => clearTimeout(quiet));
    sock.once('readable', function first() {
      const chunk = sock.read();
      if (!chunk) { if (!sock.destroyed && !sock.readableEnded) sock.once('readable', first); return; }
      clearTimeout(quiet);
      sock.setNoDelay?.(true);
      sock.unshift(chunk);
      if (chunk[0] < 4) relay.serve(sock); else web.emit('connection', sock);
    });
  };
}
