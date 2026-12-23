//! Block templates: the "shapes" of the editor.
//!
//! A template is a header line made of literal text and editable fields,
//! zero or more bodies (slots that hold child rows, like the C-shaped
//! blocks in Scratch) and an optional footer that is generated from the
//! fields (e.g. `end entity <name>;`).
//!
//! Everything about the VHDL constructs lives in the `TEMPLATES` table, so
//! adding a construct means adding one entry here.

use serde::{Deserialize, Serialize};

/// The syntactic region a list of rows lives in. Decides which keywords
/// turn into which blocks and what a fresh row looks like.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Ctx {
    Design,
    Generic,
    Port,
    /// The parameters of a function or procedure.
    Param,
    Decl,
    /// The elements of a record type.
    Record,
    Concurrent,
    Sequential,
    CaseAlt,
    Elsif,
    /// `elsif c generate`
    GenElsif,
    Assoc,
    /// `a when "01",` of a selected assignment.
    Choice,
    /// The further branches of `y <= a when c else b when d else e`.
    Branch,
    /// Lattice preference file (.lpf), one preference per row.
    Lpf,
    /// SDC / LDC constraints, one command per row.
    Sdc,
    /// Plain text: raw rows only.
    Text,
}

impl Ctx {
    pub fn name(self) -> &'static str {
        match self {
            Ctx::Design => "design unit",
            Ctx::Generic => "generic",
            Ctx::Port => "port",
            Ctx::Param => "parameter",
            Ctx::Decl => "declaration",
            Ctx::Record => "record element",
            Ctx::Concurrent => "concurrent statement",
            Ctx::Sequential => "sequential statement",
            Ctx::CaseAlt => "case alternative",
            Ctx::Elsif | Ctx::GenElsif => "elsif branch",
            Ctx::Choice => "choice",
            Ctx::Assoc => "association",
            Ctx::Branch => "when/else branch",
            Ctx::Lpf => "LPF preference",
            Ctx::Sdc => "SDC constraint",
            Ctx::Text => "text",
        }
    }
}

/// Colour category (Scratch style: one colour per family of blocks).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cat {
    Library,
    Unit,
    Interface,
    Decl,
    Process,
    Control,
    Assign,
    Instance,
    Comment,
    Section,
}

#[derive(Debug)]
pub enum FieldKind {
    /// A single identifier; space jumps to the next field.
    Ident,
    /// A subtype indication, e.g. `std_logic_vector(7 downto 0)`.
    Type,
    /// Free expression.
    Expr,
    /// One of a fixed set of words; Ctrl-a / Ctrl-x cycles.
    Choice(&'static [&'static str]),
    /// Reference to something declared elsewhere (a clock, an entity):
    /// like Ident, but names are suggested while typing.
    Name,
    /// Free text (comments, section titles): no structure recognition.
    Text,
}

#[derive(Debug)]
pub struct FieldDef {
    /// Also used as placeholder text.
    pub name: &'static str,
    pub kind: FieldKind,
    /// Optional fields vanish (together with prefix/suffix) when empty.
    pub optional: bool,
    /// (one that starts with a line end is on a line of its own)
    pub prefix: &'static str,
    pub suffix: &'static str,
    pub emit: Emit,
}

/// The kinds of names (`Template::declares`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Declares {
    /// Signals, constants, variables, ports, generics, parameters, aliases.
    Object,
    Type,
    Subprogram,
    Component,
}

/// Where a field is printed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Emit {
    /// Where it stands in the header.
    Header,
    /// In the header; a value on several lines starts on a line of its own.
    Below,
    /// Not in the header: only through `{n}` references in the open / close
    /// lines of the bodies (the clock of a clocked process).
    Lines,
    /// In the header while body `n` has no rows, else in that body's close
    /// line (`function f return t is`, `function f (` … `) return t is`).
    Without(usize),
}

#[derive(Debug)]
pub enum Seg {
    Lit(&'static str),
    Field(FieldDef),
    /// Footer only: repeat the value of header field `n`, preceded by the
    /// given text when non-empty.
    Mirror(usize, &'static str),
    /// `work.`, unless the field after it names its own library
    /// (`test_lib.x`).
    Work,
    /// Editor-only label (not compiled), e.g. `reset` before a parameter.
    Ui(&'static str),
    /// Fixed text that depends on body `n`: the first with rows in it, the
    /// second without.
    Body(usize, &'static str, &'static str),
}

#[derive(Debug)]
pub struct BodyDef {
    pub label: &'static str,
    pub ctx: Ctx,
    /// Row printed before the children (`port (`, `begin`, `else`).
    pub open: &'static str,
    /// Row printed after the children (`);`).
    pub close: &'static str,
    /// Separator placed between children (`;` for ports, `,` for maps).
    pub sep: Option<&'static str>,
    /// An optional body disappears from the output when empty.
    pub optional: bool,
    /// Show a `+ label` placeholder row when empty.
    pub ghost: bool,
    /// Children are emitted at the block's own indentation (elsif chain).
    pub inline: bool,
    /// Nesting of the children relative to the block (default 1, lists 2).
    pub depth: Option<usize>,
    /// The header line goes on in the children: they start in the column of
    /// this header field, and `close` ends the last one's line (no row of its
    /// own). Without rows the block is a row like any other.
    pub hang: Option<usize>,
}

#[derive(Debug)]
pub struct Template {
    pub id: &'static str,
    pub title: &'static str,
    /// Words that, typed at the start of an empty row followed by a space,
    /// transform the row into this block.
    pub triggers: &'static [&'static str],
    /// Regions this block may appear in.
    pub ctxs: &'static [Ctx],
    /// Regions where a new row starts out as this block.
    pub default_in: &'static [Ctx],
    pub cat: Cat,
    pub header: &'static [Seg],
    pub bodies: &'static [BodyDef],
    /// Body that `o` / Enter on the header opens into.
    pub primary: usize,
    /// Field focused after the block is created from its trigger.
    pub focus: usize,
    /// Field with the name of what it declares (or its label).
    pub name: usize,
    pub footer: &'static [Seg],
}

const fn lit(s: &'static str) -> Seg {
    Seg::Lit(s)
}
const fn fld(name: &'static str, kind: FieldKind) -> Seg {
    Seg::Field(FieldDef { name, kind, optional: false, prefix: "", suffix: "", emit: Emit::Header })
}
const fn param(name: &'static str, kind: FieldKind) -> Seg {
    Seg::Field(FieldDef { name, kind, optional: false, prefix: "", suffix: "", emit: Emit::Lines })
}
const fn opt(name: &'static str, kind: FieldKind, prefix: &'static str, suffix: &'static str) -> Seg {
    Seg::Field(FieldDef { name, kind, optional: true, prefix, suffix, emit: Emit::Header })
}
const fn body(label: &'static str, ctx: Ctx) -> BodyDef {
    BodyDef { label, ctx, open: "", close: "", sep: None, optional: false, ghost: true, inline: false, depth: None, hang: None }
}
impl BodyDef {
    const fn open(mut self, s: &'static str) -> Self {
        self.open = s;
        self
    }
    const fn close(mut self, s: &'static str) -> Self {
        self.close = s;
        self
    }
    const fn sep(mut self, s: &'static str) -> Self {
        self.sep = Some(s);
        self
    }
    const fn optional(mut self) -> Self {
        self.optional = true;
        self
    }
    const fn hidden(mut self) -> Self {
        self.ghost = false;
        self
    }
    const fn inline(mut self) -> Self {
        self.inline = true;
        self
    }
    const fn depth(mut self, d: usize) -> Self {
        self.depth = Some(d);
        self
    }
    const fn hang(mut self, field: usize) -> Self {
        self.hang = Some(field);
        self
    }
}

use FieldKind::{Choice, Expr, Ident, Name, Text, Type};

const MODES: &[&str] = &["in", "out", "inout", "buffer"];
const CLASSES: &[&str] = &["signal", "constant", "variable", "file"];
const PARAM_MODES: &[&str] = &["in", "out", "inout"];
const PURITY: &[&str] = &["pure", "impure"];
/// What an attribute can be given to.
const ATTRIBUTED: &[&str] = &["signal", "label", "entity", "architecture", "component", "constant", "variable", "type", "subtype", "procedure", "function", "package", "literal", "file"];
const SEVERITIES: &[&str] = &["note", "warning", "error", "failure"];

const T: Template = Template {
    id: "",
    title: "",
    triggers: &[],
    ctxs: &[],
    default_in: &[],
    cat: Cat::Assign,
    header: &[],
    bodies: &[],
    primary: 0,
    focus: 0,
    name: 0,
    footer: &[],
};

/// `(` … `) return t is`: the parameters of a function or procedure.
const fn params(close: &'static str) -> BodyDef {
    body("parameters", Ctx::Param).close(close).sep(";").optional().depth(1)
}

/// What a function returns: on the line that ends its parameters, else in the header.
const RETURN: Seg = Seg::Field(FieldDef { name: "return type", kind: Type, optional: false, prefix: "", suffix: "", emit: Emit::Without(0) });

const ALL_CTX: &[Ctx] = &[
    Ctx::Design,
    Ctx::Generic,
    Ctx::Port,
    Ctx::Param,
    Ctx::Decl,
    Ctx::Record,
    Ctx::Concurrent,
    Ctx::Sequential,
    Ctx::CaseAlt,
    Ctx::Elsif,
    Ctx::GenElsif,
    Ctx::Assoc,
    Ctx::Choice,
    Ctx::Branch,
];

/// A section: a banner comment that groups the blocks below it.
macro_rules! section {
    ($id:literal, $ctx:expr) => {
        Template {
            id: $id,
            title: "section",
            ctxs: &[$ctx],
            cat: Cat::Section,
            header: &[fld("title", Text)],
            bodies: &[body("contents", $ctx).depth(0)],
            ..T
        }
    };
}

pub static TEMPLATES: &[Template] = &[
    // -------------------------------------------------------------- comments
    Template {
        id: "comment",
        title: "comment",
        ctxs: ALL_CTX,
        cat: Cat::Comment,
        header: &[lit("-- "), fld("comment", Text)],
        ..T
    },
    Template {
        id: "hcomment",
        title: "comment",
        ctxs: &[Ctx::Lpf, Ctx::Sdc],
        cat: Cat::Comment,
        header: &[lit("# "), fld("comment", Text)],
        ..T
    },
    section!("section_lpf", Ctx::Lpf),
    section!("section_sdc", Ctx::Sdc),
    section!("section_design", Ctx::Design),
    section!("section_decl", Ctx::Decl),
    section!("section", Ctx::Concurrent),
    // ---------------------------------------------------------- design units
    Template {
        id: "library",
        title: "library",
        triggers: &["library"],
        ctxs: &[Ctx::Design],
        cat: Cat::Library,
        header: &[lit("library "), fld("name", Ident), lit(";")],
        ..T
    },
    Template {
        id: "use",
        title: "use",
        triggers: &["use"],
        ctxs: &[Ctx::Design, Ctx::Decl],
        cat: Cat::Library,
        header: &[lit("use "), fld("lib.pkg.all", Expr), lit(";")],
        ..T
    },
    Template {
        id: "context",
        title: "context",
        triggers: &["context"],
        ctxs: &[Ctx::Design],
        cat: Cat::Library,
        header: &[lit("context "), fld("lib.context", Expr), lit(";")],
        ..T
    },
    Template {
        id: "entity",
        title: "entity",
        triggers: &["entity"],
        ctxs: &[Ctx::Design],
        cat: Cat::Unit,
        header: &[lit("entity "), fld("name", Ident), lit(" is")],
        bodies: &[
            body("generics", Ctx::Generic).open("generic (").close(");").sep(";").optional(),
            body("ports", Ctx::Port).open("port (").close(");").sep(";").optional(),
        ],
        primary: 1,
        footer: &[lit("end entity"), Seg::Mirror(0, " "), lit(";")],
        ..T
    },
    Template {
        id: "architecture",
        title: "architecture",
        triggers: &["architecture"],
        ctxs: &[Ctx::Design],
        cat: Cat::Unit,
        header: &[lit("architecture "), fld("name", Ident), lit(" of "), fld("entity", Name), lit(" is")],
        bodies: &[
            body("declarations", Ctx::Decl).optional(),
            body("statements", Ctx::Concurrent).open("begin"),
        ],
        primary: 0,
        footer: &[lit("end architecture"), Seg::Mirror(0, " "), lit(";")],
        ..T
    },
    Template {
        id: "package",
        title: "package",
        triggers: &["package"],
        ctxs: &[Ctx::Design],
        cat: Cat::Unit,
        header: &[lit("package "), fld("name", Ident), lit(" is")],
        bodies: &[body("declarations", Ctx::Decl)],
        footer: &[lit("end package"), Seg::Mirror(0, " "), lit(";")],
        ..T
    },
    Template {
        // `package body ` typed (a package turned into one)
        id: "pkgbody",
        title: "package body",
        ctxs: &[Ctx::Design],
        cat: Cat::Unit,
        header: &[lit("package body "), fld("name", Ident), lit(" is")],
        bodies: &[body("declarations", Ctx::Decl)],
        footer: &[lit("end package body"), Seg::Mirror(0, " "), lit(";")],
        ..T
    },
    // ------------------------------------------------------------- interface
    Template {
        id: "generic",
        title: "generic",
        ctxs: &[Ctx::Generic],
        default_in: &[Ctx::Generic],
        cat: Cat::Interface,
        header: &[fld("name", Ident), lit(" : "), fld("type", Type), opt("default", Expr, " := ", "")],
        ..T
    },
    Template {
        id: "port",
        title: "port",
        ctxs: &[Ctx::Port],
        default_in: &[Ctx::Port],
        cat: Cat::Interface,
        header: &[fld("name", Ident), lit(" : "), fld("mode", Choice(MODES)), lit(" "), fld("type", Type), opt("default", Expr, " := ", "")],
        ..T
    },
    // ---------------------------------------------------------- declarations
    Template {
        id: "signal",
        title: "signal",
        triggers: &["signal"],
        ctxs: &[Ctx::Decl],
        cat: Cat::Decl,
        header: &[lit("signal "), fld("name", Ident), lit(" : "), fld("type", Type), opt("init", Expr, " := ", ""), lit(";")],
        ..T
    },
    Template {
        id: "constant",
        title: "constant",
        triggers: &["constant"],
        ctxs: &[Ctx::Decl],
        cat: Cat::Decl,
        header: &[lit("constant "), fld("name", Ident), lit(" : "), fld("type", Type), lit(" := "), fld("value", Expr), lit(";")],
        ..T
    },
    Template {
        id: "variable",
        title: "variable",
        triggers: &["variable"],
        ctxs: &[Ctx::Decl],
        cat: Cat::Decl,
        header: &[lit("variable "), fld("name", Ident), lit(" : "), fld("type", Type), opt("init", Expr, " := ", ""), lit(";")],
        ..T
    },
    Template {
        id: "alias",
        title: "alias",
        triggers: &["alias"],
        ctxs: &[Ctx::Decl],
        cat: Cat::Decl,
        header: &[lit("alias "), fld("name", Ident), opt("type", Type, " : ", ""), lit(" is "), fld("target", Expr), lit(";")],
        ..T
    },
    Template {
        id: "type",
        title: "enum type",
        triggers: &["type"],
        ctxs: &[Ctx::Decl],
        cat: Cat::Decl,
        header: &[lit("type "), fld("name", Ident), lit(" is ("), Seg::Field(FieldDef { name: "literals", kind: Expr, optional: false, prefix: "", suffix: "", emit: Emit::Below }), lit(");")],
        ..T
    },
    Template {
        // `type t is array ` typed (an enumeration turned into one)
        id: "arraytype",
        title: "array type",
        ctxs: &[Ctx::Decl],
        cat: Cat::Decl,
        header: &[lit("type "), fld("name", Ident), lit(" is array ("), fld("range", Expr), lit(") of "), fld("element", Type), lit(";")],
        focus: 1,
        ..T
    },
    Template {
        id: "subtype",
        title: "subtype",
        triggers: &["subtype"],
        ctxs: &[Ctx::Decl],
        cat: Cat::Decl,
        header: &[lit("subtype "), fld("name", Ident), lit(" is "), fld("type", Type), lit(";")],
        ..T
    },
    Template {
        id: "attribute",
        title: "attribute",
        triggers: &["attribute"],
        ctxs: &[Ctx::Decl],
        cat: Cat::Decl,
        header: &[lit("attribute "), fld("name", Ident), lit(" of "), fld("of", Expr), lit(" : "), fld("class", Choice(ATTRIBUTED)), lit(" is "), fld("value", Expr), lit(";")],
        ..T
    },
    Template {
        // `attribute a : ` typed
        id: "attrdecl",
        title: "attribute declaration",
        ctxs: &[Ctx::Decl],
        cat: Cat::Decl,
        header: &[lit("attribute "), fld("name", Ident), lit(" : "), fld("type", Type), lit(";")],
        focus: 1,
        ..T
    },
    Template {
        id: "record",
        title: "record",
        triggers: &["record"],
        ctxs: &[Ctx::Decl],
        cat: Cat::Decl,
        header: &[lit("type "), fld("name", Ident), lit(" is record")],
        bodies: &[body("elements", Ctx::Record)],
        footer: &[lit("end record"), Seg::Mirror(0, " "), lit(";")],
        ..T
    },
    Template {
        id: "element",
        title: "record element",
        ctxs: &[Ctx::Record],
        default_in: &[Ctx::Record],
        cat: Cat::Decl,
        header: &[fld("name", Ident), lit(" : "), fld("type", Type), lit(";")],
        ..T
    },
    Template {
        // the ports of an entity written elsewhere (its instances: `compinst`)
        id: "component",
        title: "component declaration",
        triggers: &["component"],
        ctxs: &[Ctx::Decl],
        cat: Cat::Instance,
        header: &[lit("component "), fld("name", Ident), lit(" is")],
        bodies: &[
            body("generics", Ctx::Generic).open("generic (").close(");").sep(";").optional(),
            body("ports", Ctx::Port).open("port (").close(");").sep(";").optional(),
        ],
        primary: 1,
        footer: &[lit("end component"), Seg::Mirror(0, " "), lit(";")],
        ..T
    },
    // ----------------------------------------------- functions and procedures
    Template {
        id: "function",
        title: "function",
        triggers: &["function"],
        ctxs: &[Ctx::Decl],
        cat: Cat::Process,
        header: &[opt("pure", Choice(PURITY), "", " "), lit("function "), fld("name", Ident), Seg::Body(0, " (", " return "), RETURN, Seg::Body(0, "", " is")],
        bodies: &[
            params(") return {2} is"),
            body("declarations", Ctx::Decl).optional(),
            body("statements", Ctx::Sequential).open("begin"),
        ],
        primary: 2,
        focus: 1,
        name: 1,
        footer: &[lit("end function"), Seg::Mirror(1, " "), lit(";")],
        ..T
    },
    Template {
        id: "procedure",
        title: "procedure",
        triggers: &["procedure"],
        ctxs: &[Ctx::Decl],
        cat: Cat::Process,
        header: &[lit("procedure "), fld("name", Ident), Seg::Body(0, " (", " is")],
        bodies: &[
            params(") is"),
            body("declarations", Ctx::Decl).optional(),
            body("statements", Ctx::Sequential).open("begin"),
        ],
        primary: 2,
        footer: &[lit("end procedure"), Seg::Mirror(0, " "), lit(";")],
        ..T
    },
    Template {
        // without a body: in a package (`function` typed there gives this one)
        id: "funcdecl",
        title: "function declaration",
        ctxs: &[Ctx::Decl],
        cat: Cat::Process,
        header: &[opt("pure", Choice(PURITY), "", " "), lit("function "), fld("name", Ident), Seg::Body(0, " (", " return "), RETURN, Seg::Body(0, "", ";")],
        bodies: &[params(") return {2};")],
        focus: 1,
        name: 1,
        ..T
    },
    Template {
        id: "procdecl",
        title: "procedure declaration",
        ctxs: &[Ctx::Decl],
        cat: Cat::Process,
        header: &[lit("procedure "), fld("name", Ident), Seg::Body(0, " (", ";")],
        bodies: &[params(");")],
        ..T
    },
    Template {
        // class (`signal`) and mode only when written: VHDL has defaults
        id: "param",
        title: "parameter",
        ctxs: &[Ctx::Param],
        default_in: &[Ctx::Param],
        cat: Cat::Interface,
        header: &[
            opt("class", Choice(CLASSES), "", " "),
            fld("name", Ident),
            lit(" : "),
            opt("mode", Choice(PARAM_MODES), "", " "),
            fld("type", Type),
            opt("default", Expr, " := ", ""),
        ],
        focus: 1,
        name: 1,
        ..T
    },
    // ------------------------------------------------- concurrent statements
    Template {
        id: "process",
        title: "process",
        triggers: &["process"],
        ctxs: &[Ctx::Concurrent],
        cat: Cat::Process,
        header: &[opt("label", Ident, "", " : "), lit("process"), opt("sensitivity", Expr, " (", ")"), lit(" is")],
        bodies: &[
            body("declarations", Ctx::Decl).optional(),
            body("statements", Ctx::Sequential).open("begin"),
        ],
        primary: 1,
        focus: 1,
        footer: &[lit("end process"), Seg::Mirror(0, " "), lit(";")],
        ..T
    },
    Template {
        // A clocked process with a synchronous reset, active low ('0') or
        // high ('1'). Clock, reset and its level are parameters of the block; the if/else skeleton is part of
        // the shape, so only the two branches hold statements.
        id: "seqproc",
        title: "sequential process",
        triggers: &["seq"],
        ctxs: &[Ctx::Concurrent],
        cat: Cat::Process,
        header: &[
            opt("label", Ident, "", " : "),
            lit("process ("),
            fld("clock", Name),
            lit(") is"),
            Seg::Ui("   reset "),
            param("reset", Name),
            Seg::Ui(" = "),
            param("level", Choice(&["'0'", "'1'"])),
        ],
        bodies: &[
            body("declarations", Ctx::Decl).optional(),
            body("reset", Ctx::Sequential).open("begin\n  if rising_edge({1}) then\n    if ({2} = {3}) then").depth(3),
            body("clocked", Ctx::Sequential).open("    else").close("    end if;\n  end if;").depth(3),
        ],
        primary: 1,
        footer: &[lit("end process"), Seg::Mirror(0, " "), lit(";")],
        ..T
    },
    Template {
        // The same clocked process with `process (all)`: the clock is only
        // a parameter (it is not in the sensitivity list).
        id: "seqproc_all",
        title: "sequential process",
        triggers: &[],
        ctxs: &[Ctx::Concurrent],
        cat: Cat::Process,
        header: &[
            opt("label", Ident, "", " : "),
            lit("process (all) is"),
            Seg::Ui("   clock "),
            param("clock", Name),
            Seg::Ui("   reset "),
            param("reset", Name),
            Seg::Ui(" = "),
            param("level", Choice(&["'0'", "'1'"])),
        ],
        bodies: &[
            body("declarations", Ctx::Decl).optional(),
            body("reset", Ctx::Sequential).open("begin\n  if rising_edge({1}) then\n    if ({2} = {3}) then").depth(3),
            body("clocked", Ctx::Sequential).open("    else").close("    end if;\n  end if;").depth(3),
        ],
        primary: 1,
        footer: &[lit("end process"), Seg::Mirror(0, " "), lit(";")],
        ..T
    },
    Template {
        id: "instance",
        title: "entity instance",
        triggers: &["inst", "entity"],
        ctxs: &[Ctx::Concurrent],
        cat: Cat::Instance,
        header: &[fld("label", Ident), lit(" : entity "), Seg::Work, fld("entity", Name)],
        bodies: &[
            body("generic map", Ctx::Assoc).open("generic map (").close(")").sep(",").optional(),
            body("port map", Ctx::Assoc).open("port map (").close(");").sep(","),
        ],
        primary: 1,
        ..T
    },
    Template {
        // `label : component name generic map (…) port map (…);` (a vendor
        // primitive, a component declared in the architecture)
        id: "compinst",
        title: "component instance",
        triggers: &["component"],
        ctxs: &[Ctx::Concurrent],
        cat: Cat::Instance,
        header: &[fld("label", Ident), lit(" : component "), fld("component", Name)],
        bodies: &[
            body("generic map", Ctx::Assoc).open("generic map (").close(")").sep(",").optional(),
            body("port map", Ctx::Assoc).open("port map (").close(");").sep(","),
        ],
        primary: 1,
        ..T
    },
    Template {
        // `label : name generic map (…) port map (…);` (without `component`:
        // the vendor's own files)
        id: "plaininst",
        title: "component instance",
        ctxs: &[Ctx::Concurrent],
        cat: Cat::Instance,
        header: &[fld("label", Ident), lit(" : "), fld("component", Name)],
        bodies: &[
            body("generic map", Ctx::Assoc).open("generic map (").close(")").sep(",").optional(),
            body("port map", Ctx::Assoc).open("port map (").close(");").sep(","),
        ],
        primary: 1,
        ..T
    },
    Template {
        id: "assoc",
        title: "association",
        ctxs: &[Ctx::Assoc],
        default_in: &[Ctx::Assoc],
        cat: Cat::Instance,
        header: &[fld("formal", Name), lit(" => "), fld("actual", Expr)],
        ..T
    },
    Template {
        id: "assign",
        title: "signal assignment",
        ctxs: &[Ctx::Concurrent, Ctx::Sequential],
        cat: Cat::Assign,
        header: &[fld("target", Expr), lit(" <= "), fld("value", Expr), lit(";")],
        focus: 1,
        ..T
    },
    Template {
        // `clk <= not clk after 5 ns;` (` after ` typed in an assignment's
        // value)
        id: "delayed",
        title: "delayed assignment",
        ctxs: &[Ctx::Concurrent, Ctx::Sequential],
        cat: Cat::Assign,
        header: &[fld("target", Expr), lit(" <= "), fld("value", Expr), lit(" after "), fld("delay", Expr), lit(";")],
        focus: 2,
        ..T
    },
    Template {
        // `y <= a when c else b;` (` when ` typed in an assignment's value)
        id: "condassign",
        title: "conditional assignment",
        ctxs: &[Ctx::Concurrent, Ctx::Sequential],
        cat: Cat::Assign,
        header: &[fld("target", Expr), lit(" <= "), fld("value", Expr), lit(" when "), fld("condition", Expr), opt("else", Expr, " else ", ""), lit(";")],
        focus: 2,
        ..T
    },
    Template {
        // the same with a line per branch, the last one without a condition
        id: "condlist",
        title: "conditional assignment",
        ctxs: &[Ctx::Concurrent, Ctx::Sequential],
        cat: Cat::Assign,
        header: &[fld("target", Expr), lit(" <= "), fld("value", Expr), lit(" when "), fld("condition", Expr), Seg::Body(0, " else", ";")],
        bodies: &[body("branches", Ctx::Branch).sep(" else").close(";").optional().hidden().hang(1)],
        focus: 2,
        ..T
    },
    Template {
        id: "branch",
        title: "when/else branch",
        ctxs: &[Ctx::Branch],
        default_in: &[Ctx::Branch],
        cat: Cat::Assign,
        header: &[fld("value", Expr), opt("condition", Expr, " when ", "")],
        ..T
    },
    Template {
        // `with s select` / `  y <= a when "00",` / `       b when others;`
        id: "select",
        title: "selected assignment",
        triggers: &["with"],
        ctxs: &[Ctx::Concurrent],
        cat: Cat::Assign,
        header: &[
            lit("with "),
            fld("selector", Expr),
            lit(" select"),
            Seg::Field(FieldDef { name: "target", kind: Expr, optional: false, prefix: "\n  ", suffix: "", emit: Emit::Header }),
            lit(" <= "),
            fld("value", Expr),
            lit(" when "),
            fld("choice", Expr),
            Seg::Body(0, ",", ";"),
        ],
        bodies: &[body("choices", Ctx::Choice).sep(",").close(";").optional().hidden().hang(2)],
        ..T
    },
    Template {
        id: "choice",
        title: "choice",
        ctxs: &[Ctx::Choice],
        default_in: &[Ctx::Choice],
        cat: Cat::Assign,
        header: &[fld("value", Expr), lit(" when "), fld("choice", Expr)],
        ..T
    },
    // ------------------------------------------------- sequential statements
    Template {
        id: "varassign",
        title: "variable assignment",
        ctxs: &[Ctx::Sequential],
        cat: Cat::Assign,
        header: &[fld("target", Expr), lit(" := "), fld("value", Expr), lit(";")],
        focus: 1,
        ..T
    },
    Template {
        // `x := a when c else b;` (` when ` typed in an assignment's value)
        id: "condvar",
        title: "conditional assignment",
        ctxs: &[Ctx::Sequential],
        cat: Cat::Assign,
        header: &[fld("target", Expr), lit(" := "), fld("value", Expr), lit(" when "), fld("condition", Expr), opt("else", Expr, " else ", ""), lit(";")],
        focus: 2,
        ..T
    },
    Template {
        id: "if",
        title: "if",
        triggers: &["if"],
        ctxs: &[Ctx::Sequential],
        cat: Cat::Control,
        // the condition in () (vsg if_002); the () are written by blox
        header: &[lit("if ("), fld("condition", Expr), lit(") then")],
        bodies: &[
            body("then", Ctx::Sequential),
            body("elsif", Ctx::Elsif).optional().hidden().inline(),
            body("else", Ctx::Sequential).open("else").optional().hidden(),
        ],
        footer: &[lit("end if;")],
        ..T
    },
    Template {
        id: "elsif",
        title: "elsif",
        triggers: &["elsif"],
        ctxs: &[Ctx::Elsif],
        default_in: &[Ctx::Elsif],
        cat: Cat::Control,
        // the condition in () (vsg if_002); the () are written by blox
        header: &[lit("elsif ("), fld("condition", Expr), lit(") then")],
        bodies: &[body("statements", Ctx::Sequential)],
        ..T
    },
    Template {
        id: "case",
        title: "case",
        triggers: &["case"],
        ctxs: &[Ctx::Sequential],
        cat: Cat::Control,
        header: &[lit("case "), fld("selector", Expr), lit(" is")],
        bodies: &[body("alternatives", Ctx::CaseAlt)],
        footer: &[lit("end case;")],
        ..T
    },
    Template {
        id: "when",
        title: "case alternative",
        triggers: &["when"],
        ctxs: &[Ctx::CaseAlt],
        default_in: &[Ctx::CaseAlt],
        cat: Cat::Control,
        header: &[lit("when "), fld("choice", Expr), lit(" =>")],
        bodies: &[body("statements", Ctx::Sequential)],
        ..T
    },
    Template {
        // `label : for i in 0 to 3 generate`: declarations (then `begin`)
        // only when it has some
        id: "forgen",
        title: "for generate",
        triggers: &["for"],
        ctxs: &[Ctx::Concurrent],
        cat: Cat::Control,
        header: &[fld("label", Ident), lit(" : for "), fld("index", Ident), lit(" in "), fld("range", Expr), lit(" generate")],
        bodies: &[body("declarations", Ctx::Decl).optional().close("begin"), body("statements", Ctx::Concurrent)],
        primary: 1,
        footer: &[lit("end generate"), Seg::Mirror(0, " "), lit(";")],
        ..T
    },
    Template {
        // `label : if cond generate … else generate … end generate label;`
        id: "ifgen",
        title: "if generate",
        triggers: &["if"],
        ctxs: &[Ctx::Concurrent],
        cat: Cat::Control,
        header: &[fld("label", Ident), lit(" : if "), fld("condition", Expr), lit(" generate")],
        bodies: &[
            body("declarations", Ctx::Decl).optional().close("begin"),
            body("statements", Ctx::Concurrent),
            body("elsif", Ctx::GenElsif).optional().hidden().inline(),
            body("else", Ctx::Concurrent).open("else generate").optional().hidden(),
        ],
        primary: 1,
        footer: &[lit("end generate"), Seg::Mirror(0, " "), lit(";")],
        ..T
    },
    Template {
        id: "elsifgen",
        title: "elsif generate",
        triggers: &["elsif"],
        ctxs: &[Ctx::GenElsif],
        default_in: &[Ctx::GenElsif],
        cat: Cat::Control,
        header: &[lit("elsif "), fld("condition", Expr), lit(" generate")],
        bodies: &[body("declarations", Ctx::Decl).optional().close("begin"), body("statements", Ctx::Concurrent)],
        primary: 1,
        ..T
    },
    Template {
        // the last branch, when it declares something (else it is the `else`
        // of the block)
        id: "elsegen",
        title: "else generate",
        ctxs: &[Ctx::GenElsif],
        cat: Cat::Control,
        header: &[lit("else generate")],
        bodies: &[body("declarations", Ctx::Decl).optional().close("begin"), body("statements", Ctx::Concurrent)],
        primary: 1,
        ..T
    },
    Template {
        id: "for",
        title: "for loop",
        triggers: &["for"],
        ctxs: &[Ctx::Sequential],
        cat: Cat::Control,
        header: &[opt("label", Ident, "", " : "), lit("for "), fld("index", Ident), lit(" in "), fld("range", Expr), lit(" loop")],
        bodies: &[body("statements", Ctx::Sequential)],
        focus: 1,
        footer: &[lit("end loop"), Seg::Mirror(0, " "), lit(";")],
        ..T
    },
    Template {
        id: "while",
        title: "while loop",
        triggers: &["while"],
        ctxs: &[Ctx::Sequential],
        cat: Cat::Control,
        header: &[opt("label", Ident, "", " : "), lit("while "), fld("condition", Expr), lit(" loop")],
        bodies: &[body("statements", Ctx::Sequential)],
        focus: 1,
        footer: &[lit("end loop"), Seg::Mirror(0, " "), lit(";")],
        ..T
    },
    Template {
        id: "loop",
        title: "loop",
        triggers: &["loop"],
        ctxs: &[Ctx::Sequential],
        cat: Cat::Control,
        header: &[opt("label", Ident, "", " : "), lit("loop")],
        bodies: &[body("statements", Ctx::Sequential)],
        footer: &[lit("end loop"), Seg::Mirror(0, " "), lit(";")],
        ..T
    },
    Template {
        // `init(clk, rst);` (typed whole, with its `;`)
        id: "call",
        title: "procedure call",
        ctxs: &[Ctx::Concurrent, Ctx::Sequential],
        cat: Cat::Control,
        header: &[fld("procedure", Ident), Seg::Field(FieldDef { name: "arguments", kind: Expr, optional: true, prefix: "(", suffix: ")", emit: Emit::Below }), lit(";")],
        focus: 1,
        ..T
    },
    Template {
        id: "assert",
        title: "assert",
        triggers: &["assert"],
        ctxs: &[Ctx::Concurrent, Ctx::Sequential],
        cat: Cat::Control,
        header: &[lit("assert "), fld("condition", Expr), opt("message", Expr, "\n  report ", ""), opt("severity", Choice(SEVERITIES), "\n  severity ", ""), lit(";")],
        ..T
    },
    Template {
        id: "wait",
        title: "wait",
        triggers: &["wait"],
        ctxs: &[Ctx::Sequential],
        cat: Cat::Control,
        header: &[lit("wait"), opt("until", Expr, " until ", ""), opt("for", Expr, " for ", ""), lit(";")],
        ..T
    },
    Template {
        id: "report",
        title: "report",
        triggers: &["report"],
        ctxs: &[Ctx::Sequential],
        cat: Cat::Control,
        header: &[lit("report "), fld("message", Expr), opt("severity", Choice(SEVERITIES), " severity ", ""), lit(";")],
        ..T
    },
    Template {
        id: "exit",
        title: "exit",
        triggers: &["exit"],
        ctxs: &[Ctx::Sequential],
        cat: Cat::Control,
        header: &[lit("exit"), opt("loop", Ident, " ", ""), opt("when", Expr, " when ", ""), lit(";")],
        ..T
    },
    Template {
        id: "next",
        title: "next",
        triggers: &["next"],
        ctxs: &[Ctx::Sequential],
        cat: Cat::Control,
        header: &[lit("next"), opt("loop", Ident, " ", ""), opt("when", Expr, " when ", ""), lit(";")],
        ..T
    },
    Template {
        id: "return",
        title: "return",
        triggers: &["return"],
        ctxs: &[Ctx::Sequential],
        cat: Cat::Control,
        header: &[lit("return"), opt("value", Expr, " ", ""), lit(";")],
        ..T
    },
    // ------------------------------------------------- LPF (Lattice preferences)
    // Field names matter: the constraint checker and the completion look at
    // `port`, `net`, `name` (with `kind` NET / PORT), `site`, `attributes`.
    Template {
        id: "lpf_locate",
        title: "locate",
        triggers: &["locate"],
        ctxs: &[Ctx::Lpf],
        cat: Cat::Interface,
        header: &[lit("LOCATE COMP \""), fld("port", Name), lit("\" SITE \""), fld("site", Name), lit("\" ;")],
        ..T
    },
    Template {
        id: "lpf_iobuf",
        title: "iobuf",
        triggers: &["iobuf"],
        ctxs: &[Ctx::Lpf],
        cat: Cat::Interface,
        header: &[lit("IOBUF PORT \""), fld("port", Name), lit("\" "), fld("attributes", Expr), lit(" ;")],
        ..T
    },
    Template {
        id: "lpf_frequency",
        title: "frequency",
        triggers: &["frequency"],
        ctxs: &[Ctx::Lpf],
        cat: Cat::Decl,
        header: &[
            lit("FREQUENCY "),
            fld("kind", Choice(NET_PORT)),
            lit(" \""),
            fld("name", Name),
            lit("\" "),
            fld("frequency", Ident),
            lit(" "),
            fld("unit", Choice(FREQ_UNITS)),
            opt("options", Expr, " ", ""),
            lit(" ;"),
        ],
        ..T
    },
    Template {
        id: "lpf_period",
        title: "period",
        triggers: &["period"],
        ctxs: &[Ctx::Lpf],
        cat: Cat::Decl,
        header: &[
            lit("PERIOD "),
            fld("kind", Choice(NET_PORT)),
            lit(" \""),
            fld("name", Name),
            lit("\" "),
            fld("period", Ident),
            lit(" "),
            fld("unit", Choice(TIME_UNITS)),
            opt("options", Expr, " ", ""),
            lit(" ;"),
        ],
        ..T
    },
    Template {
        id: "lpf_maxdelay",
        title: "maxdelay",
        triggers: &["maxdelay"],
        ctxs: &[Ctx::Lpf],
        cat: Cat::Decl,
        header: &[
            lit("MAXDELAY "),
            fld("kind", Choice(NET_PORT)),
            lit(" \""),
            fld("name", Name),
            lit("\" "),
            fld("delay", Ident),
            lit(" "),
            fld("unit", Choice(TIME_UNITS)),
            lit(" ;"),
        ],
        ..T
    },
    Template {
        id: "lpf_use",
        title: "use",
        triggers: &["use"],
        ctxs: &[Ctx::Lpf],
        cat: Cat::Decl,
        header: &[lit("USE "), fld("clock", Choice(CLOCK_NETS)), lit(" NET \""), fld("net", Name), lit("\" ;")],
        ..T
    },
    Template {
        id: "lpf_block",
        title: "block",
        triggers: &["block"],
        ctxs: &[Ctx::Lpf],
        cat: Cat::Control,
        header: &[lit("BLOCK "), fld("paths", Expr), lit(" ;")],
        ..T
    },
    Template {
        id: "lpf_bank",
        title: "bank",
        triggers: &["bank"],
        ctxs: &[Ctx::Lpf],
        cat: Cat::Library,
        header: &[lit("BANK "), fld("bank", Ident), lit(" VCCIO "), fld("vccio", Ident), lit(" V ;")],
        ..T
    },
    Template {
        id: "lpf_sysconfig",
        title: "sysconfig",
        triggers: &["sysconfig"],
        ctxs: &[Ctx::Lpf],
        cat: Cat::Library,
        header: &[lit("SYSCONFIG "), fld("options", Expr), lit(" ;")],
        ..T
    },
    Template {
        id: "lpf_rvl_alias",
        title: "reveal alias",
        triggers: &["rvl_alias"],
        ctxs: &[Ctx::Lpf],
        cat: Cat::Instance,
        header: &[lit("RVL_ALIAS \""), fld("alias", Ident), lit("\" \""), fld("net", Name), lit("\" ;")],
        ..T
    },
    // ------------------------------------------------------- LDC (SDC for LSE)
    Template {
        id: "sdc_create_clock",
        title: "create_clock",
        triggers: &["create_clock"],
        ctxs: &[Ctx::Sdc],
        cat: Cat::Process,
        header: &[
            lit("create_clock -period "),
            fld("period", Ident),
            lit(" -name "),
            fld("clock", Ident),
            lit(" [ "),
            fld("getter", Choice(GETTERS)),
            lit(" { "),
            fld("target", Name),
            lit(" } ]"),
        ],
        ..T
    },
    Template {
        id: "sdc_false_path",
        title: "set_false_path",
        triggers: &["set_false_path"],
        ctxs: &[Ctx::Sdc],
        cat: Cat::Control,
        header: &[
            lit("set_false_path"),
            opt("from", Expr, " -from ", ""),
            opt("through", Expr, " -through ", ""),
            opt("to", Expr, " -to ", ""),
        ],
        ..T
    },
    Template {
        id: "sdc_max_delay",
        title: "set_max_delay",
        triggers: &["set_max_delay"],
        ctxs: &[Ctx::Sdc],
        cat: Cat::Decl,
        header: &[lit("set_max_delay "), fld("delay", Ident), opt("from", Expr, " -from ", ""), opt("to", Expr, " -to ", "")],
        ..T
    },
    Template {
        id: "sdc_multicycle",
        title: "set_multicycle_path",
        triggers: &["set_multicycle_path"],
        ctxs: &[Ctx::Sdc],
        cat: Cat::Decl,
        header: &[lit("set_multicycle_path "), fld("cycles", Ident), opt("from", Expr, " -from ", ""), opt("to", Expr, " -to ", "")],
        ..T
    },
    Template {
        id: "sdc_clock_groups",
        title: "set_clock_groups",
        triggers: &["set_clock_groups"],
        ctxs: &[Ctx::Sdc],
        cat: Cat::Control,
        header: &[lit("set_clock_groups "), fld("options", Expr)],
        ..T
    },
    Template {
        id: "sdc_input_delay",
        title: "set_input_delay",
        triggers: &["set_input_delay"],
        ctxs: &[Ctx::Sdc],
        cat: Cat::Interface,
        header: &[lit("set_input_delay "), fld("delay", Ident), lit(" -clock "), fld("clock", Expr), lit(" "), fld("ports", Expr)],
        ..T
    },
    Template {
        id: "sdc_output_delay",
        title: "set_output_delay",
        triggers: &["set_output_delay"],
        ctxs: &[Ctx::Sdc],
        cat: Cat::Interface,
        header: &[lit("set_output_delay "), fld("delay", Ident), lit(" -clock "), fld("clock", Expr), lit(" "), fld("ports", Expr)],
        ..T
    },
    Template {
        id: "sdc_location",
        title: "ldc_set_location",
        triggers: &["ldc_set_location"],
        ctxs: &[Ctx::Sdc],
        cat: Cat::Interface,
        header: &[lit("ldc_set_location -site { "), fld("site", Name), lit(" } [ get_ports { "), fld("port", Name), lit(" } ]")],
        ..T
    },
    Template {
        id: "sdc_port",
        title: "ldc_set_port",
        triggers: &["ldc_set_port"],
        ctxs: &[Ctx::Sdc],
        cat: Cat::Interface,
        header: &[lit("ldc_set_port -iobuf { "), fld("attributes", Expr), lit(" } [ get_ports { "), fld("port", Name), lit(" } ]")],
        ..T
    },
];

const NET_PORT: &[&str] = &["NET", "PORT"];
const FREQ_UNITS: &[&str] = &["MHz", "KHz", "Hz"];
const TIME_UNITS: &[&str] = &["ns", "ps", "us"];
const CLOCK_NETS: &[&str] = &["PRIMARY", "SECONDARY", "EDGE"];
const GETTERS: &[&str] = &["get_ports", "get_nets", "get_pins"];

/// The comment template of a region (`-- ` in VHDL, `# ` in constraints).
pub fn comment_for(ctx: Ctx) -> Option<&'static Template> {
    TEMPLATES.iter().find(|t| t.cat == Cat::Comment && t.ctxs.contains(&ctx))
}

pub fn is_comment(t: &Template) -> bool {
    t.cat == Cat::Comment
}

/// Replace `{n}` with field n (or `missing(n)` when the field is empty).
pub fn subst(s: &str, fields: &[String], missing: &dyn Fn(usize) -> String) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find('}').and_then(|j| after[..j].parse::<usize>().ok().map(|n| (j, n))) {
            Some((j, n)) => {
                match fields.get(n).map(|v| v.trim()).filter(|v| !v.is_empty()) {
                    Some(v) => out.push_str(&crate::expr::joined(v)),
                    None => out.push_str(&missing(n)),
                }
                rest = &after[j + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The section template for a region, if sections are allowed there.
pub fn section_for(ctx: Ctx) -> Option<&'static Template> {
    TEMPLATES.iter().find(|t| t.cat == Cat::Section && t.ctxs.contains(&ctx))
}

pub fn by_id(id: &str) -> Option<&'static Template> {
    TEMPLATES.iter().find(|t| t.id == id)
}

pub fn find_trigger(word: &str, ctx: Ctx) -> Option<&'static Template> {
    if word.is_empty() {
        return None;
    }
    TEMPLATES
        .iter()
        .find(|t| t.ctxs.contains(&ctx) && t.triggers.iter().any(|k| k.eq_ignore_ascii_case(word)))
}

pub fn default_for(ctx: Ctx) -> Option<&'static Template> {
    TEMPLATES.iter().find(|t| t.default_in.contains(&ctx))
}

/// Trigger words usable in a region (for the hint on empty rows).
pub fn triggers_in(ctx: Ctx) -> Vec<&'static str> {
    TEMPLATES
        .iter()
        .filter(|t| t.ctxs.contains(&ctx))
        .filter_map(|t| t.triggers.first().copied())
        .collect()
}

impl Template {
    pub fn field_defs(&'static self) -> impl Iterator<Item = &'static FieldDef> {
        self.header.iter().filter_map(|s| match s {
            Seg::Field(f) => Some(f),
            _ => None,
        })
    }

    pub fn field_count(&self) -> usize {
        self.header.iter().filter(|s| matches!(s, Seg::Field(_))).count()
    }

    /// Position of field `fi` inside `header`.
    fn seg_pos(&self, fi: usize) -> Option<usize> {
        self.header
            .iter()
            .enumerate()
            .filter(|(_, s)| matches!(s, Seg::Field(_)))
            .nth(fi)
            .map(|(i, _)| i)
    }

    /// Index of the first field at or after segment position `pos`.
    fn field_at_or_after(&self, pos: usize) -> Option<usize> {
        let before = self.header[..pos.min(self.header.len())]
            .iter()
            .filter(|s| matches!(s, Seg::Field(_)))
            .count();
        self.header[pos.min(self.header.len())..]
            .iter()
            .any(|s| matches!(s, Seg::Field(_)))
            .then_some(before)
    }

    /// Literal text (spaces removed) between field `fi` and the next field,
    /// i.e. what the user would type to get there. Used to swallow typed
    /// keywords / punctuation that the template already provides.
    pub fn lit_after(&self, fi: usize) -> String {
        let Some(pos) = self.seg_pos(fi) else { return String::new() };
        let mut out = String::new();
        for s in &self.header[pos + 1..] {
            match s {
                Seg::Lit(l) | Seg::Body(_, _, l) => out.push_str(l),
                Seg::Ui(_) | Seg::Work => {}
                _ => break,
            }
        }
        out.chars().filter(|c| !c.is_whitespace()).collect()
    }

    /// Text the user would type between the trigger word and the focus field.
    pub fn lit_after_trigger(&self, trigger: &str, field: usize) -> String {
        let Some(pos) = self.seg_pos(field) else { return String::new() };
        let mut text = String::new();
        for s in &self.header[..pos] {
            if let Seg::Lit(l) = s {
                text.push_str(l);
            }
        }
        if let Seg::Field(fd) = &self.header[pos] {
            text.push_str(fd.prefix);
        }
        let lower = text.to_ascii_lowercase();
        let rest = match lower.find(&trigger.to_ascii_lowercase()) {
            Some(i) => &text[i + trigger.len()..],
            None => "",
        };
        rest.chars().filter(|c| !c.is_whitespace()).collect()
    }

    /// Typing punctuation `c` at the end of field `fi`: does it mean "this
    /// field is done"? Returns the field to move to (`None` = end of the
    /// header, i.e. start a new row) and the rest of the literal to swallow.
    pub fn follow(&self, fi: usize, c: char) -> Option<(Option<usize>, String)> {
        let pos = self.seg_pos(fi)?;
        let header: &'static [Seg] = self.header;
        let mut cands: Vec<(&'static str, Option<usize>)> = Vec::new();
        if let Seg::Field(fd) = &header[pos] {
            if !fd.suffix.trim().is_empty() {
                cands.push((fd.suffix.trim(), self.field_at_or_after(pos + 1)));
            }
        }
        let mut j = pos + 1;
        while j < header.len() {
            match &header[j] {
                Seg::Lit(l) | Seg::Body(_, _, l) => {
                    if !l.trim().is_empty() {
                        cands.push((l.trim(), self.field_at_or_after(j + 1)));
                        break;
                    }
                }
                Seg::Field(fd) if fd.optional => {
                    if !fd.prefix.trim().is_empty() {
                        cands.push((fd.prefix.trim(), self.field_at_or_after(j)));
                    }
                }
                Seg::Ui(_) | Seg::Work => {}
                _ => break,
            }
            j += 1;
        }
        // text printed after the last field (`process (clk) is`): if the
        // character ends the header, the rest is swallowed too
        let tail: String = header[pos + 1..]
            .iter()
            .filter_map(|s| match s {
                Seg::Lit(l) | Seg::Body(_, _, l) => Some(*l),
                _ => None,
            })
            .collect::<String>();
        cands.into_iter().find_map(|(l, tgt)| {
            let mut it = l.chars();
            (it.next() == Some(c)).then(|| {
                let mut rest: String = it.filter(|c| !c.is_whitespace()).collect();
                if tgt.is_none() {
                    // everything after this literal, e.g. ` is` after `)`
                    let flat: String = tail.chars().filter(|c| !c.is_whitespace()).collect();
                    let me: String = l.chars().filter(|c| !c.is_whitespace()).collect();
                    if let Some(i) = flat.find(&me) {
                        rest.push_str(&flat[i + me.len()..]);
                    }
                }
                (tgt, rest)
            })
        })
    }

    /// The literal text after field `fi` (spaces removed) when every field
    /// after it is optional, i.e. what closes the header from here.
    pub fn tail_after(&self, fi: usize) -> Option<String> {
        let pos = self.seg_pos(fi)?;
        let mut out = String::new();
        for s in &self.header[pos + 1..] {
            match s {
                Seg::Lit(l) | Seg::Body(_, _, l) => out.push_str(l),
                Seg::Field(f) if f.optional => {}
                Seg::Field(_) => return None,
                _ => {}
            }
        }
        Some(out.chars().filter(|c| !c.is_whitespace()).collect())
    }

    /// Alphabetic keyword that directly follows field `fi` (`then`, `loop`,
    /// `is`), so `if a = b then` typed in one go strips the `then`.
    pub fn keyword_after(&self, fi: usize) -> Option<&'static str> {
        let pos = self.seg_pos(fi)?;
        let header: &'static [Seg] = self.header;
        match header.get(pos + 1)? {
            // the first word of the fixed part (`) then` -> `then`)
            Seg::Lit(l) | Seg::Body(_, _, l) => {
                let w = l.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').find(|w| !w.is_empty())?;
                w.chars().all(|c| c.is_ascii_alphabetic()).then_some(w)
            }
            _ => None,
        }
    }

    /// The words that go on from field `fi` to a later one, with that field:
    /// ` when ` after a value, ` else ` before an optional last part.
    pub fn words_after(&self, fi: usize) -> Vec<(&'static str, usize)> {
        let word = |l: &'static str| l.split_whitespace().next().filter(|w| w.chars().all(|c| c.is_ascii_alphabetic()));
        let header: &'static [Seg] = self.header;
        let mut out = Vec::new();
        let mut at = fi;
        for seg in header.iter().skip(self.seg_pos(fi).map_or(header.len(), |p| p + 1)) {
            match seg {
                Seg::Lit(l) => {
                    out.extend(word(l).filter(|_| at + 1 < self.field_count()).map(|w| (w, at + 1)));
                    break;
                }
                Seg::Field(fd) if fd.optional => {
                    at += 1;
                    out.extend(word(fd.prefix).map(|w| (w, at)));
                }
                _ => break,
            }
        }
        out
    }

    /// What a row of this kind declares under its name.
    pub fn declares(&self) -> Option<Declares> {
        Some(match self.id {
            "signal" | "constant" | "variable" | "alias" | "generic" | "port" | "param" => Declares::Object,
            "type" | "record" | "arraytype" | "subtype" => Declares::Type,
            "function" | "funcdecl" | "procedure" | "procdecl" => Declares::Subprogram,
            "component" => Declares::Component,
            _ => return None,
        })
    }

    /// The field with the type of what it declares.
    pub fn type_field(&'static self) -> Option<usize> {
        self.field_defs().position(|f| matches!(f.kind, FieldKind::Type))
    }

    /// Second word of the footer (`end if;` -> `if`).
    pub fn footer_word(&self) -> Option<&'static str> {
        let footer: &'static [Seg] = self.footer;
        match footer.first()? {
            Seg::Lit(l) => l.split_whitespace().nth(1).map(|w| w.trim_end_matches(';')),
            _ => None,
        }
    }

    /// Field `fi` sits between `(` and `)` the template writes itself
    /// (`if (` … `) then`): typed parentheses around it are dropped.
    pub fn field_in_parens(&self, fi: usize) -> bool {
        let Some(pos) = self.seg_pos(fi) else { return false };
        let before = pos.checked_sub(1).and_then(|p| self.header.get(p));
        let after = self.header.get(pos + 1);
        matches!(before, Some(Seg::Lit(l)) if l.trim_end().ends_with('(')) && matches!(after, Some(Seg::Lit(l)) if l.trim_start().starts_with(')'))
    }

    /// The body whose list a `(` after the name opens (parameters).
    pub fn list_after_name(&self) -> Option<usize> {
        self.header.iter().find_map(|s| match s {
            Seg::Body(b, with, _) if with.trim() == "(" => Some(*b),
            _ => None,
        })
    }

    pub fn has_label_first(&self) -> bool {
        matches!(self.header.first(), Some(Seg::Field(f)) if f.name == "label")
    }
}
