//! The files' indices together: what a name in the instance tree is.

use super::eval::{actual_range, eval, is_open_array, range_of, shape_of, split_type, truth, Env, Names, Value};
use super::{range_text, split_index, Arch, Entity, FileIndex, Gen, GenKind, Inst, Sig};
use crate::signature::Signature;
use std::collections::HashMap;
use std::sync::Arc;

/// Longest list of a generate's iterations worked out.
const MANY: usize = 256;
/// Deepest instance tree followed (a unit that contains itself).
const DEEPEST: usize = 24;

#[derive(Clone, Debug, Default)]
pub struct Index {
    pub entities: HashMap<String, Entity>,
    /// by entity: the architecture an instance gets that names none
    pub archs: HashMap<String, Arch>,
    /// the others of entities with several, by (entity, name)
    others: HashMap<(String, String), Arch>,
    pub spelling: HashMap<String, String>,
    /// by name: the functions and procedures of the packages
    pub subprograms: HashMap<String, Vec<Signature>>,
    /// what each package declares, without its body
    pub packages: HashMap<String, Arc<Names>>,
}

/// An instance: its unit as this instance has it.
pub struct Place<'a> {
    pub unit: String,
    pub arch: Option<&'a Arch>,
    pub env: Env,
}

/// One iteration of the generates around something.
#[derive(Clone, Debug)]
pub struct Turn {
    /// as constraints name it: `for_gen[0].if_gen.`
    pub prefix: String,
    /// the loop variables
    pub vars: Vec<(String, i64)>,
    pub env: Env,
    /// why it is not built (`if_gen: fast_g is false`)
    pub off: Option<String>,
}

/// A net of the design, as the instance that has it sees it.
pub struct Net {
    pub unit: String,
    pub sig: Sig,
    pub env: Env,
}

/// A line of the instance tree.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub depth: usize,
    /// `for_gen[0..3].inst`
    pub label: String,
    pub unit: String,
    pub off: Option<String>,
}

impl Gen {
    fn off(&self, env: &Env) -> Option<String> {
        let GenKind::If { before, cond } = &self.kind else { return None };
        if let Some(c) = before.iter().find(|c| truth(c, env) == Some(true)) {
            return Some(format!("{}: {c} is true", self.label));
        }
        cond.as_ref().filter(|c| truth(c, env) == Some(false)).map(|c| format!("{}: {c} is false", self.label))
    }
}

fn with_var(env: &Env, var: &str, i: i64) -> Env {
    let mut n = Names::default();
    n.constant(var, "integer", &i.to_string());
    env.with(n)
}

impl Arch {
    /// Every iteration of the generates `scope` (one when there are none).
    /// `seen`: the iterations known otherwise (from a netlist, by the name so
    /// far: `gen[`); else those of the range, or the first when that is not
    /// known.
    pub fn turns(&self, scope: &[usize], env: &Env, seen: &dyn Fn(&str) -> Vec<i64>) -> Vec<Turn> {
        let mut all = vec![Turn { prefix: String::new(), vars: vec![], env: env.clone(), off: None }];
        for g in scope.iter().filter_map(|g| self.gens.get(*g)) {
            let mut next = Vec::new();
            for t in all {
                let GenKind::For { var, range } = &g.kind else {
                    let off = t.off.clone().or_else(|| g.off(&t.env));
                    next.push(Turn { prefix: format!("{}{}.", t.prefix, g.label), off, ..t });
                    continue;
                };
                let found = seen(&format!("{}{}[", t.prefix, g.label));
                let its = match range_of(range, &t.env) {
                    _ if !found.is_empty() => found,
                    Some(r) => (r.low()..=r.high()).take(MANY).collect(),
                    None => {
                        next.push(Turn { prefix: format!("{}{}[0].", t.prefix, g.label), ..t });
                        continue;
                    }
                };
                for i in its {
                    let mut vars = t.vars.clone();
                    vars.push((var.clone(), i));
                    next.push(Turn { prefix: format!("{}{}[{i}].", t.prefix, g.label), vars, env: with_var(&t.env, var, i), off: t.off.clone() });
                }
            }
            next.truncate(MANY);
            all = next;
        }
        all
    }

    /// The iteration a name gives (`gen[2].`; no index: the first).
    fn turn(&self, scope: &[usize], given: &[(String, Option<i64>)], env: &Env) -> Result<Turn, String> {
        let mut t = Turn { prefix: String::new(), vars: vec![], env: env.clone(), off: None };
        for (k, g) in scope.iter().filter_map(|g| self.gens.get(*g)).enumerate() {
            t.prefix += &g.label;
            if let GenKind::For { var, range } = &g.kind {
                let r = range_of(range, &t.env);
                let i = match (given.get(k).and_then(|g| g.1), r) {
                    (Some(i), Some(r)) if i < r.low() || i > r.high() => return Err(format!("{} has no iteration {i} ({})", g.label, r.text())),
                    (Some(i), _) => Some(i),
                    (None, r) => r.map(|r| r.low()),
                };
                if let Some(i) = i {
                    t.vars.push((var.clone(), i));
                    t.env = with_var(&t.env, var, i);
                }
                t.prefix += &format!("[{}]", i.unwrap_or(0));
            }
            t.prefix.push('.');
            t.off = t.off.or_else(|| g.off(&t.env));
        }
        Ok(t)
    }

    /// The `n`th iteration (from 1, as the range goes) of the for-generate
    /// `label`: its index, and what is seen in it.
    pub fn iteration(&self, label: &str, n: usize, env: &Env) -> Option<(i64, Env)> {
        self.gens.iter().filter(|g| g.label.eq_ignore_ascii_case(label)).find_map(|g| {
            let GenKind::For { var, range } = &g.kind else { return None };
            let r = range_of(range, env)?;
            let i = (1..=r.len()).contains(&n).then(|| r.at(n as i64 - 1))?;
            Some((i, with_var(env, var, i)))
        })
    }

    /// The other way: which one (from 1) the iteration `i` is.
    #[allow(dead_code)]
    pub fn ordinal(&self, label: &str, i: i64, env: &Env) -> Option<(usize, Env)> {
        self.gens.iter().filter(|g| g.label.eq_ignore_ascii_case(label)).find_map(|g| {
            let GenKind::For { var, range } = &g.kind else { return None };
            let n = range_of(range, env)?.pos(i)?;
            Some((n + 1, with_var(env, var, i)))
        })
    }

    /// Do these scopes (`gen[0].if_gen`) name the generates around something?
    /// None written: any.
    fn in_scope(&self, scope: &[usize], given: &[(String, Option<i64>)]) -> bool {
        given.is_empty() || (given.len() == scope.len() && scope.iter().zip(given).all(|(g, (l, _))| self.gens.get(*g).is_some_and(|g| g.label == *l)))
    }
}

/// `for_gen[1].if_gen.inst` -> [(for_gen, 1), (if_gen, None), (inst, None)].
/// Synthesis tools have other spellings of the first: `\for_gen(1)\.`,
/// `for_gen_1..` and `for_gen.1.`.
fn parts(comp: &str) -> Vec<(String, Option<i64>)> {
    let mut out: Vec<(String, Option<i64>)> = Vec::new();
    for p in comp.split('.') {
        let p = p.trim_matches('\\');
        match (p.parse::<i64>(), out.last_mut()) {
            (Ok(i), Some(last)) => last.1 = Some(i),
            (_, Some(last)) if p.is_empty() => {
                if let Some((l, i)) = last.0.rsplit_once('_').and_then(|(l, i)| Some((l.to_string(), i.parse().ok()?))) {
                    *last = (l, Some(i));
                }
            }
            _ => {
                let (name, i) = match p.find(['[', '(']).filter(|_| p.ends_with([']', ')'])) {
                    Some(k) => (&p[..k], p[k + 1..p.len() - 1].trim().parse().ok()),
                    None => (p, None),
                };
                out.push((name.to_ascii_lowercase(), i));
            }
        }
    }
    out
}

/// A name in GHDL's and yosys' spelling, the other way of
/// [`crate::results::spelled`]: `u_a/gen[1].u_b/cnt_s[3]` ->
/// `u_a.gen:2.u_b.cnt_s[3]`, lower case.
#[allow(dead_code)]
pub fn dotted_name(idx: &Index, top: &str, name: &str) -> String {
    let comps: Vec<&str> = clean(name).split('/').collect();
    let mut out: Vec<String> = Vec::new();
    for (k, c) in comps.iter().enumerate() {
        let last = k + 1 == comps.len();
        let at = idx.place(top, &comps[..k]).ok();
        let mut env = at.as_ref().map(|p| p.env.clone()).unwrap_or_default();
        let all = parts(c);
        for (n, (label, i)) in all.iter().enumerate() {
            let turn = i.and_then(|i| Some((i, at.as_ref()?.arch?.ordinal(label, i, &env)?)));
            out.push(match (turn, i) {
                (Some((_, (nth, inside))), _) => {
                    env = inside;
                    format!("{label}:{nth}")
                }
                // (a bit of the signal)
                (None, Some(i)) if last && n + 1 == all.len() => format!("{label}[{i}]"),
                (None, Some(i)) => format!("{label}:{i}"),
                (None, None) => label.clone(),
            });
        }
    }
    out.join(".")
}

/// A netlist's name in blox's spelling, lower case: `\gen(1)\.inst/q` and
/// `gen_1..inst/q` -> `gen[1].inst/q`.
#[cfg_attr(not(blox_addon), allow(dead_code))]
pub fn plain_name(name: &str) -> String {
    let comp = |c: &str| parts(c).into_iter().map(|(n, i)| i.map(|i| format!("{n}[{i}]")).unwrap_or(n)).collect::<Vec<_>>().join(".");
    name.split('/').map(comp).collect::<Vec<_>>().join("/")
}

fn clean(name: &str) -> &str {
    name.trim().trim_start_matches('\\')
}

impl Index {
    /// Merge the files (a later file overrides an earlier one with the same unit).
    pub fn build<'a>(files: impl Iterator<Item = &'a FileIndex>) -> Index {
        let mut idx = Index::default();
        let files: Vec<&FileIndex> = files.collect();
        let mut packages: HashMap<String, Names> = HashMap::new();
        for f in &files {
            for s in &f.subprograms {
                let known: &mut Vec<Signature> = idx.subprograms.entry(s.name.to_ascii_lowercase()).or_default();
                match known.iter_mut().find(|k| k.same(s)) {
                    Some(k) if k.package.is_empty() => *k = s.clone(),
                    Some(_) => {}
                    None => known.push(s.clone()),
                }
            }
            for (k, v) in &f.spelling {
                idx.spelling.entry(k.clone()).or_insert_with(|| v.clone());
            }
            for p in f.packages.iter().filter(|p| !p.body) {
                packages.insert(p.name.clone(), p.names.clone());
            }
        }
        idx.packages = packages.iter().map(|(k, v)| (k.clone(), Arc::new(v.clone()))).collect();
        for p in files.iter().flat_map(|f| &f.packages).filter(|p| p.body) {
            // the constants the package left open
            let n = packages.entry(p.name.clone()).or_default();
            for (k, v) in &p.names.values {
                if n.values.get(k).is_none_or(|x| x.text.is_empty()) {
                    n.values.insert(k.clone(), v.clone());
                }
            }
        }
        // `work.pkg.name` without a `use`: from all of them
        let mut global = Names::default();
        for p in files.iter().flat_map(|f| &f.packages).filter(|p| !p.body) {
            global.add(&packages[&p.name]);
        }
        let global = Arc::new(global);
        let packages: HashMap<String, Arc<Names>> = packages.into_iter().map(|(k, v)| (k, Arc::new(v))).collect();
        let outside = |uses: &[&Vec<String>]| -> Vec<Arc<Names>> { uses.iter().flat_map(|u| u.iter()).filter_map(|u| packages.get(u).cloned()).chain([global.clone()]).collect() };

        for e in files.iter().flat_map(|f| &f.entities) {
            // an entity wins over a component declaration of the same name
            if e.component && idx.entities.get(&e.name).is_some_and(|x| !x.component) {
                continue;
            }
            let mut e = e.clone();
            let mut names = (*e.names).clone();
            for g in &e.generics {
                names.constant(&g.name, &g.ty, g.default.as_deref().unwrap_or(""));
            }
            for p in &e.ports {
                names.objects.insert(p.name.clone(), p.ty.clone());
            }
            e.names = Arc::new(names);
            let mut layers = vec![e.names.clone()];
            layers.extend(outside(&[&e.uses]));
            e.env = Env::new(layers);
            for p in &mut e.ports {
                p.shape = shape_of(&p.ty, &e.env);
            }
            idx.entities.insert(e.name.clone(), e);
        }
        for a in files.iter().flat_map(|f| &f.archs) {
            let mut a = a.clone();
            let e = idx.entities.get(&a.entity);
            let mut layers = vec![a.names.clone(), e.map(|e| e.names.clone()).unwrap_or_default()];
            layers.extend(outside(&[&a.uses, e.map(|e| &e.uses).unwrap_or(&vec![])]));
            a.env = Env::new(layers);
            for s in &mut a.signals {
                s.shape = shape_of(&s.ty, &a.env);
            }
            if let Some(old) = idx.archs.insert(a.entity.clone(), a) {
                idx.others.insert((old.entity.clone(), old.name.clone()), old);
            }
        }
        idx
    }

    /// What `unit` sees, its generics at their defaults.
    pub fn env_for(&self, unit: &str) -> Env {
        self.archs.get(unit).map(|a| &a.env).or_else(|| self.entities.get(unit).map(|e| &e.env)).cloned().unwrap_or_default()
    }

    /// What an entity's ports see for an instance with this generic map
    /// (formal, actual), where the actuals are read with `outside`.
    pub fn env_of_instance(&self, unit: &str, generics: &[(String, String)], outside: &Env) -> Env {
        let Some(e) = self.entities.get(unit) else { return Env::default() };
        let map: Vec<(Option<String>, String)> = generics.iter().map(|(f, a)| (Some(f.trim().to_ascii_lowercase()), a.trim().to_string())).collect();
        e.env.given(0, given(e, &map, &[], outside))
    }

    pub fn ports(&self, entity: &str) -> Option<&[Sig]> {
        self.entities.get(&entity.to_ascii_lowercase()).map(|e| e.ports.as_slice())
    }

    /// The top, to go down from with [`Index::enter`].
    pub fn root(&self, top: &str) -> Place<'_> {
        let unit = top.to_ascii_lowercase();
        Place { arch: self.archs.get(&unit), env: self.env_for(&unit), unit }
    }

    /// The ports of an instance, sized for it.
    #[cfg_attr(not(blox_addon), allow(dead_code))]
    pub fn ports_at(&self, at: &Place) -> Vec<Sig> {
        self.entities.get(&at.unit).map(|e| e.ports.iter().map(|p| sized(p, &at.env)).collect()).unwrap_or_default()
    }

    /// The instance `inst` of the architecture that sees `at` (with the
    /// variables of the generates around it).
    pub fn enter(&self, inst: &Inst, at: &Env) -> Place<'_> {
        let named = inst.arch.as_ref().and_then(|a| self.others.get(&(inst.unit.clone(), a.clone())));
        let arch = named.or_else(|| self.archs.get(&inst.unit));
        let entity = self.entities.get(&inst.unit);
        let base = arch.map(|a| &a.env).or_else(|| entity.map(|e| &e.env)).cloned().unwrap_or_default();
        let env = match entity {
            Some(e) => base.given(arch.is_some() as usize, given(e, &inst.generics, &inst.ports, at)),
            None => base,
        };
        Place { unit: inst.unit.clone(), arch, env }
    }

    /// The instance a component of a path names.
    fn inst<'a>(&self, at: &Place<'a>, comp: &str) -> Result<(&'a Inst, Turn), String> {
        let parts = parts(comp);
        let ((label, _), scope) = parts.split_last().ok_or("empty name")?;
        let arch = at.arch.ok_or_else(|| format!("no architecture for {}", at.unit))?;
        let mut why = None;
        for i in arch.insts.iter().filter(|i| i.label == *label && arch.in_scope(&i.scope, scope)) {
            match arch.turn(&i.scope, scope, &at.env) {
                Ok(t) if t.off.is_none() => return Ok((i, t)),
                Ok(t) => why = why.or(t.off.map(|o| format!("{label} is not built here ({o})"))),
                Err(e) => why = why.or(Some(format!("{}: {e}", at.unit))),
            }
        }
        Err(why.unwrap_or_else(|| {
            if arch.gens.is_empty() {
                format!("{} has no instance {label}", at.unit)
            } else {
                format!("{} has no instance {label} (generate scopes are written for_gen[0].if_gen.{label})", at.unit)
            }
        }))
    }

    /// The instance at a path (`a/b[0].c/d`) from `top`.
    fn place(&self, top: &str, comps: &[&str]) -> Result<Place<'_>, String> {
        let mut at = self.root(top);
        for c in comps {
            let (i, t) = self.inst(&at, c)?;
            at = self.enter(i, &t.env);
        }
        Ok(at)
    }

    /// What the unit at `path` below `top` sees, its generics as they are
    /// there.
    pub fn env_at(&self, top: &str, path: &str) -> Option<Env> {
        let comps: Vec<&str> = path.split('/').filter(|c| !c.is_empty()).collect();
        self.place(top, &comps).ok().map(|p| p.env)
    }

    /// The unit at `path` below `top`, to look at or go on from.
    pub fn place_at(&self, top: &str, path: &str) -> Option<Place<'_>> {
        let comps: Vec<&str> = path.split('/').filter(|c| !c.is_empty()).collect();
        self.place(top, &comps).ok()
    }

    /// Resolve a net name used in a constraint: `inst/sub/sig[3]`.
    pub fn resolve(&self, top: &str, name: &str) -> Result<Net, String> {
        let comps: Vec<&str> = clean(name).split('/').collect();
        let (last, path) = comps.split_last().ok_or("empty name")?;
        let at = self.place(top, path)?;
        let (whole, bit) = split_index(last);
        let parts = parts(whole);
        let ((base, _), scope) = parts.split_last().ok_or("empty name")?;
        let mut found = None;
        if let Some(a) = at.arch {
            for s in a.signals.iter().filter(|s| s.name == *base && a.in_scope(&s.scope, scope)) {
                let t = a.turn(&s.scope, scope, &at.env)?;
                let off = t.off.is_some();
                let shape = shape_of(&s.ty, &t.env);
                if found.is_none() || !off {
                    found = Some((Sig { shape, ..s.clone() }, t.env));
                }
                if !off {
                    break;
                }
            }
        }
        if found.is_none() && scope.is_empty() {
            let p = self.entities.get(&at.unit).and_then(|e| e.ports.iter().find(|p| p.name == *base));
            found = p.map(|p| (sized(p, &at.env), at.env.clone()));
        }
        let (sig, env) = found.ok_or_else(|| format!("{} has no signal or port {base}", at.unit))?;
        if let Some(i) = bit {
            if sig.shape.is_bit() {
                return Err(format!("{base} is a single bit: no index"));
            }
            if !sig.shape.contains(i) {
                return Err(format!("{base}({}) has no bit {i}", range_text(&sig.shape)));
            }
        }
        Ok(Net { unit: at.unit, sig, env })
    }

    /// The entity of the instance at a path from `top` ("" = `top` itself).
    #[cfg_attr(not(blox_addon), allow(dead_code))]
    pub fn unit_at(&self, top: &str, path: &str) -> Option<String> {
        let comps: Vec<&str> = path.split('/').filter(|c| !c.is_empty()).collect();
        self.place(top, &comps).ok().map(|p| p.unit)
    }

    /// The same: the entity that has it, and the signal.
    pub fn resolve_net(&self, top: &str, name: &str) -> Result<(String, Sig), String> {
        self.resolve(top, name).map(|n| (n.unit, n.sig))
    }

    /// The name synthesis will most likely give a net named in a constraint:
    /// a port of an instance is one net with what the port map connects it
    /// to above, and the flattened design keeps the upper name
    /// (`inst/sub/clk_o` mapped to `sig(0)` in `inst` -> `inst/sig[0]`).
    /// Climbs while the upper side is a port too; None when the name is not
    /// a port, or the connection is not a plain signal (or one bit of it).
    pub fn synth_name(&self, top: &str, name: &str) -> Option<String> {
        let mut comps: Vec<String> = clean(name).split('/').map(String::from).collect();
        let mut changed = false;
        for _ in 0..DEEPEST {
            let (last, path) = comps.split_last()?;
            let refs: Vec<&str> = path.iter().map(|s| s.as_str()).collect();
            let at = self.place(top, &refs).ok()?;
            let (base, idx) = split_index(last);
            let low = base.to_ascii_lowercase();
            // a signal of the architecture: that is the name
            if base.contains('.') || at.arch.is_some_and(|a| a.signals.iter().any(|s| s.name == low)) {
                break;
            }
            let port = self.entities.get(&at.unit).and_then(|e| e.ports.iter().find(|p| p.name == low));
            // up to an input of the top: the net is its input buffer's, `<port>_c`
            if path.is_empty() {
                if !changed {
                    return None;
                }
                if port.is_some_and(|p| p.dir == "in") {
                    comps = vec![format!("{base}_c{}", idx.map(|i| format!("[{i}]")).unwrap_or_default())];
                }
                break;
            }
            let port = port?;
            // the instance one level up, and what its map connects the port to
            let (inst_comp, upper) = path.split_last()?;
            let urefs: Vec<&str> = upper.iter().map(|s| s.as_str()).collect();
            let parent = self.place(top, &urefs).ok()?;
            let (inst, turn) = self.inst(&parent, inst_comp).ok()?;
            let nth = self.entities.get(&at.unit)?.ports.iter().position(|p| p.name == low);
            let mut maps = inst.ports.iter().enumerate().filter(|(k, (f, _))| match f {
                Some(f) => *f == low,
                None => Some(*k) == nth,
            });
            let actual = maps.next()?.1 .1.trim();
            // (in pieces: `a(0) => x, a(1) => y`)
            if maps.next().is_some() {
                return None;
            }
            // `sig`, or one bit `sig(3)`, `sig(i)`
            let simple = |s: &str| !s.is_empty() && s != "open" && s.chars().all(|c| c.is_alphanumeric() || c == '_');
            let (sig, bit) = match actual.split_once('(') {
                None if simple(actual) => match idx {
                    Some(_) if port.shape.is_bit() => return None,
                    i => (actual, i),
                },
                Some((sig, rest)) if simple(sig.trim()) && idx.is_none() => (sig.trim(), Some(eval(rest.strip_suffix(')')?, &turn.env)?)),
                _ => return None,
            };
            // declared in a generate around the instance: under its name
            let depth = parent.arch?.signals.iter().find(|s| s.name == sig && inst.scope.starts_with(&s.scope)).map_or(0, |s| s.scope.len());
            let scope: String = turn.prefix.split_inclusive('.').take(depth).collect();
            comps = upper.iter().cloned().chain([format!("{scope}{sig}{}", bit.map(|i| format!("[{i}]")).unwrap_or_default())]).collect();
            changed = true;
        }
        changed.then(|| comps.join("/"))
    }

    /// Completion of a hierarchical name: the children of the scope typed
    /// so far (`inst/` -> its instances, signals and ports).
    pub fn net_children(&self, top: &str, typed: &str) -> Vec<(String, String)> {
        let dir = typed.rfind('/').map(|i| &typed[..i + 1]).unwrap_or("");
        let comps: Vec<&str> = dir.trim_end_matches('/').split('/').filter(|s| !s.is_empty()).collect();
        let Ok(at) = self.place(top, &comps) else { return Vec::new() };
        let mut out = Vec::new();
        if let Some(a) = at.arch {
            let built = |scope: &[usize]| a.turns(scope, &at.env, &|_| vec![]).into_iter().filter(|t| t.off.is_none()).map(|t| t.prefix);
            for i in &a.insts {
                out.extend(built(&i.scope).map(|p| (format!("{dir}{p}{}/", i.label), format!("instance of {}", i.unit))));
            }
            for s in &a.signals {
                out.extend(built(&s.scope).map(|p| (format!("{dir}{p}{}", s.name), format!("signal {}", s.ty))));
            }
        }
        for p in self.entities.get(&at.unit).iter().flat_map(|e| &e.ports) {
            out.push((format!("{dir}{}", p.name), format!("port {} {}", p.dir, p.ty)));
        }
        out
    }

    /// Instance tree from `top`: one row for each instance as written, a
    /// for-generate with its range (`gen[0..3].inst`).
    pub fn hierarchy(&self, top: &str) -> Vec<Row> {
        fn go(idx: &Index, at: &Place, depth: usize, out: &mut Vec<Row>, seen: &mut Vec<String>) {
            if depth > DEEPEST || seen.contains(&at.unit) {
                return;
            }
            let Some(a) = at.arch else { return };
            seen.push(at.unit.clone());
            for i in &a.insts {
                let turns = a.turns(&i.scope, &at.env, &|_| vec![]);
                let turn = turns.iter().find(|t| t.off.is_none()).or(turns.first());
                let mut env = at.env.clone();
                let mut label = String::new();
                for g in i.scope.iter().filter_map(|g| a.gens.get(*g)) {
                    label += &g.label;
                    if let GenKind::For { var, range } = &g.kind {
                        label += &match range_of(range, &env) {
                            Some(r) if r.len() > 1 => format!("[{}..{}]", r.low(), r.high()),
                            Some(r) if r.len() == 1 => format!("[{}]", r.low()),
                            Some(_) => "[]".into(),
                            None => "[?]".into(),
                        };
                        if let Some((_, v)) = turn.and_then(|t| t.vars.iter().find(|(n, _)| n == var)) {
                            env = with_var(&env, var, *v);
                        }
                    }
                    label.push('.');
                }
                let off = match turn {
                    Some(t) => t.off.clone(),
                    None => Some("a generate without iterations".to_string()),
                };
                out.push(Row { depth, label: label + &i.label, unit: i.unit.clone(), off: off.clone() });
                if off.is_none() {
                    go(idx, &idx.enter(i, turn.map(|t| &t.env).unwrap_or(&at.env)), depth + 1, out, seen);
                }
            }
            seen.pop();
        }
        let at = self.root(top);
        let mut out = vec![Row { depth: 0, label: at.unit.clone(), unit: at.unit.clone(), off: None }];
        go(self, &at, 1, &mut out, &mut Vec::new());
        out
    }

    /// Instance paths (`a/b`) at which entity `unit` is instantiated under `top`.
    pub fn instance_paths(&self, top: &str, unit: &str) -> Vec<String> {
        fn go(idx: &Index, at: &Place, prefix: &str, unit: &str, seen: &mut Vec<String>, out: &mut Vec<String>) {
            if seen.len() > DEEPEST || seen.contains(&at.unit) || out.len() >= MANY {
                return;
            }
            let Some(a) = at.arch else { return };
            seen.push(at.unit.clone());
            for i in &a.insts {
                for t in a.turns(&i.scope, &at.env, &|_| vec![]).into_iter().filter(|t| t.off.is_none()) {
                    let p = format!("{prefix}{}{}", t.prefix, i.label);
                    if i.unit == unit {
                        out.push(p.clone());
                    }
                    go(idx, &idx.enter(i, &t.env), &format!("{p}/"), unit, seen, out);
                }
            }
            seen.pop();
        }
        let unit = unit.to_ascii_lowercase();
        let at = self.root(top);
        if unit == at.unit {
            return vec![String::new()];
        }
        let mut out = Vec::new();
        go(self, &at, "", &unit, &mut Vec::new(), &mut out);
        out
    }

    /// Why synthesis would drop `name` (`inst/sub/sig`): an output port mapped
    /// to `open` / left out of the port map, or a signal that nothing reads.
    /// None when it looks used (or cannot be resolved).
    #[cfg_attr(not(blox_addon), allow(dead_code))]
    pub fn why_unused(&self, top: &str, name: &str) -> Option<String> {
        let comps: Vec<&str> = clean(name).split('/').collect();
        let (_, path) = comps.split_last()?;
        let (unit, sig) = self.resolve_net(top, name).ok()?;
        let base = &sig.name;
        // a port of an instance: how the parent maps it
        if !sig.dir.is_empty() {
            let (label_c, parent_path) = path.split_last()?;
            let parent = self.place(top, parent_path).ok()?;
            let (inst, turn) = self.inst(&parent, label_c).ok()?;
            let label = &inst.label;
            if sig.dir != "out" && sig.dir != "buffer" {
                return None;
            }
            let file = parent.arch?.file.file_name()?.to_string_lossy();
            let named = inst.ports.iter().any(|(f, _)| f.is_some());
            let line = inst.line + 1;
            return match inst.ports.iter().find(|(f, _)| f.as_ref() == Some(base)) {
                Some((_, act)) if act == "open" => Some(format!("{label}.{base} is mapped to open ({file}:{line}): nothing uses it")),
                None if named => Some(format!("{label}.{base} is not in the port map ({file}:{line}): nothing uses it")),
                Some((_, act)) => {
                    // the port drives a signal of the parent: is that one read?
                    let act = act.trim().split(['(', ' ']).next().unwrap_or("");
                    let depth = parent.arch?.signals.iter().find(|s| s.name == act && inst.scope.starts_with(&s.scope)).map_or(0, |s| s.scope.len());
                    let scope: String = turn.prefix.split_inclusive('.').take(depth).collect();
                    let up = parent_path.iter().map(|p| format!("{p}/")).collect::<String>();
                    self.why_unused(top, &format!("{up}{scope}{act}")).map(|w| format!("{label}.{base} drives {w}"))
                }
                _ => None,
            };
        }
        // a signal: count the places that read it
        let a = self.archs.get(&unit)?;
        let text = crate::vhdfile::text(&a.file)?;
        let word = regex::Regex::new(&format!(r"(?i)\b{}\b", regex::escape(base))).ok()?;
        let target = regex::Regex::new(&format!(r"(?i)\b{}\b\s*(\([^;]*?\))?\s*<=", regex::escape(base))).ok()?;
        let mut uses = 0usize;
        for l in text.lines() {
            let code = l.split("--").next().unwrap_or("");
            let lc = code.trim_start().to_ascii_lowercase();
            if lc.starts_with("signal ") {
                continue;
            }
            uses += word.find_iter(code).count();
            uses = uses.saturating_sub(target.find_iter(code).count());
        }
        // `formal => sig` on output ports drive it
        for i in &a.insts {
            let child = self.entities.get(&i.unit);
            for (f, act) in &i.ports {
                let dir = f.as_ref().and_then(|f| child.and_then(|c| c.ports.iter().find(|p| p.name == *f))).map(|p| p.dir.as_str());
                if matches!(dir, Some("out") | Some("buffer")) && act.trim() == base {
                    uses = uses.saturating_sub(1);
                }
            }
        }
        (uses == 0).then(|| format!("signal {base} is never read ({}:{}): nothing uses it", a.file.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default(), sig.line))
    }
}

/// A port with the shape it has for an instance.
fn sized(p: &Sig, env: &Env) -> Sig {
    Sig { shape: shape_of(env.object_type(&p.name).unwrap_or(&p.ty), env), ..p.clone() }
}

/// What an instance gives its entity: the actual generics, and to a port
/// without a range of its own that of what is connected to it.
fn given(e: &Entity, generics: &[(Option<String>, String)], ports: &[(Option<String>, String)], at: &Env) -> Names {
    let mut out = Names::default();
    for (k, (f, actual)) in generics.iter().enumerate() {
        let g = match f {
            Some(f) => e.generics.iter().find(|g| g.name == *f),
            None => e.generics.get(k),
        };
        if let Some(g) = g.filter(|_| actual != "open" && !actual.is_empty()) {
            out.values.insert(g.name.clone(), Value { ty: g.ty.clone(), text: actual.clone(), env: Some(at.clone()) });
        }
    }
    for (k, (f, actual)) in ports.iter().enumerate() {
        let p = match f {
            Some(f) => e.ports.iter().find(|p| p.name == *f),
            None => e.ports.get(k),
        };
        let Some(p) = p.filter(|p| is_open_array(&p.ty, &e.env)) else { continue };
        // connected in pieces: its range is not one of theirs
        if f.is_some() && ports.iter().filter(|(g, _)| g == f).count() > 1 {
            continue;
        }
        if let Some(r) = actual_range(actual, at) {
            out.objects.insert(p.name.clone(), format!("{}({})", split_type(&p.ty).0, r.text()));
        }
    }
    out
}
