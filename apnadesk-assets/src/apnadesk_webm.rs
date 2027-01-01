//! Browsers write WebM as an endless stream: no length and no index, so a player
//! cannot jump to minute 40. This copies such a file and adds both.

use std::{
    fs::File,
    io::{BufReader, BufWriter, Error, ErrorKind, Read, Result, Seek, SeekFrom, Write},
    path::Path,
};

const EBML: u32 = 0x1A45_DFA3;
const SEGMENT: u32 = 0x1853_8067;
const INFO: u32 = 0x1549_A966;
const TRACKS: u32 = 0x1654_AE6B;
const CLUSTER: u32 = 0x1F43_B675;
const CUES: u32 = 0x1C53_BB6B;
const TIMECODE: u32 = 0xE7;
const SIMPLE_BLOCK: u32 = 0xA3;
const BLOCK_GROUP: u32 = 0xA0;
const TRACK: u32 = 0xAE;
const UNKNOWN: u64 = u64::MAX;
const MAX_ELEMENT: u64 = 64 << 20;
/// Kept free at the start for the list of parts, which is written last.
const HEAD: usize = 90;

fn bad(text: &str) -> Error {
    Error::new(ErrorKind::InvalidData, text.to_owned())
}

/// `None` at the end of the file, also when it ends inside a number.
fn number(r: &mut impl Read, keep_marker: bool) -> Result<Option<(u64, usize)>> {
    let mut first = [0u8];
    if r.read(&mut first)? == 0 || first[0] == 0 {
        return Ok(None);
    }
    let len = first[0].leading_zeros() as usize + 1;
    let mut rest = [0u8; 7];
    if r.read_exact(&mut rest[..len - 1]).is_err() {
        return Ok(None);
    }
    let marker = 1u64 << (8 - len);
    let mut v = first[0] as u64;
    if !keep_marker {
        v &= marker - 1;
    }
    let mut full = !keep_marker && v == marker - 1;
    for b in &rest[..len - 1] {
        v = v << 8 | *b as u64;
        full &= *b == 0xFF;
    }
    Ok(Some((if full { UNKNOWN } else { v }, len)))
}

fn header(r: &mut impl Read) -> Result<Option<(u32, u64)>> {
    let Some((id, len)) = number(r, true)? else {
        return Ok(None);
    };
    if len > 4 {
        return Err(bad("wrong element"));
    }
    Ok(number(r, false)?.map(|(size, _)| (id as u32, size)))
}

/// `None` when the file ends before the element does.
fn body(r: &mut impl Read, size: u64) -> Result<Option<Vec<u8>>> {
    if size > MAX_ELEMENT {
        return Err(bad("element too large"));
    }
    let mut buf = Vec::new();
    r.take(size).read_to_end(&mut buf)?;
    Ok((buf.len() as u64 == size).then_some(buf))
}

fn put_id(out: &mut Vec<u8>, id: u32) {
    let bytes = id.to_be_bytes();
    out.extend(&bytes[bytes.iter().position(|b| *b != 0).unwrap_or(3)..]);
}

/// An element with a size of 8 bytes, which fits everything.
fn element(id: u32, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 12);
    put_id(&mut out, id);
    out.extend((data.len() as u64 | 1 << 56).to_be_bytes());
    out.extend(data);
    out
}

fn uint(id: u32, v: u64) -> Vec<u8> {
    element(id, &v.to_be_bytes())
}

fn as_uint(data: &[u8]) -> u64 {
    data.iter().take(8).fold(0, |v, b| v << 8 | *b as u64)
}

/// (child id, its data) of an element that is in memory.
fn children(mut data: &[u8]) -> Vec<(u32, Vec<u8>)> {
    let mut all = Vec::new();
    while let Ok(Some((id, size))) = header(&mut data) {
        match body(&mut data, size) {
            Ok(Some(b)) => all.push((id, b)),
            _ => break,
        }
    }
    all
}

fn video_track(tracks: &[u8]) -> Option<u64> {
    children(tracks).into_iter().filter(|(id, _)| *id == TRACK).find_map(|(_, t)| {
        let parts = children(&t);
        let get = |id| parts.iter().find(|(i, _)| *i == id).map(|(_, d)| as_uint(d));
        (get(0x83) == Some(1)).then(|| get(0xD7)).flatten()
    })
}

/// (track, time in the cluster, key frame) of a block.
fn block(mut data: &[u8]) -> Option<(u64, i16, bool)> {
    let (track, _) = number(&mut data, false).ok()??;
    let head = data.get(..3)?;
    Some((track, i16::from_be_bytes([head[0], head[1]]), head[2] & 0x80 != 0))
}

#[derive(Default)]
struct Cluster {
    time: u64,
    data: Vec<u8>,
    key_at: Option<u64>,
}

struct Writer {
    out: BufWriter<File>,
    at: u64,
    /// Where the segment's data begins. All positions in the index count from it.
    base: u64,
    video: Option<u64>,
    end: u64,
    cues: Vec<(u64, u64)>,
}

impl Writer {
    fn put(&mut self, data: &[u8]) -> Result<u64> {
        let at = self.at - self.base;
        self.out.write_all(data)?;
        self.at += data.len() as u64;
        Ok(at)
    }

    fn add(&mut self, c: &mut Cluster, id: u32, data: &[u8]) {
        let info = match id {
            TIMECODE => {
                c.time = as_uint(data);
                None
            }
            SIMPLE_BLOCK => block(data),
            BLOCK_GROUP => children(data)
                .iter()
                .find(|(i, _)| *i == 0xA1)
                .and_then(|(_, d)| block(d)),
            _ => None,
        };
        if let Some((track, time, key)) = info {
            let time = c.time.saturating_add_signed(time as i64);
            self.end = self.end.max(time);
            if (Some(track) == self.video && key) || self.video.is_none() {
                c.key_at.get_or_insert(time);
            }
        }
        c.data.extend(element(id, data));
    }

    fn close(&mut self, c: Option<Cluster>) -> Result<()> {
        if let Some(c) = c.filter(|c| !c.data.is_empty()) {
            let at = self.put(&element(CLUSTER, &c.data))?;
            if let Some(time) = c.key_at {
                self.cues.push((time, at));
            }
        }
        Ok(())
    }
}

pub fn finish(from: &Path, to: &Path) -> Result<()> {
    let mut r = BufReader::new(File::open(from)?);
    let mut w = Writer {
        out: BufWriter::new(File::create(to)?),
        at: 0,
        base: 0,
        video: None,
        end: 0,
        cues: Vec::new(),
    };
    match header(&mut r)? {
        Some((EBML, size)) => {
            let head = body(&mut r, size)?.ok_or_else(|| bad("no header"))?;
            w.put(&element(EBML, &head))?;
        }
        _ => return Err(bad("not a WebM file")),
    }
    if !matches!(header(&mut r)?, Some((SEGMENT, _))) {
        return Err(bad("no segment"));
    }
    w.put(&element(SEGMENT, &[]))?;
    w.base = w.at;
    w.put(&element(0xEC, &[0; HEAD]))?; // empty space
    let info = |end: f64| {
        let parts = [
            uint(0x2AD7B1, 1_000_000), // times are in milliseconds
            element(0x4489, &end.to_be_bytes()),
            element(0x4D80, b"ApnaDesk"),
            element(0x5741, b"ApnaDesk"),
        ];
        element(INFO, &parts.concat())
    };
    let info_at = w.put(&info(0.0))?;
    let mut tracks_at = None;
    let mut cluster: Option<Cluster> = None;
    // The browser may not write the size of a cluster, so its parts are read as if
    // they stood next to it.
    while let Some((id, size)) = header(&mut r)? {
        if id == CLUSTER {
            w.close(cluster.take())?;
            cluster = Some(Cluster::default());
            continue;
        }
        let Some(data) = body(&mut r, size)? else {
            break; // the file was cut off here
        };
        match id {
            TRACKS => {
                w.video = video_track(&data);
                tracks_at = Some(w.put(&element(TRACKS, &data))?);
            }
            INFO => {
                let scale = children(&data).iter().find(|(i, _)| *i == 0x2AD7B1).map(|(_, d)| as_uint(d));
                if scale.unwrap_or(1_000_000) != 1_000_000 {
                    return Err(bad("unknown time scale"));
                }
            }
            TIMECODE | SIMPLE_BLOCK | BLOCK_GROUP => {
                if let Some(c) = cluster.as_mut() {
                    w.add(c, id, &data);
                }
            }
            _ => {} // old index or empty space
        }
    }
    w.close(cluster)?;
    let tracks_at = tracks_at.ok_or_else(|| bad("no tracks"))?;
    let track = w.video.unwrap_or(1);
    let points: Vec<u8> = w
        .cues
        .iter()
        .flat_map(|(time, at)| {
            let place = element(0xB7, &[uint(0xF7, track), uint(0xF1, *at)].concat());
            element(0xBB, &[uint(0xB3, *time), place].concat())
        })
        .collect();
    let cues_at = w.put(&element(CUES, &points))?;

    let size = w.at - w.base;
    let base = w.base;
    let end = w.end as f64;
    let mut f = w.out.into_inner().map_err(|e| e.into_error())?;
    f.seek(SeekFrom::Start(base - 8))?;
    f.write_all(&(size | 1 << 56).to_be_bytes())?;
    let seek = |id: u32, at: u64| {
        let mut name = Vec::new();
        put_id(&mut name, id);
        // Short sizes, so that all of it fits into the empty space.
        let mut s = vec![0x4D, 0xBB, 0x80 | 18, 0x53, 0xAB, 0x80 | 4];
        s.extend(name);
        s.extend([0x53, 0xAC, 0x80 | 8]);
        s.extend(at.to_be_bytes());
        s
    };
    let list = element(0x114D_9B74, &[seek(INFO, info_at), seek(TRACKS, tracks_at), seek(CUES, cues_at)].concat());
    f.write_all(&list)?;
    let left = HEAD + 9 - list.len();
    f.write_all(&[0xEC, 0x80 | (left - 2) as u8])?;
    f.write_all(&vec![0; left - 2])?;
    f.seek(SeekFrom::Start(base + info_at))?;
    f.write_all(&info(end))?;
    f.sync_all()
}
