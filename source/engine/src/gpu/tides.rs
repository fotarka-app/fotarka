//! The method for videos (tides.rs) on a graphics card: it learns from a group of frames and codes their numbers.
use super::{time, Gpu, JOB, LANE, LIST, PACKED, SUMS};
use crate::tides::{*, streams as by_processor};

/// Where the programs for videos begin.
const FIRST: usize = 10;
const LEARN: usize = FIRST; const COUNTS: usize = FIRST + 1; const NOTES: usize = FIRST + 2; const STREAMS: usize = FIRST + 3; const TOGETHER: usize = FIRST + 4;
// The buffers, as in tides.comp.
const V: usize = 0; const SIDE: usize = 1; const ORDER: usize = 2; const TEAMS: usize = 3; const WEIGHT: usize = 4; const SIGN: usize = 5; const CHANCE: usize = 6; const STREAM: usize = 7;
const WORD: usize = 9; const NOTE: usize = 10; const COUNT: usize = 11;
const EACH: usize = PAIRS + SIGN_PAIRS;

impl Gpu {
    /// Room for videos: `n` numbers at once.
    fn reserve_tides(&mut self, n: usize) -> Option<()> {
        if n <= self.tides { return Some(()) }
        self.full = false;
        // (Groups are of different sizes: with a little more, the next one has room too.)
        let n = (n + n / 8).next_multiple_of(1 << 20);
        let size = |k: usize| -> u64 { let n = n as u64; match k {
            V | NOTE => n * 2, WORD | PACKED => n * 5 / 4, SIDE => n / 2 + (1 << 20), TEAMS => n / 16 + (1 << 20), ORDER => 256 * 48,
            WEIGHT => (16 * 256 * TAPS * 4) as u64, SIGN => (8 * 256 * SIGNS * 4) as u64, CHANCE => (CONTEXTS * SYMBOLS + TRUST + 8) as u64 * 4, STREAM => n / 2048 + (1 << 16), LANE => n / 512 + (1 << 18),
            COUNT => (CONTEXTS * SYMBOLS + 8 * TRUST * 2) as u64 * 4, SUMS => (16 * 256 * EACH * 4) as u64, JOB => n / 256 + (1 << 18), LIST => 16, _ => 16 } };
        let (all, most) = ((0..super::BINDINGS).map(size).sum::<u64>(), self.memory());
        if (0..super::BINDINGS).any(|k| size(k) > self.card.largest) || all > most { return None }
        self.clear();
        self.full = true;
        if all > most / self.shares.load(super::Relaxed).max(1) as u64 { return None }
        for k in 0..super::BINDINGS { let Some(b) = self.card.buffer(size(k), false, false) else { self.clear(); return None }; self.b.push(b) }
        for read in [false, true] {
            let need = n as u64 * if read { 5 } else { 8 } / 4 + (4 << 20);
            if (if read { &self.down } else { &self.up }).size >= need { continue }
            let Some(new) = self.card.buffer(need, true, read) else { self.clear(); return None };
            self.card.free(std::mem::replace(if read { &mut self.down } else { &mut self.up }, new));
        }
        self.card.bind(&std::array::from_fn(|k| &self.b[k]));
        self.tides = n;
        self.full = false;
        Some(())
    }

    /// What is in `up` goes to this buffer.
    fn run_copy(&mut self, to: usize, bytes: u64) -> Option<()> { let (b, up) = (&self.b, &self.up); self.card.run(|w| w.copy(up, &b[to], bytes)) }

    /// Learns the rest of the model, and gives the streams of all frames. `m` has its first weights, and what the averages need.
    pub fn tides(&mut self, l: &Layout, frames: &[Frame], around: &[Around], m: &mut Model) -> Option<Vec<Vec<Stream>>> {
        if !self.videos { return None }
        let mut t = std::time::Instant::now();
        let (count, n) = (frames.len(), l.n);
        self.reserve_tides(l.whole * count)?;
        time("room", &mut t);
        // All groups of 16 blocks, in the order of the streams.
        let (mut teams_, mut streams, mut kinds): (Vec<[i32; 8]>, Vec<[u32; 4]>, Vec<Vec<i32>>) = (Vec::new(), Vec::new(), vec![Vec::new(); l.planes() * 4]);
        for k in 0..count {
            let base = |p: usize, y: usize, half: usize| (k * l.whole + l.place(p, y, half)) as i32;
            for s in 0..l.streams() {
                let from = teams_.len();
                for (p, half, y, i) in teams(l, l.rows(s)) {
                    let here = base(p, y, half);
                    let (up, low) = (if y > 0 { y - 1 } else { 1 }, if y + 1 < l.shape.high { y + 1 } else { y - 1 });
                    let live = (l.count(p, y, half) - i).min(TEAM);
                    let what = p | half << 2 | ((k > 0) as usize) << 3 | l.mates(p) << 4 | live << 8;
                    if live == TEAM || l.shape.wide[p] < 2 * TEAM { kinds[(p * 2 + half) * 2 + (k > 0) as usize].push(teams_.len() as i32) }
                    teams_.push([here + i as i32, (k * 8 * l.side + l.block(p, y, half) + i) as i32, base(p, y, 1 - half) - here + ((half + y) & 1) as i32 - 1, base(p, up, 1 - half) - here, base(p, low, 1 - half) - here, what as i32, l.stride[p] as i32, 0]);
                }
                streams.push([from as u32, (teams_.len() - from) as u32, 0, 0]);
            }
        }
        let all = teams_.len();
        // Those that it learns from: some of every kind, then some of all for the tables.
        let mut jobs = vec![0i32; kinds.len() * 2];
        for (k, list) in kinds.iter().enumerate() {
            let step = (list.len() / (LOOK / TEAM)).max(1);
            let step = if step > 1 { step | 1 } else { 1 };
            jobs[k * 2] = jobs.len() as i32;
            jobs.extend(list.iter().skip(step / 2).step_by(step));
            jobs[k * 2 + 1] = jobs.len() as i32 - jobs[k * 2];
        }
        let sample = jobs.len();
        let step = (all / (kinds.len() * LOOK / TEAM * 2).max(1)).max(1);
        jobs.extend((0..all as i32).step_by(if step > 1 { step | 1 } else { 1 }));
        let sampled = jobs.len() - sample;
        let room = l.streams();
        let room = (self.b[WORD].size as usize / 2 / (room * count)).min(l.whole);
        let side = l.side * 8 * count;
        for (k, bytes) in [(TEAMS, all * 32), (JOB, jobs.len() * 4), (STREAM, streams.len() * 16), (LANE, streams.len() * 17 * 4), (SIDE, side * 2)] { if bytes as u64 > self.b[k].size { return None } }
        time("groups", &mut t);
        for (f, to) in frames.iter().zip(self.up.slice::<i16>(l.whole * count).chunks_mut(l.whole)) { to.copy_from_slice(&f.v) }
        self.run_copy(V, (l.whole * count * 2) as u64)?;
        {
            let to: &mut [u16] = self.up.slice(side);
            for (a, to) in around.iter().zip(to.chunks_mut(l.side * 8)) {
                let (a_, b_) = to.split_at_mut(l.side * 5);
                for (from, to) in std::iter::once(&a.old).chain(&a.near).zip(a_.chunks_mut(l.side)) { to.copy_from_slice(from) }
                for (from, to) in [&a.busy, &a.across, &a.down].iter().zip(b_.chunks_mut(l.side)) { to.iter_mut().zip(from.iter()).for_each(|(t, v)| *t = *v as u16) }
            }
            self.run_copy(SIDE, (side * 2) as u64)?;
        }
        let order: Vec<[i32; 12]> = (0..n).map(|j| std::array::from_fn(|k| if k < 7 { l.order.taps[j][k] as i32 } else if k < 11 { l.order.four[j][k - 7] as i32 } else { l.order.zone[j] as i32 })).collect();
        self.send(ORDER, &order)?;
        self.send(TEAMS, &teams_)?;
        self.send(JOB, &jobs)?;
        self.send(STREAM, &streams)?;
        time("frames to the card", &mut t);
        let p = l.planes();
        let mate = if p > 1 { l.at[p - 1] - l.at[p - 2] } else { 0 };
        let lanes = streams.len();
        let numbers = |a: usize| [n as i32, l.whole as i32, l.blocks as i32, mate as i32, l.side as i32, lanes as i32, room as i32, a as i32, 0, 0, 0, 0];
        for _ in 0..ROUNDS {
            self.send(WEIGHT, &m.weights.iter().flatten().map(|w| *w as i32).collect::<Vec<_>>())?;
            self.run(|w, _| w.start(LEARN, &numbers(0), kinds.len(), n - 1))?;
            let f = &*self.fetch::<f32>(SUMS, kinds.len() * n * EACH)?;
            let mut s = Sums { sizes: vec![[0.0; PAIRS]; kinds.len() * n], signs: vec![[0.0; SIGN_PAIRS]; p * 2 * n] };
            for (k, kind) in kinds.iter().enumerate() {
                if kind.is_empty() { continue }
                for j in 1..n {
                    let from = &f[(k * n + j) * EACH..][..EACH];
                    s.sizes[k * n + j].copy_from_slice(&from[..PAIRS]);
                    for (to, v) in s.signs[(k / 4 * 2 + k % 2) * n + j].iter_mut().zip(&from[PAIRS..]) { *to += v }
                }
            }
            solved(l, &s, m);
        }
        self.send(WEIGHT, &m.weights.iter().flatten().map(|w| *w as i32).collect::<Vec<_>>())?;
        self.send(SIGN, &m.signs.iter().flatten().map(|w| *w as i32).collect::<Vec<_>>())?;
        time("weights", &mut t);
        let size = CONTEXTS * SYMBOLS + p * 2 * TRUST * 2;
        self.run(|w, b| {
            w.clear(&b[COUNT], size as u64 * 4);
            w.wait();
            for a in (0..sampled).step_by(65535) { w.start(COUNTS, &numbers(sample + a), (sampled - a).min(65535), n / 16) }
        })?;
        let c = &*self.fetch::<u32>(COUNT, size)?;
        let c = Counts { symbols: c[..CONTEXTS * SYMBOLS].to_vec(), trust: c[CONTEXTS * SYMBOLS..].chunks_exact(TRUST * 2).map(|c| std::array::from_fn(|k| [c[k * 2], c[k * 2 + 1]])).collect() };
        tables(l, &c, m);
        self.send(SIGN, &m.signs.iter().flatten().map(|w| *w as i32).collect::<Vec<_>>())?;
        let mut table = both(&m.chances);
        table.extend(m.trust.iter().map(|t| *t as u32));
        table.extend(m.guess.iter().map(|g| *g as u32));
        self.send(CHANCE, &table)?;
        time("tables", &mut t);
        self.run(|w, _| {
            for a in (0..all).step_by(65535) { w.start(NOTES, &numbers(a), (all - a).min(65535), n / 16) }
            w.wait();
            for a in (0..streams.len()).step_by(65535) { w.start(STREAMS, &numbers(a), (streams.len() - a).min(65535), 1) }
        })?;
        time("streams", &mut t);
        let done = self.fetch::<u32>(LANE, streams.len() * 17)?.to_vec();
        let (states, sizes) = done.split_at(streams.len() * 16);
        if sizes.contains(&u32::MAX) { return None }
        let mut end = 0u32;
        for (s, n) in streams.iter_mut().zip(sizes) { s[2] = end; end += n }
        if end as u64 * 2 > self.b[PACKED].size.min(self.down.size) { return None }
        self.send(STREAM, &streams)?;
        self.run(|w, _| for a in (0..streams.len()).step_by(65535) { w.start(TOGETHER, &numbers(a), (streams.len() - a).min(65535), 1) })?;
        let words = &*self.fetch::<u16>(PACKED, end as usize)?;
        let r = states.chunks_exact(16).zip(&streams).zip(sizes).map(|((x, s), n)| (x.try_into().unwrap(), words[s[2] as usize..][..*n as usize].to_vec())).collect::<Vec<Stream>>();
        let mut r = r.into_iter();
        let r = (0..count).map(|_| r.by_ref().take(l.streams()).collect()).collect();
        time("from the card", &mut t);
        Some(r)
    }

    /// The card must give what the processor gives, for small frames that are made here.
    pub(super) fn test_tides(&mut self) -> bool {
        self.videos = true;
        for (side, wide, high) in [(8, vec![70, 35, 35], 21), (16, vec![40; 4], 5)] {
            let mut z: Vec<(u8, u8)> = (0..side * side).map(|k| ((k % side) as u8, (k / side) as u8)).collect();
            z.sort_by_key(|p| p.0 as usize + p.1 as usize);
            let Some(l) = Layout::new(Shape { side, wide, high }, &z) else { return false };
            let mut frames = sample(&l, 3);
            let around: Vec<Around> = (0..3usize).map(|k| Around::new(&l, &frames[k], k.checked_sub(1).map(|k| &frames[k]))).collect();
            let mut m = begin(&l, &mut frames);
            let Some(s) = self.tides(&l, &frames, &around, &mut m) else { return false };
            if (0..3usize).any(|k| by_processor(&l, &m, &frames[k], k.checked_sub(1).map(|k| &frames[k]), &around[k]) != s[k]) { return false }
        }
        true
    }
}
