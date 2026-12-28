//! LZW, the compression of GIF and some TIFF files. Every program does it alike, except when it starts anew: that is noted.

/// `high`: the bits start at the highest one, and codes grow one step early (TIFF); otherwise as in GIF files.
#[derive(Clone, Copy)]
pub struct Kind { pub bits: u32, pub high: bool }

/// The data, how many codes there were before every new start, and the bytes that were used.
pub fn unpack(z: &[u8], kind: Kind, most: usize) -> Option<(Vec<u8>, Vec<u32>, usize)> {
    let clear = 1usize << kind.bits;
    let (mut out, mut starts) = (Vec::with_capacity(most.min(z.len() * 8)), Vec::new());
    let mut table: Vec<(u32, u32)> = vec![(0, 0); 4096]; // place in the output, length
    let (mut next, mut width, mut before) = (clear + 2, kind.bits + 1, None::<(usize, usize)>);
    let (mut bits, mut n, mut at, mut count) = (0u64, 0u32, 0, 0u32);
    loop {
        while n < width {
            let b = *z.get(at)? as u64;
            at += 1;
            if kind.high { bits = bits << 8 | b } else { bits |= b << n }
            n += 8;
        }
        n -= width;
        let code = if kind.high { bits >> n & ((1 << width) - 1) } else { let c = bits & ((1 << width) - 1); bits >>= width; c } as usize;
        if code == clear {
            starts.push(count);
            (next, width, before, count) = (clear + 2, kind.bits + 1, None, 0);
            continue;
        }
        if code == clear + 1 { starts.push(count); break }
        count += 1;
        let from = out.len();
        if code < clear { out.push(code as u8) } else if code < next && code > clear {
            let (a, l) = table[code];
            for k in 0..l as usize { out.push(out[a as usize + k]) }
        } else if code == next && next < 4096 && before.is_some() {
            let (a, l) = before?;
            for k in 0..l { out.push(out[a + k]) }
            out.push(out[a]);
        } else { return None }
        if let Some((a, l)) = before { if next < 4096 { table[next] = (a as u32, l as u32 + 1); next += 1 } }
        before = Some((from, out.len() - from));
        if out.len() > most { return None }
        if next + kind.high as usize >= 1 << width && width < 12 { width += 1 }
    }
    Some((out, starts, at))
}

pub fn pack(d: &[u8], kind: Kind, starts: &[u32]) -> Option<Vec<u8>> {
    let clear = 1usize << kind.bits;
    let mut out = Vec::with_capacity(d.len() / 2);
    let mut table = vec![0u32; 1 << 14]; // hash -> prefix, byte and code; 0 means free
    let mut keys = vec![0u32; 1 << 14];
    let (mut next, mut width, mut first) = (clear + 2, kind.bits + 1, true);
    let (mut bits, mut n) = (0u64, 0u32);
    let mut put = |out: &mut Vec<u8>, code: usize, width: u32| {
        if kind.high { bits = bits << width | code as u64 } else { bits |= (code as u64) << n }
        n += width;
        while n >= 8 {
            n -= 8;
            if kind.high { out.push((bits >> n) as u8) } else { out.push(bits as u8); bits >>= 8 }
        }
        n
    };
    let mut at = 0;
    for (k, &count) in starts.iter().enumerate() {
        for _ in 0..count {
            let mut code = *d.get(at)? as usize;
            if code >= clear { return None }
            at += 1;
            // The longest string that is in the table.
            let slot = loop {
                let Some(&b) = d.get(at) else { break None };
                let key = (code as u32) << 8 | b as u32;
                let mut h = (key.wrapping_mul(0x9E3779B1) >> 18) as usize;
                while table[h] != 0 && keys[h] != key { h = (h + 1) & 0x3FFF }
                if table[h] == 0 { break Some((h, key)) }
                code = table[h] as usize;
                at += 1;
            };
            put(&mut out, code, width);
            // A reader knows a new string one code later than we do.
            if !first && next + kind.high as usize >= 1 << width && width < 12 { width += 1 }
            if let Some((h, key)) = slot { if next < 4096 { (table[h], keys[h]) = (next as u32, key); next += 1 } }
            // The first code after a start adds nothing for the reader yet.
            first = false;
        }
        let end = k + 1 == starts.len();
        // The reader has added the last string by now.
        put(&mut out, clear + end as usize, width);
        if !end { table.fill(0); (next, width, first) = (clear + 2, kind.bits + 1, true) }
    }
    let left = put(&mut out, 0, 0);
    if left > 0 { put(&mut out, 0, 8 - left); }
    (at == d.len()).then_some(out)
}
