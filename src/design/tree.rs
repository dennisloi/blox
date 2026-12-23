//! The index of a file from `vhdl_lang`'s syntax tree: every construct of
//! the language, as it is nested. Only for a file without syntax errors; the
//! others go through the token scanner ([`super::scan`]).
//!
//! Types, expressions and port maps are kept as text, taken from the tokens
//! the scanner makes: both readers write them alike.

use super::scan::{formal_name, join, targets, Decls, Tok, T};
use super::{Arch, Assign, Entity, FileIndex, Gen, GenKind, Generic, Inst, Package, Proc, Shape, Sig};
use std::path::Path;
use vhdl_lang::ast::token_range::WithTokenSpan;
use vhdl_lang::ast::*;
use vhdl_lang::{Diagnostic, HasTokenSpan, Source, Token, TokenAccess, TokenId, TokenSpan, VHDLParser, VHDLStandard};

thread_local! {
    static PARSER: VHDLParser = VHDLParser::new(VHDLStandard::VHDL2008);
}

struct Reader<'a> {
    toks: &'a [Tok],
    /// where each line starts (in chars)
    lines: &'a [usize],
    /// vhdl_lang's tokens of the unit
    ctx: &'a [Token],
    file: &'a Path,
}

/// None: it does not parse.
pub(super) fn read(text: &str, toks: &[Tok], file: &Path) -> Option<FileIndex> {
    // it reads Latin-1 and counts in UTF-16: a comment may hold anything
    let plain: String = text.chars().map(|c| if (c as u32) < 256 { c } else { '?' }).collect();
    let mut errors: Vec<Diagnostic> = Vec::new();
    let tree = crate::log::guarded("vhdl_lang", || PARSER.with(|p| p.parse_design_source(&Source::inline(file, &plain), &mut errors)))?;
    if !errors.is_empty() || tree.design_units.is_empty() {
        return None;
    }
    let mut lines = vec![0];
    let cs: Vec<char> = plain.chars().collect();
    for (k, c) in cs.iter().enumerate() {
        if *c == '\n' || (*c == '\r' && cs.get(k + 1) != Some(&'\n')) {
            lines.push(k + 1);
        }
    }
    let mut out = FileIndex { parsed: true, ..Default::default() };
    for (ctx, unit) in &tree.design_units {
        Reader { toks, lines: &lines, ctx, file }.unit(unit, &mut out);
    }
    Some(out)
}

fn lower(s: impl std::fmt::Display) -> String {
    s.to_string().to_ascii_lowercase()
}

impl Reader<'_> {
    /// Where a token starts and ends (in chars), and its line.
    fn place(&self, t: TokenId) -> (usize, usize, u32) {
        let r = self.ctx.get_pos(t).range();
        let at = |p: vhdl_lang::Position| self.lines.get(p.line as usize).copied().unwrap_or(0) + p.character as usize;
        (at(r.start), at(r.end), r.start.line)
    }

    fn line(&self, t: TokenId) -> u32 {
        self.place(t).2
    }

    /// The text of the tokens from char `a` to `b`.
    fn between(&self, a: usize, b: usize) -> String {
        let st = self.toks.partition_point(|t| t.pos < a);
        let en = self.toks.partition_point(|t| t.pos < b);
        join(self.toks[st..en.max(st)].iter().map(|t| &t.t))
    }

    fn text(&self, s: TokenSpan) -> String {
        self.between(self.place(s.start_token).0, self.place(s.end_token).1)
    }

    fn unit(&self, unit: &AnyDesignUnit, out: &mut FileIndex) {
        match unit {
            AnyDesignUnit::Primary(AnyPrimaryUnit::Entity(e)) => {
                let mut x = Entity::new(&lower(&e.ident.tree.item), self.file, self.line(e.get_start_token()));
                x.uses = self.context(&e.context_clause);
                self.header(&e.generic_clause, &e.port_clause, &mut x);
                let mut d = Decls::default();
                self.declarations(&e.decl, &[], &mut d);
                x.names = d.names.into();
                out.uses(&x.uses);
                out.entities.push(x);
            }
            AnyDesignUnit::Primary(AnyPrimaryUnit::Package(p)) => {
                let mut d = Decls::default();
                self.declarations(&p.decl, &[], &mut d);
                out.uses(&self.context(&p.context_clause));
                out.package(Package { name: lower(&p.ident.tree.item), body: false, names: d.names }, d.comps);
            }
            AnyDesignUnit::Secondary(AnySecondaryUnit::PackageBody(p)) => {
                let mut d = Decls::default();
                self.declarations(&p.decl, &[], &mut d);
                out.uses(&self.context(&p.context_clause));
                out.package(Package { name: lower(&p.ident.tree.item), body: true, names: d.names }, d.comps);
            }
            AnyDesignUnit::Secondary(AnySecondaryUnit::Architecture(b)) => {
                let mut a = Arch::new(&lower(&b.ident.tree.item), &lower(&b.entity_name.item.item), self.file);
                a.uses = self.context(&b.context_clause);
                a.begin_pos = Some(self.place(b.begin_token).0);
                let mut d = Decls::default();
                self.declarations(&b.decl, &[], &mut d);
                self.statements(&b.statements, &mut a, &mut d, &[]);
                out.arch(a, d);
            }
            _ => {}
        }
    }

    /// The packages of the `use` clauses.
    fn context(&self, c: &ContextClause) -> Vec<String> {
        let mut out = Vec::new();
        for item in c {
            if let ContextItem::Use(u) = item {
                for n in &u.name_list {
                    let t = self.text(n.span);
                    let p: Vec<&str> = t.split('.').collect();
                    if let [lib, pkg, ..] = p.as_slice() {
                        super::add_use(&mut out, lib, pkg);
                    }
                }
            }
        }
        out
    }

    fn header(&self, generics: &Option<InterfaceList>, ports: &Option<InterfaceList>, e: &mut Entity) {
        for (list, generic) in [(generics, true), (ports, false)] {
            for item in list.iter().flat_map(|l| &l.items) {
                let InterfaceDeclaration::Object(o) = item else { continue };
                let (dir, ty, default) = match &o.mode {
                    ModeIndication::Simple(m) => {
                        let dir = match m.mode.as_ref().map(|m| m.item) {
                            None | Some(Mode::In) => "in",
                            Some(Mode::Out) => "out",
                            Some(Mode::InOut) => "inout",
                            Some(Mode::Buffer) => "buffer",
                            Some(Mode::Linkage) => "linkage",
                        };
                        (dir, self.subtype(&m.subtype_indication), m.expression.as_ref().map(|x| self.text(x.span)))
                    }
                    ModeIndication::View(v) => ("inout", self.text(v.name.span), None),
                };
                for id in &o.idents {
                    let name = lower(&id.tree.item);
                    if generic {
                        e.generics.push(Generic { name, ty: ty.clone(), default: default.clone() });
                    } else {
                        e.ports.push(Sig { name, dir: dir.into(), ty: ty.clone(), shape: Shape::Unknown, line: self.line(id.tree.token), scope: vec![] });
                    }
                }
            }
        }
    }

    fn subtype(&self, s: &SubtypeIndication) -> String {
        let end = s.constraint.as_ref().map(|c| c.span.end_token).unwrap_or(s.type_mark.span.end_token);
        self.text(TokenSpan::new(s.type_mark.span.start_token, end))
    }

    fn declarations(&self, decls: &[WithTokenSpan<Declaration>], scope: &[usize], out: &mut Decls) {
        for d in decls {
            match &d.item {
                Declaration::Object(o) if matches!(o.class, ObjectClass::Constant | ObjectClass::Signal) => {
                    let ty = self.subtype(&o.subtype_indication);
                    for id in &o.idents {
                        let name = lower(&id.tree.item);
                        if o.class == ObjectClass::Constant {
                            out.names.constant(&name, &ty, &o.expression.as_ref().map(|x| self.text(x.span)).unwrap_or_default());
                        } else {
                            out.names.objects.insert(name.clone(), ty.clone());
                            out.signals.push(Sig { name, dir: String::new(), ty: ty.clone(), shape: Shape::Unknown, line: self.line(id.tree.token), scope: scope.to_vec() });
                        }
                    }
                }
                Declaration::Type(t) => {
                    if matches!(t.def, TypeDefinition::Protected(_) | TypeDefinition::ProtectedBody(_) | TypeDefinition::Incomplete(_)) {
                        continue;
                    }
                    let Some(is) = t.is_token() else { continue };
                    // to the `;`; a record's name after `end record` is not its type
                    let end = match t.end_ident_pos {
                        Some(n) => self.place(n).0,
                        None => self.place(d.span.end_token).0,
                    };
                    let def = self.between(self.place(is).1, end);
                    out.names.types.insert(lower(&t.ident.tree.item), def);
                }
                Declaration::Component(c) => {
                    let mut e = Entity::new(&lower(&c.ident.tree.item), self.file, self.line(c.get_start_token()));
                    e.component = true;
                    self.header(&c.generic_list, &c.port_list, &mut e);
                    out.comps.push(e);
                }
                _ => {}
            }
        }
    }

    fn statements(&self, list: &[LabeledConcurrentStatement], a: &mut Arch, d: &mut Decls, scope: &[usize]) {
        for s in list {
            let label = s.label.tree.as_ref().map(|l| lower(&l.item));
            let line = s.label.tree.as_ref().map(|l| self.line(l.token)).unwrap_or_else(|| self.line(s.statement.span.start_token));
            let named = label.clone().unwrap_or_default();
            match &s.statement.item {
                ConcurrentStatement::Instance(i) => {
                    let (name, arch) = match &i.unit {
                        InstantiatedUnit::Entity(n, arch) => (n, arch.as_ref().map(|x| lower(&x.item.item))),
                        InstantiatedUnit::Component(n) | InstantiatedUnit::Configuration(n) => (n, None),
                    };
                    let unit = self.text(name.span).rsplit('.').next().unwrap_or("").to_string();
                    a.insts.push(Inst { label: named, unit, arch, scope: scope.to_vec(), line, generics: self.map(&i.generic_map), ports: self.map(&i.port_map) });
                }
                ConcurrentStatement::ForGenerate(g) => {
                    // from after `in` to `generate`
                    let range = self.between(self.place(g.index_name.tree.token + 1).1, self.place(g.generate_token).0);
                    let kind = GenKind::For { var: lower(&g.index_name.tree.item), range };
                    self.body(named, kind, &g.body, a, d, scope);
                }
                ConcurrentStatement::IfGenerate(g) => {
                    let mut before = Vec::new();
                    for c in &g.conds.conditionals {
                        let cond = self.text(c.condition.span);
                        self.body(named.clone(), GenKind::If { before: before.clone(), cond: Some(cond.clone()) }, &c.item, a, d, scope);
                        before.push(cond);
                    }
                    if let Some((body, _)) = &g.conds.else_item {
                        self.body(named, GenKind::If { before, cond: None }, body, a, d, scope);
                    }
                }
                ConcurrentStatement::CaseGenerate(g) => {
                    let on = self.text(g.sels.expression.span);
                    let mut before = Vec::new();
                    for alt in &g.sels.alternatives {
                        let (Some(first), Some(last)) = (alt.choices.first(), alt.choices.last()) else { continue };
                        let cond = super::choice(&on, &self.text(TokenSpan::new(first.span.start_token, last.span.end_token)));
                        self.body(named.clone(), GenKind::If { before: before.clone(), cond: cond.clone() }, &alt.item, a, d, scope);
                        before.extend(cond);
                    }
                }
                ConcurrentStatement::Block(b) => {
                    a.gens.push(Gen { label: named, kind: GenKind::Block });
                    let mut inner = scope.to_vec();
                    inner.push(a.gens.len() - 1);
                    self.declarations(&b.decl, &inner, d);
                    self.statements(&b.statements, a, d, &inner);
                }
                ConcurrentStatement::Process(p) => {
                    // from after `process` to its `end`
                    let start = s.statement.span.start_token + p.postponed as usize;
                    a.procs.push(Proc { label, line: self.line(start), scope: scope.to_vec(), body: self.between(self.place(start).1, self.place(p.end_token).0) });
                    let n = a.procs.len() - 1;
                    // (a procedure of its own drives signals for it)
                    for d in &p.decl {
                        if let Declaration::SubprogramBody(b) = &d.item {
                            self.sequence(&b.statements, a, scope, n);
                        }
                    }
                    self.sequence(&p.statements, a, scope, n);
                }
                ConcurrentStatement::Assignment(x) => self.assignment(&x.assignment, s.statement.span, a, scope, None),
                _ => {}
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn body(&self, label: String, kind: GenKind, body: &GenerateBody, a: &mut Arch, d: &mut Decls, scope: &[usize]) {
        a.gens.push(Gen { label, kind });
        let mut inner = scope.to_vec();
        inner.push(a.gens.len() - 1);
        if let Some((decl, _)) = &body.decl {
            self.declarations(decl, &inner, d);
        }
        self.statements(&body.statements, a, d, &inner);
    }

    fn sequence(&self, list: &[LabeledSequentialStatement], a: &mut Arch, scope: &[usize], process: usize) {
        for s in list {
            match &s.statement.item {
                SequentialStatement::SignalAssignment(x) => self.assignment(x, s.statement.span, a, scope, Some(process)),
                SequentialStatement::If(i) => {
                    for c in &i.conds.conditionals {
                        self.sequence(&c.item, a, scope, process);
                    }
                    if let Some((e, _)) = &i.conds.else_item {
                        self.sequence(e, a, scope, process);
                    }
                }
                SequentialStatement::Case(c) => c.alternatives.iter().for_each(|x| self.sequence(&x.item, a, scope, process)),
                SequentialStatement::Loop(l) => self.sequence(&l.statements, a, scope, process),
                _ => {}
            }
        }
    }

    fn assignment(&self, x: &SignalAssignment, whole: TokenSpan, a: &mut Arch, scope: &[usize], process: Option<usize>) {
        let before = match &x.rhs {
            AssignmentRightHand::Selected(s) => self.text(s.expression.span) + ",",
            _ => String::new(),
        };
        // from after `<=` to the `;`
        let rhs = self.between(self.place(x.target.span.end_token + 1).1, self.place(whole.end_token).0);
        a.assigns.push(Assign { targets: targets(&self.text(x.target.span)), rhs: before + &rhs, scope: scope.to_vec(), process });
    }

    fn map(&self, m: &Option<MapAspect>) -> Vec<(Option<String>, String)> {
        let Some(m) = m else { return vec![] };
        m.list
            .items
            .iter()
            .map(|x| {
                let formal = x.formal.as_ref().and_then(|f| {
                    let toks = super::scan::tokenize_plain(&self.text(f.span));
                    let words: Vec<&str> = toks.iter().filter_map(|t| if let T::Id(w) = t { Some(w.as_str()) } else { None }).collect();
                    formal_name(&words)
                });
                (formal, self.text(x.actual.span))
            })
            .collect()
    }
}
