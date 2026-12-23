//! GHDL's own waveform files (.ghw): they have what its VCD leaves out, the
//! enumerations and the records.

use super::{Sample, Trace, Val, WaveData};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

/// Elements of an array of arrays or records that are shown (a memory).
const MOST_ELEMENTS: usize = 64;
/// Changes read, of all signals together.
const MOST_CHANGES: usize = 40_000_000;

type R<T> = Result<T, String>;

struct In<B> {
    r: B,
    big: bool,
}

impl<B: BufRead> In<B> {
    fn bytes<const N: usize>(&mut self) -> R<[u8; N]> {
        let mut b = [0; N];
        self.r.read_exact(&mut b).map_err(|_| "it ends too early".to_string())?;
        Ok(b)
    }

    fn byte(&mut self) -> R<u8> {
        Ok(self.bytes::<1>()?[0])
    }

    fn count(&mut self) -> R<usize> {
        let b = self.bytes::<4>()?;
        Ok(if self.big { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) } as usize)
    }

    fn time(&mut self) -> R<i64> {
        let b = self.bytes::<8>()?;
        Ok(if self.big { i64::from_be_bytes(b) } else { i64::from_le_bytes(b) })
    }

    fn unsigned(&mut self) -> R<usize> {
        let (mut v, mut shift) = (0u64, 0);
        loop {
            let b = self.byte()?;
            v |= u64::from(b & 0x7f).checked_shl(shift).unwrap_or(0);
            shift += 7;
            if b & 0x80 == 0 {
                return Ok(v as usize);
            }
        }
    }

    fn signed(&mut self) -> R<i64> {
        let (mut v, mut shift) = (0i64, 0);
        loop {
            let b = self.byte()?;
            v |= i64::from(b & 0x7f).checked_shl(shift).unwrap_or(0);
            shift += 7;
            if b & 0x80 == 0 {
                if shift < 64 && b & 0x40 != 0 {
                    v |= -1 << shift;
                }
                return Ok(v);
            }
        }
    }
}

/// How a scalar is written.
#[derive(Clone, Copy, PartialEq)]
enum Scalar {
    Byte,
    Int,
    Real,
}

#[derive(Clone, Copy)]
struct Range {
    left: i64,
    right: i64,
    down: bool,
}

impl Range {
    fn len(&self) -> usize {
        let n = if self.down { self.left - self.right } else { self.right - self.left };
        usize::try_from(n + 1).unwrap_or(0)
    }

    /// Its indexes, the leftmost first.
    fn all(self) -> impl Iterator<Item = i64> {
        (0..self.len() as i64).map(move |k| if self.down { self.left - k } else { self.left + k })
    }
}

enum Ty {
    /// its literals
    Enum(Arc<Vec<String>>),
    Int,
    Real,
    Array { el: Rc<Ty>, dims: usize },
    /// an array with its ranges
    Bounded { el: Rc<Ty>, ranges: Vec<Range> },
    Record(Vec<(String, Rc<Ty>)>),
}

impl Ty {
    /// Does it say how many scalars it has?
    fn bounded(&self) -> bool {
        match self {
            Ty::Array { .. } => false,
            Ty::Record(e) => e.iter().all(|(_, t)| t.bounded()),
            _ => true,
        }
    }

    /// std_logic, bit: enumerations of characters that are bits.
    fn logic(&self) -> bool {
        matches!(self, Ty::Enum(l) if l.iter().any(|x| x == "'0'") && l.len() <= 9)
    }

    /// How its scalars are written, in order.
    fn scalars(&self, out: &mut Vec<Scalar>) {
        match self {
            Ty::Enum(_) => out.push(Scalar::Byte),
            Ty::Int => out.push(Scalar::Int),
            Ty::Real => out.push(Scalar::Real),
            Ty::Array { .. } => {}
            Ty::Bounded { el, ranges } => {
                let mut one = Vec::new();
                el.scalars(&mut one);
                for _ in 0..ranges.iter().map(Range::len).product() {
                    out.extend(&one);
                }
            }
            Ty::Record(e) => e.iter().for_each(|(_, t)| t.scalars(out)),
        }
    }
}

/// What the scalars of a signal are.
#[derive(Clone)]
enum Leaf {
    /// std_logic, bit: the character of each of its literals
    Logic(Arc<Vec<String>>),
    Enum(Arc<Vec<String>>),
    /// characters
    Text(Arc<Vec<String>>),
    Int,
    Real,
}

struct Signal {
    name: String,
    /// its scalars, leftmost first
    ids: Vec<u32>,
    leaf: Leaf,
}

struct Reader<B> {
    f: In<B>,
    strings: Vec<String>,
    types: Vec<Rc<Ty>>,
    signals: Vec<Signal>,
    /// how the value of each scalar is written (None: it has none)
    scalars: Vec<Option<Scalar>>,
    /// the arrays that are too long to show
    left_out: usize,
}

impl<B: BufRead> Reader<B> {
    fn text(&mut self) -> R<String> {
        let i = self.f.unsigned()?;
        self.strings.get(i).cloned().ok_or_else(|| "a name it does not have".into())
    }

    fn ty(&mut self) -> R<Rc<Ty>> {
        let i = self.f.unsigned()?;
        i.checked_sub(1).and_then(|i| self.types.get(i)).cloned().ok_or_else(|| "a type it does not have".into())
    }

    fn read_strings(&mut self) -> R<()> {
        self.f.bytes::<4>()?;
        let n = self.f.count()?;
        self.f.count()?;
        self.strings.push(String::new());
        let mut last: Vec<u8> = Vec::new();
        for _ in 0..n {
            // (what it does not share with the one before)
            let mut c = loop {
                let c = self.f.byte()?;
                if c <= 31 || (128..=159).contains(&c) {
                    break c;
                }
                last.push(c);
            };
            self.strings.push(last.iter().map(|b| *b as char).collect());
            let (mut keep, mut shift) = (usize::from(c & 0x1f), 5);
            while c >= 128 {
                c = self.f.byte()?;
                keep |= usize::from(c & 0x1f) << shift;
                shift += 5;
            }
            last.truncate(keep);
        }
        self.f.bytes::<4>().map(|_| ())
    }

    fn range(&mut self) -> R<Range> {
        let t = self.f.byte()?;
        let (left, right) = match t & 0x7f {
            22 | 23 => (i64::from(self.f.byte()?), i64::from(self.f.byte()?)),
            27 => self.f.bytes::<16>().map(|_| (0, 0))?,
            _ => (self.f.signed()?, self.f.signed()?),
        };
        Ok(Range { left, right, down: t & 0x80 != 0 })
    }

    /// A type with the bounds that follow, those its elements lack too.
    fn bounds(&mut self, base: &Rc<Ty>) -> R<Rc<Ty>> {
        let whole = |me: &mut Self, t: &Rc<Ty>| if t.bounded() { Ok(t.clone()) } else { me.bounds(t) };
        Ok(Rc::new(match &**base {
            Ty::Array { el, dims } => {
                let ranges = (0..*dims).map(|_| self.range()).collect::<R<Vec<_>>>()?;
                Ty::Bounded { el: whole(self, el)?, ranges }
            }
            Ty::Record(els) => Ty::Record(els.iter().map(|(n, t)| Ok((n.clone(), whole(self, t)?))).collect::<R<_>>()?),
            _ => return Ok(base.clone()),
        }))
    }

    fn read_types(&mut self) -> R<()> {
        self.f.bytes::<4>()?;
        for _ in 0..self.f.count()? {
            let kind = self.f.byte()?;
            self.text()?;
            let t = match kind {
                22 | 23 => {
                    let n = self.f.unsigned()?;
                    Rc::new(Ty::Enum(Arc::new((0..n).map(|_| self.text()).collect::<R<_>>()?)))
                }
                25 | 26 => Rc::new(Ty::Int),
                27 => Rc::new(Ty::Real),
                28 | 29 => {
                    for _ in 0..self.f.unsigned()? {
                        self.text()?;
                        self.f.signed()?;
                    }
                    Rc::new(Ty::Int)
                }
                31 => {
                    let el = self.ty()?;
                    let dims = self.f.unsigned()?;
                    for _ in 0..dims {
                        self.f.unsigned()?;
                    }
                    Rc::new(Ty::Array { el, dims })
                }
                32 => {
                    let n = self.f.unsigned()?;
                    Rc::new(Ty::Record((0..n).map(|_| Ok((self.text()?, self.ty()?))).collect::<R<_>>()?))
                }
                34 => {
                    let base = self.ty()?;
                    self.range()?;
                    base
                }
                35 | 38 => {
                    let base = self.ty()?;
                    self.bounds(&base)?
                }
                k => return Err(format!("a type of kind {k}")),
            };
            self.types.push(t);
        }
        self.f.byte().map(|_| ())
    }

    /// The signals of a type, one for each vector and scalar in it.
    fn split(&mut self, name: String, t: &Rc<Ty>, ids: &[u32]) {
        let leaf = |t: &Ty| match t {
            Ty::Enum(l) if t.logic() => Leaf::Logic(l.clone()),
            Ty::Enum(l) => Leaf::Enum(l.clone()),
            Ty::Real => Leaf::Real,
            _ => Leaf::Int,
        };
        match &**t {
            Ty::Enum(_) | Ty::Int | Ty::Real => self.signals.push(Signal { name, ids: ids.to_vec(), leaf: leaf(t) }),
            Ty::Bounded { el, ranges } if ranges.len() == 1 && el.logic() => {
                if !ids.is_empty() {
                    self.signals.push(Signal { name, ids: ids.to_vec(), leaf: leaf(el) });
                }
            }
            Ty::Bounded { el, ranges } => {
                let n: usize = ranges.iter().map(Range::len).product();
                if n == 0 {
                    return;
                }
                match &**el {
                    Ty::Enum(l) if l.iter().any(|x| x == "'a'") => return self.signals.push(Signal { name, ids: ids.to_vec(), leaf: Leaf::Text(l.clone()) }),
                    _ if n > MOST_ELEMENTS => {
                        self.left_out += 1;
                        return;
                    }
                    _ => {}
                }
                let mut at = vec![String::new()];
                for r in ranges {
                    at = at.iter().flat_map(|a| r.all().map(move |i| if a.is_empty() { i.to_string() } else { format!("{a},{i}") })).collect();
                }
                for (i, part) in at.iter().zip(ids.chunks(ids.len() / n)) {
                    self.split(format!("{name}({i})"), el, part);
                }
            }
            Ty::Record(els) => {
                let mut rest = ids;
                for (n, t) in els {
                    let mut s = Vec::new();
                    t.scalars(&mut s);
                    let (here, after) = rest.split_at(s.len().min(rest.len()));
                    self.split(format!("{name}.{n}"), t, here);
                    rest = after;
                }
            }
            Ty::Array { .. } => {}
        }
    }

    fn read_hierarchy(&mut self) -> R<()> {
        self.f.bytes::<4>()?;
        self.f.count()?;
        self.f.count()?;
        self.scalars = vec![None; self.f.count()? + 1];
        let mut path: Vec<String> = Vec::new();
        loop {
            match self.f.byte()? {
                0 => return Ok(()),
                15 => {
                    path.pop();
                }
                13 => {
                    self.text()?;
                }
                kind @ 3..=7 => {
                    let mut name = self.text()?;
                    let end = if matches!(kind, 4 | 5) { '.' } else { '/' };
                    if kind == 5 {
                        let t = self.ty()?;
                        let mut s = Vec::new();
                        t.scalars(&mut s);
                        match (&*t, s.first()) {
                            (Ty::Enum(l), _) => {
                                let i = usize::from(self.f.byte()?);
                                name += &format!("[{}]", l.get(i).map_or("", |x| x));
                            }
                            (_, Some(Scalar::Int)) => name += &format!("[{}]", self.f.signed()?),
                            _ => return Err("a generate over something else than numbers".into()),
                        }
                    }
                    name.push(end);
                    path.push(name);
                }
                16..=21 => {
                    let name = self.text()?;
                    let t = self.ty()?;
                    let mut kinds = Vec::new();
                    t.scalars(&mut kinds);
                    let mut ids = Vec::with_capacity(kinds.len());
                    for k in kinds {
                        let i = self.f.unsigned()?;
                        *self.scalars.get_mut(i).ok_or("a signal it does not have")? = Some(k);
                        ids.push(i as u32);
                    }
                    let name = path.concat() + &name;
                    self.split(name, &t, &ids);
                }
                k => return Err(format!("a part of kind {k}")),
            }
        }
    }

    fn value(&mut self, kind: Scalar) -> R<i64> {
        Ok(match kind {
            Scalar::Byte => i64::from(self.f.byte()?),
            Scalar::Int => self.f.signed()?,
            Scalar::Real => self.f.time()?,
        })
    }

    /// What signal `s` is, from its scalars.
    fn now(&self, s: &Signal, scalars: &[i64]) -> Val {
        let first = scalars[s.ids[0] as usize];
        let chars = |l: &[String]| s.ids.iter().filter_map(|i| l.get(scalars[*i as usize] as usize)?.chars().nth(1)).collect::<String>();
        match &s.leaf {
            Leaf::Logic(l) => Val::of_logic(&chars(l)),
            Leaf::Text(l) => Val::Text(chars(l).trim_end_matches('\0').into()),
            Leaf::Enum(_) => Val::Bits(first as u128),
            Leaf::Int => Val::Int(first),
            Leaf::Real => Val::Text(f64::from_bits(first as u64).to_string().into()),
        }
    }
}

pub fn read_ghw(path: &Path) -> Result<WaveData, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut r = Reader { f: In { r: BufReader::with_capacity(1 << 20, file), big: false }, strings: Vec::new(), types: Vec::new(), signals: Vec::new(), scalars: Vec::new(), left_out: 0 };
    r.all(path).map_err(|e| format!("{}: not a .ghw that can be read: {e}", path.display()))
}

impl<B: BufRead> Reader<B> {
    fn all(&mut self, path: &Path) -> R<WaveData> {
        let head = self.f.bytes::<16>()?;
        self.f.big = head[12] == 2;
        // (which signals each scalar is in)
        let mut inside: Vec<Vec<u32>> = Vec::new();
        let mut of: Vec<usize> = Vec::new();
        let mut traces: Vec<Trace> = Vec::new();
        let mut sources: Vec<usize> = Vec::new();
        let mut scalars: Vec<i64> = Vec::new();
        let mut samples: Vec<Sample> = Vec::new();
        let (mut touched, mut changes, mut cut): (Vec<u32>, usize, bool) = (Vec::new(), 0, false);
        // (one that was stopped ends in the middle)
        while let Ok(section) = self.f.bytes::<4>() {
            match &section[..3] {
                b"STR" => self.read_strings()?,
                b"TYP" => self.read_types()?,
                b"WKT" => {
                    self.f.bytes::<4>()?;
                    while self.f.byte()? != 0 {
                        self.f.unsigned()?;
                    }
                }
                b"HIE" => {
                    self.read_hierarchy()?;
                    scalars = vec![0; self.scalars.len()];
                    inside = vec![Vec::new(); self.scalars.len()];
                    // the names of one net: one trace
                    let mut nets: HashMap<&[u32], usize> = HashMap::new();
                    for (k, s) in self.signals.iter().enumerate() {
                        of.push(*nets.entry(&s.ids).or_insert_with(|| {
                            s.ids.iter().for_each(|i| inside[*i as usize].push(sources.len() as u32));
                            sources.push(k);
                            sources.len() - 1
                        }));
                    }
                    traces = vec![Trace::default(); sources.len()];
                }
                b"EOH" => {}
                b"SNP" => {
                    self.f.bytes::<4>()?;
                    let t = self.f.time()? as u64;
                    for i in 0..self.scalars.len() {
                        if let Some(k) = self.scalars[i] {
                            scalars[i] = self.value(k)?;
                        }
                    }
                    self.f.bytes::<4>()?;
                    let k = at(&mut samples, t);
                    for (tr, s) in traces.iter_mut().zip(&sources) {
                        tr.set(k, self.now(&self.signals[*s], &scalars));
                    }
                }
                b"CYC" => {
                    let mut t = self.f.time()?;
                    let whole = loop {
                        let mut i = 0;
                        let more = loop {
                            let Ok(mut d) = self.f.unsigned() else { break false };
                            if d == 0 {
                                break true;
                            }
                            while d > 0 {
                                i += 1;
                                match self.scalars.get(i) {
                                    Some(Some(_)) => d -= 1,
                                    Some(None) => {}
                                    None => return Err("a signal it does not have".into()),
                                }
                            }
                            let Some(Ok(v)) = self.scalars[i].map(|k| self.value(k)) else { break false };
                            scalars[i] = v;
                            touched.extend(&inside[i]);
                        };
                        if !touched.is_empty() {
                            touched.sort_unstable();
                            touched.dedup();
                            changes += touched.len();
                            let k = at(&mut samples, t as u64);
                            for n in touched.drain(..) {
                                let v = self.now(&self.signals[sources[n as usize]], &scalars);
                                traces[n as usize].set(k, v);
                            }
                        }
                        cut = changes > MOST_CHANGES;
                        if !more || cut {
                            break false;
                        }
                        match self.f.signed() {
                            Ok(-1) => break true,
                            Ok(d) => t += d,
                            Err(_) => break false,
                        }
                    };
                    if !whole {
                        break;
                    }
                    self.f.bytes::<4>()?;
                }
                _ => break,
            }
        }
        let traces: Vec<Arc<Trace>> = traces.into_iter().map(Arc::new).collect();
        let mut w = WaveData { samples, source: Some(path.to_path_buf()), fs: Some(1), ..Default::default() };
        for (k, s) in self.signals.iter().enumerate() {
            let width = match &s.leaf {
                Leaf::Logic(_) => s.ids.len(),
                Leaf::Enum(l) if l.iter().map(|x| x.as_str()).eq(["false", "true"]) => 1,
                Leaf::Enum(l) => {
                    w.enums.insert(s.name.clone(), l.to_vec());
                    (usize::BITS - l.len().saturating_sub(1).leading_zeros()).max(2) as usize
                }
                Leaf::Int => 32,
                Leaf::Text(_) | Leaf::Real => 64,
            };
            w.signals.push((s.name.clone(), width));
            w.traces.push(traces[of[k]].clone());
        }
        w.note = path.display().to_string();
        if self.left_out > 0 {
            w.note += &format!(" · {} array{} of more than {MOST_ELEMENTS} not shown", self.left_out, if self.left_out == 1 { "" } else { "s" });
        }
        if cut {
            w.note += " · only its beginning: it is too long";
        }
        Ok(w)
    }
}

/// The sample of time `t`: the last, or a new one.
fn at(samples: &mut Vec<Sample>, t: u64) -> usize {
    if samples.last().is_none_or(|s| s.t != t) {
        samples.push(Sample { t, ..Default::default() });
    }
    samples.len() - 1
}
