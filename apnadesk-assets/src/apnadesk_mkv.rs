//! ApnaDesk: writes a recording with picture and sound into one file.
//!
//! VP8, VP9 and AV1 go to .webm, H.264 and H.265 to .mkv. Sound is Opus. Both
//! play in the Windows media player, VLC and browsers. Finished parts are
//! written every two seconds, so a crash loses only the end.

use std::{
    fs::File,
    io::{self, Seek, SeekFrom, Write},
    time::{Duration, Instant},
};

const VIDEO: u8 = 1;
const AUDIO: u8 = 2;
const CLUSTER_MS: i64 = 2_000;
const HEAD_SPACE: usize = 128;
/// Opus sound starts this many samples (at 48 kHz) late; players skip them.
pub const OPUS_PRE_SKIP: u16 = 312;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Codec {
    Vp8,
    Vp9,
    Av1,
    H264,
    H265,
}

impl Codec {
    fn id(self) -> &'static str {
        match self {
            Codec::Vp8 => "V_VP8",
            Codec::Vp9 => "V_VP9",
            Codec::Av1 => "V_AV1",
            Codec::H264 => "V_MPEG4/ISO/AVC",
            Codec::H265 => "V_MPEGH/ISO/HEVC",
        }
    }
    fn is_webm(self) -> bool {
        matches!(self, Codec::Vp8 | Codec::Vp9 | Codec::Av1)
    }
}

// ---- EBML ------------------------------------------------------------------
fn put_id(out: &mut Vec<u8>, id: u32) {
    let skip = id.leading_zeros() as usize / 8;
    out.extend_from_slice(&id.to_be_bytes()[skip..]);
}
/// Always 8 bytes, so that a size can be filled in later.
fn size8(n: u64) -> [u8; 8] {
    (n | 1 << 56).to_be_bytes()
}
fn put(out: &mut Vec<u8>, id: u32, data: &[u8]) {
    put_id(out, id);
    if data.len() < 127 {
        out.push(0x80 | data.len() as u8);
    } else {
        out.extend_from_slice(&size8(data.len() as u64));
    }
    out.extend_from_slice(data);
}
fn put_uint(out: &mut Vec<u8>, id: u32, n: u64) {
    let skip = (n.leading_zeros() as usize / 8).min(7);
    put(out, id, &n.to_be_bytes()[skip..]);
}
fn put_float(out: &mut Vec<u8>, id: u32, n: f64) {
    put(out, id, &n.to_be_bytes());
}

// ---- H.264 and H.265 -------------------------------------------------------
/// Splits "00 00 01" separated data into its units.
fn units(data: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= data.len() {
        if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
            starts.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    (0..starts.len())
        .map(|k| {
            let mut end = starts.get(k + 1).map_or(data.len(), |n| n - 3);
            while end > starts[k] && data[end - 1] == 0 {
                end -= 1; // the zeros belong to the next start code
            }
            &data[starts[k]..end]
        })
        .filter(|u| !u.is_empty())
        .collect()
}
fn with_lengths(units: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    for u in units {
        out.extend_from_slice(&(u.len() as u32).to_be_bytes());
        out.extend_from_slice(u);
    }
    out
}
fn avc_config(units: &[&[u8]]) -> Option<Vec<u8>> {
    let pick = |t: u8| units.iter().filter(move |u| u[0] & 0x1f == t);
    let sps = pick(7).next().filter(|s| s.len() >= 4)?;
    let pps: Vec<_> = pick(8).collect();
    if pps.is_empty() {
        return None;
    }
    let mut c = vec![1, sps[1], sps[2], sps[3], 0xff, 0xe1];
    c.extend_from_slice(&(sps.len() as u16).to_be_bytes());
    c.extend_from_slice(sps);
    c.push(pps.len() as u8);
    for p in pps {
        c.extend_from_slice(&(p.len() as u16).to_be_bytes());
        c.extend_from_slice(p);
    }
    Some(c)
}
fn hevc_config(units: &[&[u8]]) -> Option<Vec<u8>> {
    let pick = |t: u8| -> Vec<&[u8]> {
        units
            .iter()
            .filter(|u| u.len() > 2 && (u[0] >> 1) & 0x3f == t)
            .copied()
            .collect()
    };
    let (vps, sps, pps) = (pick(32), pick(33), pick(34));
    if vps.is_empty() || sps.is_empty() || pps.is_empty() {
        return None;
    }
    // Profile, tier and level: 12 bytes after the first 3, without escape bytes.
    let mut raw = Vec::new();
    let mut zeros = 0;
    for &b in sps[0] {
        if zeros >= 2 && b == 3 {
            zeros = 0;
            continue;
        }
        zeros = if b == 0 { zeros + 1 } else { 0 };
        raw.push(b);
    }
    let sublayers = (raw.get(2)? >> 1) & 7;
    let profile = raw.get(3..15)?;
    let chroma = match profile[0] & 0x1f {
        1 | 2 | 3 => 1, // Main profiles are 4:2:0
        _ => 3,
    };
    let depth = if profile[0] & 0x1f == 2 { 2 } else { 0 };
    let mut c = vec![1];
    c.extend_from_slice(profile);
    c.extend_from_slice(&[0xf0, 0, 0xfc, 0xfc | chroma, 0xf8 | depth, 0xf8 | depth, 0, 0]);
    c.push((sublayers + 1) << 3 | 4 | 3);
    c.push(3);
    for (t, list) in [(32u8, vps), (33, sps), (34, pps)] {
        c.push(0x80 | t);
        c.extend_from_slice(&(list.len() as u16).to_be_bytes());
        for u in list {
            c.extend_from_slice(&(u.len() as u16).to_be_bytes());
            c.extend_from_slice(u);
        }
    }
    Some(c)
}

// ---- AV1 -------------------------------------------------------------------
/// (type, whole unit, payload) for each unit.
fn obus(mut d: &[u8]) -> Vec<(u8, &[u8], &[u8])> {
    let mut out = Vec::new();
    while !d.is_empty() {
        let (kind, ext, sized) = ((d[0] >> 3) & 15, d[0] & 4 != 0, d[0] & 2 != 0);
        let mut at = 1 + ext as usize;
        let mut len = d.len().saturating_sub(at);
        if sized {
            let (mut n, mut shift) = (0usize, 0);
            while let Some(&b) = d.get(at) {
                at += 1;
                n |= ((b & 0x7f) as usize) << shift;
                shift += 7;
                if b & 0x80 == 0 || shift > 28 {
                    break;
                }
            }
            len = n;
        }
        let end = at.saturating_add(len);
        if end > d.len() {
            break;
        }
        out.push((kind, &d[..end], &d[at..end]));
        d = &d[end..];
    }
    out
}

// ---- the file --------------------------------------------------------------
pub struct Mkv {
    file: File,
    codec: Codec,
    width: usize,
    height: usize,
    /// Set by the first full picture; times in the file count from here.
    start: Option<Instant>,
    segment: u64,
    info: u64,
    tracks: u64,
    duration_at: u64,
    cluster: Vec<u8>,
    cluster_ms: i64,
    cues: Vec<(i64, u64)>,
    last_ms: [i64; 2],
    /// Sender clock -> file time.
    clock: Option<(i64, i64)>,
    heard: bool,
    broken: bool,
}

impl Mkv {
    pub fn new(path: &str, codec: Codec, width: usize, height: usize) -> io::Result<Self> {
        Ok(Self {
            file: File::create(path)?,
            codec,
            width,
            height,
            start: None,
            segment: 0,
            info: 0,
            tracks: 0,
            duration_at: 0,
            cluster: Vec::new(),
            cluster_ms: -1,
            cues: Vec::new(),
            last_ms: [-1, -1],
            clock: None,
            heard: false,
            broken: false,
        })
    }

    fn header(&mut self, private: Option<Vec<u8>>) -> io::Result<()> {
        let mut h = Vec::new();
        let mut e = Vec::new();
        put_uint(&mut e, 0x4286, 1);
        put_uint(&mut e, 0x42f7, 1);
        put_uint(&mut e, 0x42f2, 4);
        put_uint(&mut e, 0x42f3, 8);
        put(&mut e, 0x4282, if self.codec.is_webm() { b"webm" } else { b"matroska" });
        put_uint(&mut e, 0x4287, 4);
        put_uint(&mut e, 0x4285, 2);
        put(&mut h, 0x1a45dfa3, &e);
        put_id(&mut h, 0x18538067);
        h.extend_from_slice(&[1, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]); // size not known yet
        self.segment = h.len() as u64;
        // Room for the table of contents, written at the end.
        put(&mut h, 0xec, &vec![0; HEAD_SPACE - 2]);

        self.info = h.len() as u64 - self.segment;
        let mut i = Vec::new();
        put_uint(&mut i, 0x2ad7b1, 1_000_000);
        put(&mut i, 0x4d80, b"ApnaDesk");
        put(&mut i, 0x5741, b"ApnaDesk");
        put_float(&mut i, 0x4489, 0.0);
        put(&mut h, 0x1549a966, &i);
        self.duration_at = h.len() as u64 - 8;

        self.tracks = h.len() as u64 - self.segment;
        let mut v = Vec::new();
        put_uint(&mut v, 0xd7, VIDEO as _);
        put_uint(&mut v, 0x73c5, VIDEO as _);
        put_uint(&mut v, 0x83, 1);
        put_uint(&mut v, 0x9c, 0);
        put(&mut v, 0x86, self.codec.id().as_bytes());
        if let Some(p) = private {
            put(&mut v, 0x63a2, &p);
        }
        let mut s = Vec::new();
        put_uint(&mut s, 0xb0, self.width as _);
        put_uint(&mut s, 0xba, self.height as _);
        put(&mut v, 0xe0, &s);

        let mut a = Vec::new();
        put_uint(&mut a, 0xd7, AUDIO as _);
        put_uint(&mut a, 0x73c5, AUDIO as _);
        put_uint(&mut a, 0x83, 2);
        put_uint(&mut a, 0x9c, 0);
        put(&mut a, 0x86, b"A_OPUS");
        let mut head = b"OpusHead\x01\x01".to_vec();
        head.extend_from_slice(&OPUS_PRE_SKIP.to_le_bytes());
        head.extend_from_slice(&48_000u32.to_le_bytes());
        head.extend_from_slice(&[0, 0, 0]);
        put(&mut a, 0x63a2, &head);
        put_uint(&mut a, 0x56aa, OPUS_PRE_SKIP as u64 * 1_000_000 / 48);
        put_uint(&mut a, 0x56bb, 80_000_000);
        let mut s = Vec::new();
        put_float(&mut s, 0xb5, 48_000.0);
        put_uint(&mut s, 0x9f, 1);
        put(&mut a, 0xe1, &s);

        let mut t = Vec::new();
        put(&mut t, 0xae, &v);
        put(&mut t, 0xae, &a);
        put(&mut h, 0x1654ae6b, &t);
        self.file.write_all(&h)
    }

    fn flush_cluster(&mut self) -> io::Result<()> {
        if self.cluster.is_empty() {
            return Ok(());
        }
        let mut c = Vec::with_capacity(self.cluster.len() + 32);
        put_uint(&mut c, 0xe7, self.cluster_ms as _);
        c.append(&mut self.cluster);
        let mut out = Vec::with_capacity(c.len() + 12);
        put(&mut out, 0x1f43b675, &c);
        self.file.write_all(&out)
    }

    fn block(&mut self, track: u8, ms: i64, key: bool, data: &[u8]) -> io::Result<()> {
        // Players want times that never go back within a track.
        let last = &mut self.last_ms[track as usize - 1];
        let ms = ms.max(*last + 1).max(0);
        *last = ms;
        let age = ms - self.cluster_ms;
        if self.cluster.is_empty()
            || age >= CLUSTER_MS
            || (key && track == VIDEO && age > 0)
            || age < -30_000
        {
            self.flush_cluster()?;
            self.cluster_ms = ms;
        }
        if key && track == VIDEO {
            let at = self.file.stream_position()? - self.segment;
            self.cues.push((ms, at));
        }
        let mut b = vec![0x80 | track];
        b.extend_from_slice(&((ms - self.cluster_ms) as i16).to_be_bytes());
        b.push(if key { 0x80 } else { 0 });
        b.extend_from_slice(data);
        put(&mut self.cluster, 0xa3, &b);
        Ok(())
    }

    /// `pts` is the sender's clock in ms. It can jump when the sender restarts
    /// its encoder; then the arrival time takes over and the file goes on.
    fn video_ms(&mut self, pts: i64, now: i64) -> i64 {
        if let Some((from, to)) = self.clock {
            let ms = to + pts - from;
            if ms > self.last_ms[0] && (ms - now).abs() < 500 {
                return ms;
            }
        }
        self.clock = Some((pts, now));
        now
    }

    /// Returns false until the first full picture arrived, and after an error.
    pub fn video(&mut self, data: &[u8], pts: i64, key: bool, at: Instant) -> bool {
        if self.broken || (self.start.is_none() && !key) {
            return false;
        }
        let (body, private) = match self.codec {
            Codec::H264 | Codec::H265 => {
                let u = units(data);
                if u.is_empty() {
                    return false;
                }
                let private = if self.start.is_some() {
                    None
                } else if self.codec == Codec::H264 {
                    avc_config(&u)
                } else {
                    hevc_config(&u)
                };
                if self.start.is_none() && private.is_none() {
                    return false; // a picture without its settings cannot be shown
                }
                (with_lengths(&u), private)
            }
            Codec::Av1 => {
                let all = obus(data);
                let private = all.iter().find(|o| o.0 == 1 && !o.2.is_empty()).map(|o| {
                    let profile = o.2[0] >> 5;
                    let color = if profile == 1 { 0 } else { 0x0c };
                    let mut p = vec![0x81, profile << 5 | 8, color, 0];
                    p.extend_from_slice(o.1);
                    p
                });
                // Time marks (type 2) are not allowed inside this container.
                let body = all.iter().filter(|o| o.0 != 2).flat_map(|o| o.1.iter().copied());
                (body.collect(), private)
            }
            _ => (data.to_vec(), None),
        };
        let start = *self.start.get_or_insert(at);
        let first = self.segment == 0;
        let result = (|| {
            if first {
                self.header(private)?;
            }
            let ms = self.video_ms(pts, at.saturating_duration_since(start).as_millis() as _);
            self.block(VIDEO, ms, key, &body)
        })();
        self.broken = result.is_err();
        !self.broken
    }

    /// One Opus packet. `at` is when its sound began.
    pub fn audio(&mut self, data: &[u8], at: Instant, heard: bool) {
        let Some(start) = self.start else {
            return;
        };
        let Some(age) = at.checked_duration_since(start) else {
            return;
        };
        if self.broken {
            return;
        }
        self.heard |= heard;
        self.broken = self.block(AUDIO, age.as_millis() as _, true, data).is_err();
    }

    /// Did anyone speak, or did any sound play?
    pub fn heard(&self) -> bool {
        self.heard
    }

    pub fn finish(&mut self, now: Instant) -> io::Result<()> {
        let Some(start) = self.start else {
            return Ok(());
        };
        self.flush_cluster()?;
        let cues_at = self.file.stream_position()? - self.segment;
        let mut cues = Vec::new();
        for (ms, at) in &self.cues {
            let (mut p, mut t) = (Vec::new(), Vec::new());
            put_uint(&mut p, 0xb3, *ms as _);
            put_uint(&mut t, 0xf7, VIDEO as _);
            put_uint(&mut t, 0xf1, *at);
            put(&mut p, 0xb7, &t);
            put(&mut cues, 0xbb, &p);
        }
        let mut out = Vec::new();
        put(&mut out, 0x1c53bb6b, &cues);
        self.file.write_all(&out)?;
        let end = self.file.stream_position()?;

        let mut seek = Vec::new();
        for (id, at) in [(0x1549a966u32, self.info), (0x1654ae6b, self.tracks), (0x1c53bb6b, cues_at)] {
            let mut s = Vec::new();
            put(&mut s, 0x53ab, &id.to_be_bytes());
            put_uint(&mut s, 0x53ac, at);
            put(&mut seek, 0x4dbb, &s);
        }
        let mut head = Vec::new();
        put(&mut head, 0x114d9b74, &seek);
        let rest = HEAD_SPACE - head.len();
        put_id(&mut head, 0xec);
        head.push(0x80 | (rest - 2) as u8);
        head.resize(HEAD_SPACE, 0);
        self.file.seek(SeekFrom::Start(self.segment))?;
        self.file.write_all(&head)?;
        self.file.seek(SeekFrom::Start(self.segment - 8))?;
        self.file.write_all(&size8(end - self.segment))?;
        let long = now.saturating_duration_since(start).max(Duration::from_millis(1));
        self.file.seek(SeekFrom::Start(self.duration_at))?;
        self.file.write_all(&(long.as_secs_f64() * 1000.0).to_be_bytes())?;
        self.file.sync_all()
    }
}
