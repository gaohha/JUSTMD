//! A small TeX math typesetter for display formulas: symbols, scripts, fractions,
//! roots, operators with limits and scalable delimiters, laid out as glyph
//! positions and rules the reader paints with its own font. Inline math is
//! reduced to styled text instead of a box.
//!
//! The engine is deliberately narrow: it covers what papers put in `$$…$$` and
//! never executes anything. Unknown commands degrade to their names, unbalanced
//! input is rejected so the caller can fall back to plain text.
/// Fraction of the base size used for first-level scripts.
const SCRIPT_RATIO: f32 = 0.7;
/// Fraction of the base size used for second-level scripts.
const SCRIPTSCRIPT_RATIO: f32 = 0.55;
/// Nesting of groups, fractions and environments the parser follows. Deeper input
/// is refused, so a broken or hostile file cannot overflow the stack.
const MAX_DEPTH: usize = 48;
/// Longest TeX source that is typeset; a longer one stays plain text.
const MAX_TEX_BYTES: usize = 16 * 1024;
/// A drawn glyph, positioned from the formula's left edge and baseline
/// (positive y is downwards).
#[derive(Clone, Debug, PartialEq)]
pub struct Glyph {
    pub text: String,
    pub x: i32,
    pub y: i32,
    pub size: i32,
    pub italic: bool,
    pub bold: bool,
}
/// A filled rule (fraction bar, radical overline), same coordinates as `Glyph`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}
/// A laid-out display formula.
#[derive(Clone, Debug, Default)]
pub struct Formula {
    pub width: i32,
    pub ascent: i32,
    pub descent: i32,
    pub glyphs: Vec<Glyph>,
    pub rules: Vec<Rule>,
}
/// What layout needs from the caller's font cache.
pub trait Metrics {
    /// Advance width of `text`.
    fn width(&mut self, text: &str, size: i32, italic: bool, bold: bool) -> i32;
    /// Ascent and descent at `size`.
    fn metrics(&mut self, size: i32, italic: bool) -> (i32, i32);
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Ord,
    Op,
    Bin,
    Rel,
    Open,
    Close,
    Punct,
}
enum Node {
    Sym {
        text: String,
        class: Class,
        italic: bool,
        bold: bool,
    },
    Space(i32),
    Row(Vec<Node>),
    /// Numerator, denominator, and whether a bar is drawn (`\binom` has none).
    Frac(Box<Node>, Box<Node>, bool),
    Sqrt(Option<Box<Node>>, Box<Node>),
    Script {
        base: Box<Node>,
        sub: Option<Box<Node>>,
        sup: Option<Box<Node>>,
        limits: bool,
        class: Class,
    },
    Delim {
        open: String,
        close: String,
        body: Box<Node>,
    },
    /// A mark over a body: `\hat`, `\bar`, `\vec`, `\dot`… `wide` marks span the body.
    Accent {
        body: Box<Node>,
        mark: Mark,
        wide: bool,
    },
    /// Rows of cells from `\begin{matrix}`, `cases`, `aligned`….
    Table {
        rows: Vec<Vec<Node>>,
        cols: Cols,
    },
    /// `\underbrace` and `\overbrace` (a bar with end ticks and a label), or
    /// `\underline` (a bar only).
    Brace {
        body: Box<Node>,
        label: Option<Box<Node>>,
        over: bool,
        ticks: bool,
    },
    /// A delimiter sized by `\big`, `\Big`, `\bigg` or `\Bigg`, in percent.
    Big {
        text: String,
        percent: i32,
    },
}
/// How the cells of a table sit in their columns.
enum Cols {
    Center,
    Left,
    /// Right, left, right, left… as in `aligned`.
    Aligned,
    /// `l`, `c` and `r` from an `array` column specification.
    Spec(Vec<u8>),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    Hat,
    Tilde,
    Bar,
    Vec,
    Dot,
    Ddot,
    Check,
    Acute,
    Grave,
    Breve,
}
impl Mark {
    /// The mark of an accent command and whether it spans its whole body.
    fn of(name: &str) -> (Mark, bool) {
        match name {
            "hat" => (Mark::Hat, false),
            "widehat" => (Mark::Hat, true),
            "tilde" => (Mark::Tilde, false),
            "widetilde" => (Mark::Tilde, true),
            "bar" => (Mark::Bar, false),
            "overline" => (Mark::Bar, true),
            "vec" => (Mark::Vec, false),
            "overrightarrow" => (Mark::Vec, true),
            "dot" => (Mark::Dot, false),
            "ddot" => (Mark::Ddot, false),
            "check" => (Mark::Check, false),
            "acute" => (Mark::Acute, false),
            "grave" => (Mark::Grave, false),
            "breve" => (Mark::Breve, false),
            _ => (Mark::Hat, false),
        }
    }
    /// The combining character that puts this mark on one letter.
    fn combining(self) -> char {
        match self {
            Mark::Hat => '\u{302}',
            Mark::Tilde => '\u{303}',
            Mark::Bar => '\u{304}',
            Mark::Vec => '\u{20d7}',
            Mark::Dot => '\u{307}',
            Mark::Ddot => '\u{308}',
            Mark::Check => '\u{30c}',
            Mark::Acute => '\u{301}',
            Mark::Grave => '\u{300}',
            Mark::Breve => '\u{306}',
        }
    }
    /// The free-standing mark, drawn over a body that is wider than one letter.
    fn spacing(self) -> &'static str {
        match self {
            Mark::Hat => "\u{2c6}",
            Mark::Tilde => "\u{2dc}",
            Mark::Bar => "\u{af}",
            Mark::Vec => "\u{2192}",
            Mark::Dot => "\u{2d9}",
            Mark::Ddot => "\u{a8}",
            Mark::Check => "\u{2c7}",
            Mark::Acute => "\u{b4}",
            Mark::Grave => "`",
            Mark::Breve => "\u{2d8}",
        }
    }
    /// Where the free-standing mark's ink starts above its own baseline, in ems of
    /// its size (measured in Cambria Math).
    fn ink_bottom(self) -> f32 {
        match self {
            Mark::Hat | Mark::Acute | Mark::Grave => 0.53,
            Mark::Tilde => 0.56,
            Mark::Bar => 0.59,
            Mark::Vec => 0.09,
            Mark::Dot | Mark::Ddot => 0.58,
            Mark::Check => 0.54,
            Mark::Breve => 0.55,
        }
    }
}
impl Node {
    fn class(&self) -> Class {
        match self {
            Node::Sym { class, .. } => *class,
            Node::Script { class, .. } => *class,
            _ => Class::Ord,
        }
    }
}
/// The formula's base size and the caller's font measurements.
struct Ctx<'a> {
    base: i32,
    m: &'a mut dyn Metrics,
}
#[derive(Default)]
struct Bx {
    width: i32,
    ascent: i32,
    descent: i32,
    glyphs: Vec<Glyph>,
    rules: Vec<Rule>,
}
impl Bx {
    fn shift(&mut self, dx: i32, dy: i32) {
        for glyph in &mut self.glyphs {
            glyph.x += dx;
            glyph.y += dy;
        }
        for rule in &mut self.rules {
            rule.x += dx;
            rule.y += dy;
        }
    }
    fn add_at(&mut self, mut other: Bx, dx: i32, dy: i32) {
        other.shift(dx, dy);
        self.glyphs.append(&mut other.glyphs);
        self.rules.append(&mut other.rules);
    }
    fn grow(&mut self, other: &Bx, dx: i32, dy: i32) {
        self.width = self.width.max(dx + other.width);
        self.ascent = self.ascent.max(other.ascent - dy);
        self.descent = self.descent.max(other.descent + dy);
    }
}
/// Typesets `tex` (without delimiters) at `base` logical pixels.
pub fn typeset(tex: &str, base: i32, m: &mut dyn Metrics) -> Option<Formula> {
    if tex.len() > MAX_TEX_BYTES {
        return None;
    }
    let base = base.max(6);
    let nodes = parse(tex)?;
    let mut ctx = Ctx { base, m };
    let rule = (ctx.base / 16).max(1);
    let b = layout_row(&nodes, &mut ctx);
    Some(Formula {
        width: b.width.max(1),
        ascent: b.ascent.max(base / 2) + rule,
        descent: b.descent.max(base / 3) + rule,
        glyphs: b.glyphs,
        rules: b.rules,
    })
}
/// Reduces inline math to styled text pieces: `(text, script, italic)` with
/// script 1 for superscripts, -1 for subscripts and 0 for the baseline.
pub fn inline(tex: &str) -> Vec<(String, i8, bool)> {
    inline_at(tex, 0)
}
/// The pieces of a group nested inside an inline command, or the group as it is
/// written once the nesting is too deep.
fn nested(raw: &str, nest: usize) -> Vec<(String, i8, bool)> {
    if nest >= MAX_DEPTH {
        vec![(raw.to_string(), 0, false)]
    } else {
        inline_at(raw, nest + 1)
    }
}
fn inline_at(tex: &str, nest: usize) -> Vec<(String, i8, bool)> {
    let mut out = Vec::new();
    let mut level = 0i8;
    let mut depth: Vec<(i8, bool)> = Vec::new();
    let chars: Vec<char> = tex.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\\' => {
                let (name, next) = command(&chars, i + 1);
                i = next;
                match name.as_str() {
                    "frac" | "dfrac" | "tfrac" | "cfrac" => {
                        let a = group_text(&chars, &mut i);
                        let b = group_text(&chars, &mut i);
                        out.push((format!("{a}/{b}"), level, false));
                    }
                    "binom" | "dbinom" | "tbinom" => {
                        let a = group_text(&chars, &mut i);
                        let b = group_text(&chars, &mut i);
                        out.push((format!("C({a},{b})"), level, false));
                    }
                    "sqrt" => {
                        if chars.get(i) == Some(&'[') {
                            let mut n = i + 1;
                            while n < chars.len() && chars[n] != ']' {
                                n += 1;
                            }
                            i = (n + 1).min(chars.len());
                        }
                        let a = group_text(&chars, &mut i);
                        out.push((format!("√({a})"), level, false));
                    }
                    "left" | "right" => {
                        if let Some((delim, next)) = delimiter(&chars, i) {
                            i = next;
                            if !delim.is_empty() && delim != "." {
                                out.push((delim, level, false));
                            }
                        }
                    }
                    name if big_size(name).is_some() => {
                        if let Some((delim, next)) = delimiter(&chars, i) {
                            i = next;
                            if !delim.is_empty() && delim != "." {
                                out.push((delim, level, false));
                            }
                        }
                    }
                    "qquad" => out.push(("    ".into(), level, false)),
                    "quad" => out.push(("  ".into(), level, false)),
                    "," | ":" | ";" | " " => out.push((" ".into(), level, false)),
                    "\\" => out.push(("; ".into(), level, false)),
                    "!" | "nonumber" | "notag" | "hline" | "displaystyle" | "textstyle"
                    | "limits" | "nolimits" | "scriptstyle" => {}
                    "label" => {
                        let _ = group_text(&chars, &mut i);
                    }
                    "tag" => {
                        if chars.get(i) == Some(&'*') {
                            i += 1;
                        }
                        let text = group_text(&chars, &mut i);
                        out.push((format!("  ({text})"), level, false));
                    }
                    "text" | "textrm" | "textit" | "textbf" | "textsf" | "texttt" | "emph"
                    | "mathrm" | "mathsf" | "mathtt" => {
                        out.push((group_text(&chars, &mut i), level, false));
                    }
                    "operatorname" => {
                        if chars.get(i) == Some(&'*') {
                            i += 1;
                        }
                        out.push((group_text(&chars, &mut i), level, false));
                    }
                    "mathbf" | "boldsymbol" | "bm" | "pmb" | "mathit" | "underbrace"
                    | "overbrace" | "underline" => {
                        // Their content is TeX too: keep its scripts and symbols.
                        let raw = group_text(&chars, &mut i);
                        for (text, script, italic) in nested(&raw, nest) {
                            let script = if script == 0 { level } else { script };
                            let italic = match name.as_str() {
                                "mathbf" => false,
                                "mathit" => true,
                                _ => italic,
                            };
                            out.push((text, script, italic));
                        }
                    }
                    "mathcal" | "mathbb" | "mathscr" => {
                        let raw = group_text(&chars, &mut i);
                        let blackboard = name == "mathbb";
                        let mapped: String = raw
                            .chars()
                            .map(|c| script_letter(c, blackboard).unwrap_or(c))
                            .collect();
                        out.push((mapped, level, false));
                    }
                    "hat" | "widehat" | "tilde" | "widetilde" | "bar" | "overline" | "vec"
                    | "overrightarrow" | "dot" | "ddot" | "check" | "acute" | "grave" | "breve" => {
                        let raw = group_text(&chars, &mut i);
                        let text: String = nested(&raw, nest).into_iter().map(|p| p.0).collect();
                        let italic = text.chars().next().is_some_and(char::is_alphabetic);
                        out.push((accent_text(&name, &text), level, italic));
                    }
                    "xrightarrow" | "xleftarrow" => {
                        if chars.get(i) == Some(&'[') {
                            while i < chars.len() && chars[i] != ']' {
                                i += 1;
                            }
                            i = (i + 1).min(chars.len());
                        }
                        let label = group_text(&chars, &mut i);
                        let arrow = if name == "xrightarrow" { "→" } else { "←" };
                        out.push((arrow.into(), level, false));
                        if !label.is_empty() {
                            out.push((label, 1, false));
                        }
                    }
                    "begin" | "end" => {
                        let _ = group_text(&chars, &mut i);
                    }
                    name => {
                        if let Some(sym) = symbol(name) {
                            let italic = sym.chars().count() == 1
                                && sym.chars().all(|c| c.is_alphabetic())
                                && !is_greek_upper(sym);
                            out.push((sym.into(), level, italic));
                        } else if named_operator(name).is_some() {
                            out.push((name.to_string(), level, false));
                            // A thin space keeps `\sin x` from reading as "sinx".
                            let mut k = i;
                            while chars.get(k) == Some(&' ') {
                                k += 1;
                            }
                            if chars
                                .get(k)
                                .is_some_and(|c| c.is_alphanumeric() || *c == '\\')
                            {
                                out.push((" ".into(), level, false));
                            }
                        } else if !name.is_empty() {
                            out.push((name.to_string(), level, false));
                        }
                    }
                }
                if depth.last().is_some_and(|d| d.1) {
                    // A bare script ends after its command.
                    depth.pop();
                    level = depth.last().map_or(0, |d| d.0);
                }
            }
            '_' | '^' => {
                level = if c == '^' { 1 } else { -1 };
                i += 1;
                // A braced script is closed by its `}`; a bare one ends after one atom.
                if chars.get(i) != Some(&'{') {
                    depth.push((level, true));
                }
            }
            '{' => {
                depth.push((level, false));
                i += 1;
            }
            '}' => {
                if depth.pop().is_some() {
                    level = depth.last().map_or(0, |d| d.0);
                }
                i += 1;
            }
            ' ' => {
                i += 1;
            }
            '&' => {
                out.push((" ".into(), level, false));
                i += 1;
            }
            _ => {
                out.push((c.to_string(), level, c.is_alphabetic()));
                if depth.last().is_some_and(|d| d.1) && level != 0 {
                    // A one-character script ends after its character.
                    depth.pop();
                    level = depth.last().map_or(0, |d| d.0);
                }
                i += 1;
            }
        }
    }
    merge(&mut out);
    out
}
/// An accent command's text: the mark joined to the letter it sits on (to every
/// letter for `\overline`, which draws a line over all of them).
fn accent_text(name: &str, text: &str) -> String {
    let (mark, _) = Mark::of(name);
    if name == "overline" {
        return text.chars().flat_map(|c| [c, '\u{305}']).collect();
    }
    let mut out = text.to_string();
    if !out.is_empty() {
        out.push(mark.combining());
    }
    out
}
fn merge(pieces: &mut Vec<(String, i8, bool)>) {
    let mut merged: Vec<(String, i8, bool)> = Vec::with_capacity(pieces.len());
    for (text, level, italic) in pieces.drain(..) {
        match merged.last_mut() {
            Some(last) if last.1 == level && last.2 == italic => last.0.push_str(&text),
            _ => merged.push((text, level, italic)),
        }
    }
    *pieces = merged;
}
fn group_text(chars: &[char], i: &mut usize) -> String {
    while chars.get(*i) == Some(&' ') {
        *i += 1;
    }
    if chars.get(*i) != Some(&'{') {
        let text = chars.get(*i).map(|c| c.to_string()).unwrap_or_default();
        *i = (*i + 1).min(chars.len());
        return text;
    }
    let mut depth = 0;
    let mut out = String::new();
    while *i < chars.len() {
        let c = chars[*i];
        *i += 1;
        match c {
            '{' => {
                depth += 1;
                if depth > 1 {
                    out.push(c);
                }
            }
            '}' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}
/// Reads a delimiter after `\left` or `\right`: returns its text and the next index.
fn delimiter(chars: &[char], i: usize) -> Option<(String, usize)> {
    let mut i = i;
    while chars.get(i) == Some(&' ') {
        i += 1;
    }
    let c = *chars.get(i)?;
    if c != '\\' {
        // `<` and `>` after \left and \right are the angle brackets.
        let shown = match c {
            '<' => '⟨',
            '>' => '⟩',
            other => other,
        };
        return Some((shown.to_string(), i + 1));
    }
    let (name, next) = command(chars, i + 1);
    let text = match name.as_str() {
        "{" | "}" | "[" | "]" => name,
        "|" | "Vert" | "lVert" | "rVert" => "‖".to_string(),
        "vert" | "lvert" | "rvert" => "|".to_string(),
        "langle" => "⟨".to_string(),
        "rangle" => "⟩".to_string(),
        "lfloor" => "⌊".to_string(),
        "rfloor" => "⌋".to_string(),
        "lceil" => "⌈".to_string(),
        "rceil" => "⌉".to_string(),
        "lbrace" => "{".to_string(),
        "rbrace" => "}".to_string(),
        "lbrack" => "[".to_string(),
        "rbrack" => "]".to_string(),
        "backslash" => "\\".to_string(),
        "uparrow" => "↑".to_string(),
        "downarrow" => "↓".to_string(),
        "updownarrow" => "↕".to_string(),
        _ => String::new(),
    };
    Some((text, next))
}
fn command(chars: &[char], i: usize) -> (String, usize) {
    // `\\` is a line break, `\,` and friends are single-punctuation macros.
    let mut i = i;
    if let Some(&c) = chars.get(i)
        && !c.is_alphabetic()
    {
        return (c.to_string(), i + 1);
    }
    let start = i;
    while i < chars.len() && chars[i].is_alphabetic() {
        i += 1;
    }
    (chars[start..i].iter().collect(), i)
}
/// Unicode for a known command, `None` when the name is not a symbol.
fn symbol(name: &str) -> Option<&'static str> {
    Some(match name {
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" | "varepsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" | "vartheta" => "θ",
        "iota" => "ι",
        "kappa" => "κ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "pi" | "varpi" => "π",
        "rho" | "varrho" => "ρ",
        "sigma" | "varsigma" => "σ",
        "tau" => "τ",
        "upsilon" => "υ",
        "phi" | "varphi" => "φ",
        "chi" => "χ",
        "psi" => "ψ",
        "omega" => "ω",
        "Gamma" => "Γ",
        "Delta" => "Δ",
        "Theta" => "Θ",
        "Lambda" => "Λ",
        "Xi" => "Ξ",
        "Pi" => "Π",
        "Sigma" => "Σ",
        "Upsilon" => "Υ",
        "Phi" => "Φ",
        "Psi" => "Ψ",
        "Omega" => "Ω",
        "int" => "∫",
        "iint" => "∬",
        "iiint" => "∭",
        "oint" => "∮",
        "sum" => "∑",
        "prod" => "∏",
        "coprod" => "∐",
        "bigcup" => "⋃",
        "bigcap" => "⋂",
        "infty" => "∞",
        "partial" => "∂",
        "nabla" => "∇",
        "pm" => "±",
        "mp" => "∓",
        "times" => "×",
        "div" => "÷",
        "cdot" => "·",
        "ast" => "∗",
        "star" => "⋆",
        "circ" => "∘",
        "bullet" => "•",
        "le" | "leq" => "≤",
        "ge" | "geq" => "≥",
        "ne" | "neq" => "≠",
        "approx" => "≈",
        "sim" => "∼",
        "simeq" => "≃",
        "equiv" => "≡",
        "propto" => "∝",
        "ll" => "≪",
        "gg" => "≫",
        "to" | "rightarrow" => "→",
        "leftarrow" => "←",
        "leftrightarrow" => "↔",
        "Rightarrow" => "⇒",
        "Leftarrow" => "⇐",
        "Leftrightarrow" => "⇔",
        "mapsto" => "↦",
        "uparrow" => "↑",
        "downarrow" => "↓",
        "in" => "∈",
        "notin" => "∉",
        "ni" => "∋",
        "subset" => "⊂",
        "subseteq" => "⊆",
        "supset" => "⊃",
        "supseteq" => "⊇",
        "cup" => "∪",
        "cap" => "∩",
        "setminus" => "∖",
        "emptyset" => "∅",
        "varnothing" => "∅",
        "forall" => "∀",
        "exists" => "∃",
        "neg" => "¬",
        "land" => "∧",
        "lor" => "∨",
        "wedge" => "∧",
        "vee" => "∨",
        "oplus" => "⊕",
        "otimes" => "⊗",
        "perp" => "⊥",
        "parallel" => "∥",
        "angle" => "∠",
        "triangle" => "△",
        "ldots" | "dots" => "…",
        "cdots" => "⋯",
        "vdots" => "⋮",
        "ddots" => "⋱",
        "prime" => "′",
        "degree" => "°",
        "mid" => "|",
        "vert" => "|",
        "lvert" | "rvert" => "|",
        "Vert" => "‖",
        "langle" => "⟨",
        "rangle" => "⟩",
        "lbrace" => "{",
        "rbrace" => "}",
        "lbrack" => "[",
        "rbrack" => "]",
        "lfloor" => "⌊",
        "rfloor" => "⌋",
        "lceil" => "⌈",
        "rceil" => "⌉",
        "hbar" => "ℏ",
        "ell" => "ℓ",
        "Re" => "ℜ",
        "Im" => "ℑ",
        "aleph" => "ℵ",
        "surd" => "√",
        "checkmark" => "✓",
        "dagger" => "†",
        "ddagger" => "‡",
        "S" => "§",
        "P" => "¶",
        "copyright" => "©",
        "quad" => " ",
        "|" => "‖",
        "because" => "∵",
        "therefore" => "∴",
        "implies" | "Longrightarrow" => "⟹",
        "impliedby" | "Longleftarrow" => "⟸",
        "iff" | "Longleftrightarrow" => "⟺",
        "longrightarrow" => "⟶",
        "longleftarrow" => "⟵",
        "longleftrightarrow" => "⟷",
        "cong" => "≅",
        "top" => "⊤",
        "bot" => "⊥",
        "leqslant" => "⩽",
        "geqslant" => "⩾",
        "nmid" => "∤",
        "nleq" => "≰",
        "ngeq" => "≱",
        "nless" => "≮",
        "ngtr" => "≯",
        "nsubseteq" => "⊈",
        "subsetneq" => "⊊",
        "supsetneq" => "⊋",
        "sqcup" => "⊔",
        "sqcap" => "⊓",
        "bigoplus" => "⨁",
        "bigotimes" => "⨂",
        "bigvee" => "⋁",
        "bigwedge" => "⋀",
        "bigsqcup" => "⨆",
        "amalg" => "⨿",
        "diamond" => "⋄",
        "square" | "Box" => "□",
        "blacksquare" => "■",
        "imath" => "ı",
        "jmath" => "ȷ",
        "wp" => "℘",
        "complement" => "∁",
        "smallsetminus" => "∖",
        "backslash" => "\\",
        "lnot" => "¬",
        "Uparrow" => "⇑",
        "Downarrow" => "⇓",
        "updownarrow" => "↕",
        "hookrightarrow" => "↪",
        "hookleftarrow" => "↩",
        "nearrow" => "↗",
        "searrow" => "↘",
        "nwarrow" => "↖",
        "swarrow" => "↙",
        "leadsto" => "⇝",
        "rightleftharpoons" => "⇌",
        "twoheadrightarrow" => "↠",
        "gets" => "←",
        "lesssim" => "≲",
        "gtrsim" => "≳",
        "doteq" => "≐",
        "asymp" => "≍",
        "bowtie" => "⋈",
        "models" => "⊨",
        "vdash" => "⊢",
        "dashv" => "⊣",
        "triangleq" => "≜",
        "coloneqq" => "≔",
        "digamma" => "ϝ",
        "varkappa" => "ϰ",
        _ => return None,
    })
}
fn script_letter(c: char, blackboard: bool) -> Option<char> {
    const SCRIPT: [char; 26] = [
        '𝒜', 'ℬ', '𝒞', '𝒟', 'ℰ', 'ℱ', '𝒢', 'ℋ', 'ℐ', '𝒥', '𝒦', 'ℒ', 'ℳ', '𝒩', '𝒪', '𝒫', '𝒬', 'ℛ',
        '𝒮', '𝒯', '𝒰', '𝒱', '𝒲', '𝒳', '𝒴', '𝒵',
    ];
    const DOUBLE: [char; 26] = [
        '𝔸', '𝔹', 'ℂ', '𝔻', '𝔼', '𝔽', '𝔾', 'ℍ', '𝕀', '𝕁', '𝕂', '𝕃', '𝕄', 'ℕ', '𝕆', 'ℙ', 'ℚ', 'ℝ',
        '𝕊', '𝕋', '𝕌', '𝕍', '𝕎', '𝕏', '𝕐', 'ℤ',
    ];
    if blackboard {
        return match c {
            'A'..='Z' => DOUBLE.get(c as usize - 'A' as usize).copied(),
            'a'..='z' => char::from_u32(0x1D552 + (c as u32 - 'a' as u32)),
            '0'..='9' => char::from_u32(0x1D7D8 + (c as u32 - '0' as u32)),
            _ => None,
        };
    }
    // Script capitals only: Unicode has no complete script lower case.
    c.is_ascii_uppercase()
        .then(|| SCRIPT[c as usize - 'A' as usize])
}
/// The class a symbol takes in spacing: relations and binary operators get space
/// around them, big operators carry limits.
fn class_of(text: &str) -> Class {
    if is_big_operator(text) {
        Class::Op
    } else if matches!(
        text,
        "+" | "-"
            | "−"
            | "±"
            | "∓"
            | "×"
            | "÷"
            | "·"
            | "∗"
            | "⋆"
            | "∘"
            | "•"
            | "∪"
            | "∩"
            | "∖"
            | "∧"
            | "∨"
            | "⊕"
            | "⊗"
            | "⊔"
            | "⊓"
            | "⋄"
    ) {
        Class::Bin
    } else if matches!(
        text,
        "=" | "<"
            | ">"
            | "≤"
            | "≥"
            | "≠"
            | "≈"
            | "∼"
            | "≡"
            | "→"
            | "←"
            | "↔"
            | "⇒"
            | "⇐"
            | "⇔"
            | "∈"
            | "∉"
            | "∋"
            | "⊂"
            | "⊆"
            | "⊃"
            | "⊇"
            | "∝"
            | "≪"
            | "≫"
            | "↦"
            | "⊥"
            | "∥"
            | "≃"
            | "≅"
            | "⟹"
            | "⟸"
            | "⟺"
            | "⟶"
            | "⟵"
            | "⟷"
            | "⩽"
            | "⩾"
            | "⊈"
            | "⊊"
            | "⊋"
            | "∤"
            | "≰"
            | "≱"
            | "≮"
            | "≯"
            | "≲"
            | "≳"
            | "≐"
            | "≍"
            | "⋈"
            | "⊨"
            | "⊢"
            | "⊣"
            | "≜"
            | "≔"
            | "↪"
            | "↩"
            | "↗"
            | "↘"
            | "↖"
            | "↙"
            | "⇝"
            | "⇌"
            | "↠"
            | "∵"
            | "∴"
    ) {
        Class::Rel
    } else {
        Class::Ord
    }
}
/// Function names set upright with a thin space after them; `Some(true)` for the
/// ones that carry their limits below, as `\lim` does.
fn named_operator(name: &str) -> Option<bool> {
    match name {
        "lim" | "liminf" | "limsup" | "max" | "min" | "sup" | "inf" | "det" | "gcd" | "Pr"
        | "argmax" | "argmin" => Some(true),
        "sin" | "cos" | "tan" | "cot" | "sec" | "csc" | "arcsin" | "arccos" | "arctan" | "sinh"
        | "cosh" | "tanh" | "coth" | "log" | "ln" | "lg" | "exp" | "dim" | "ker" | "deg"
        | "hom" | "arg" => Some(false),
        _ => None,
    }
}
/// The size of `\big`, `\Big`, `\bigg` and `\Bigg` (with an `l`, `r` or `m`
/// suffix), in percent of the formula size.
fn big_size(name: &str) -> Option<i32> {
    let stem = match name.strip_suffix(['l', 'r', 'm']) {
        Some(stem) if matches!(stem, "big" | "Big" | "bigg" | "Bigg") => stem,
        _ => name,
    };
    match stem {
        "big" => Some(120),
        "Big" => Some(160),
        "bigg" => Some(200),
        "Bigg" => Some(240),
        _ => None,
    }
}
/// Sets bold and italic on every symbol below `node`.
fn restyle(node: &mut Node, bold: Option<bool>, italic: Option<bool>) {
    match node {
        Node::Sym {
            bold: b, italic: i, ..
        } => {
            if let Some(value) = bold {
                *b = value;
            }
            if let Some(value) = italic {
                *i = value;
            }
        }
        Node::Row(nodes) => nodes.iter_mut().for_each(|n| restyle(n, bold, italic)),
        Node::Frac(a, b, _) => {
            restyle(a, bold, italic);
            restyle(b, bold, italic);
        }
        Node::Sqrt(index, body) => {
            if let Some(index) = index {
                restyle(index, bold, italic);
            }
            restyle(body, bold, italic);
        }
        Node::Script { base, sub, sup, .. } => {
            restyle(base, bold, italic);
            for part in [sub, sup].into_iter().flatten() {
                restyle(part, bold, italic);
            }
        }
        Node::Delim { body, .. } | Node::Accent { body, .. } => restyle(body, bold, italic),
        Node::Table { rows, .. } => rows
            .iter_mut()
            .flatten()
            .for_each(|n| restyle(n, bold, italic)),
        Node::Brace { body, label, .. } => {
            restyle(body, bold, italic);
            if let Some(label) = label {
                restyle(label, bold, italic);
            }
        }
        Node::Space(_) | Node::Big { .. } => {}
    }
}
/// Whether a command takes no arguments and only shapes the next atom.
fn is_big_operator(text: &str) -> bool {
    matches!(text, "∫" | "∬" | "∭" | "∮" | "∑" | "∏" | "∐" | "⋃" | "⋂")
}
/// What ended the last cell of an environment.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Term {
    Amp,
    Newline,
    End,
}
struct Parser {
    chars: Vec<char>,
    i: usize,
    /// Groups, atoms and cells being parsed, against `MAX_DEPTH`.
    depth: usize,
    term: Term,
}
fn parse(tex: &str) -> Option<Vec<Node>> {
    let mut parser = Parser {
        chars: tex.chars().collect(),
        i: 0,
        depth: 0,
        term: Term::End,
    };
    let nodes = parser.row(None)?;
    while parser.i < parser.chars.len() && parser.chars[parser.i].is_whitespace() {
        parser.i += 1;
    }
    (parser.i >= parser.chars.len()).then_some(nodes)
}
impl Parser {
    /// Parses until `}` or `\right`, whichever comes first; with `"cell"` as `stop`
    /// (inside an environment) `&`, `\\` and `\end` end it too.
    fn row(&mut self, stop: Option<&str>) -> Option<Vec<Node>> {
        if self.depth >= MAX_DEPTH {
            return None;
        }
        self.depth += 1;
        let out = self.row_inner(stop);
        self.depth -= 1;
        out
    }
    fn row_inner(&mut self, stop: Option<&str>) -> Option<Vec<Node>> {
        let mut out: Vec<Node> = Vec::new();
        loop {
            self.skip_space();
            let Some(&c) = self.chars.get(self.i) else {
                return stop.is_none().then_some(out);
            };
            match c {
                '}' => {
                    if stop == Some("}") {
                        return Some(out);
                    }
                    return None;
                }
                '\\' => {
                    let (name, next) = command(&self.chars, self.i + 1);
                    if name == "right" {
                        if stop == Some("right") {
                            self.i = next;
                            return Some(out);
                        }
                        return None;
                    }
                    if name == "\\" {
                        self.i = next;
                        if stop == Some("cell") {
                            self.skip_bracket();
                            self.term = Term::Newline;
                            return Some(out);
                        }
                        out.push(Node::Space(18));
                        continue;
                    }
                    self.i = next;
                    if let Some(percent) = big_size(&name) {
                        let (text, next) = delimiter(&self.chars, self.i)?;
                        self.i = next;
                        out.push(Node::Big { text, percent });
                        continue;
                    }
                    match name.as_str() {
                        "frac" | "dfrac" | "tfrac" | "cfrac" => {
                            let a = self.atom()?;
                            let b = self.atom()?;
                            out.push(Node::Frac(Box::new(a), Box::new(b), true));
                        }
                        "binom" | "dbinom" | "tbinom" => {
                            let a = self.atom()?;
                            let b = self.atom()?;
                            out.push(Node::Delim {
                                open: "(".into(),
                                close: ")".into(),
                                body: Box::new(Node::Frac(Box::new(a), Box::new(b), false)),
                            });
                        }
                        "sqrt" => {
                            let index = if self.chars.get(self.i) == Some(&'[') {
                                self.i += 1;
                                let mut text = String::new();
                                while let Some(&c) = self.chars.get(self.i) {
                                    self.i += 1;
                                    if c == ']' {
                                        break;
                                    }
                                    text.push(c);
                                }
                                Some(Box::new(Node::Sym {
                                    text,
                                    class: Class::Ord,
                                    italic: false,
                                    bold: false,
                                }))
                            } else {
                                None
                            };
                            let body = self.atom()?;
                            out.push(Node::Sqrt(index, Box::new(body)));
                        }
                        "left" => {
                            let (open, next) = delimiter(&self.chars, self.i)?;
                            self.i = next;
                            // Stops after `\right`, whose delimiter follows.
                            let body = self.row(Some("right"))?;
                            self.skip_space();
                            let (close, next) = delimiter(&self.chars, self.i)?;
                            self.i = next;
                            out.push(Node::Delim {
                                open,
                                close,
                                body: Box::new(Node::Row(body)),
                            });
                        }
                        "operatorname" => {
                            let star = self.chars.get(self.i) == Some(&'*');
                            if star {
                                self.i += 1;
                            }
                            let text = self.raw_group()?;
                            let node = Node::Sym {
                                text,
                                class: Class::Op,
                                italic: false,
                                bold: false,
                            };
                            out.push(self.attach_scripts(node, star));
                        }
                        "mathrm" | "text" | "textrm" | "textit" | "emph" | "mathsf" | "mathtt"
                        | "textsf" | "texttt" | "textbf" => {
                            let text = self.raw_group()?;
                            let node = Node::Sym {
                                text,
                                class: Class::Ord,
                                italic: matches!(name.as_str(), "textit" | "emph"),
                                bold: name == "textbf",
                            };
                            out.push(self.attach_scripts(node, false));
                        }
                        "mathbf" | "boldsymbol" | "bm" | "pmb" | "mathit" => {
                            let mut node = self.atom()?;
                            match name.as_str() {
                                "mathbf" => restyle(&mut node, Some(true), Some(false)),
                                "mathit" => restyle(&mut node, None, Some(true)),
                                _ => restyle(&mut node, Some(true), None),
                            }
                            out.push(self.attach_scripts(node, false));
                        }
                        "mathcal" | "mathscr" | "mathbb" => {
                            let text = self.raw_group()?;
                            let blackboard = name == "mathbb";
                            let mapped: String = text
                                .chars()
                                .map(|c| script_letter(c, blackboard).unwrap_or(c))
                                .collect();
                            let node = Node::Sym {
                                text: mapped,
                                class: Class::Ord,
                                italic: false,
                                bold: false,
                            };
                            out.push(self.attach_scripts(node, false));
                        }
                        "hat" | "widehat" | "tilde" | "widetilde" | "bar" | "overline" | "vec"
                        | "overrightarrow" | "dot" | "ddot" | "check" | "acute" | "grave"
                        | "breve" => {
                            let body = self.atom()?;
                            let (mark, wide) = Mark::of(&name);
                            let node = Node::Accent {
                                body: Box::new(body),
                                mark,
                                wide,
                            };
                            out.push(self.attach_scripts(node, false));
                        }
                        "underbrace" | "overbrace" | "underline" => {
                            let over = name == "overbrace";
                            let body = self.atom()?;
                            let label = if name == "underline" {
                                None
                            } else {
                                self.brace_label(if over { '^' } else { '_' })?
                            };
                            out.push(Node::Brace {
                                body: Box::new(body),
                                label,
                                over,
                                ticks: name != "underline",
                            });
                        }
                        "xrightarrow" | "xleftarrow" => {
                            self.skip_bracket();
                            let above = self.atom()?;
                            let arrow_text = if name == "xrightarrow" { "⟶" } else { "⟵" };
                            let arrow = Node::Sym {
                                text: arrow_text.into(),
                                class: Class::Rel,
                                italic: false,
                                bold: false,
                            };
                            out.push(Node::Script {
                                base: Box::new(arrow),
                                sub: None,
                                sup: Some(Box::new(above)),
                                limits: true,
                                class: Class::Rel,
                            });
                        }
                        "tag" => {
                            if self.chars.get(self.i) == Some(&'*') {
                                self.i += 1;
                            }
                            let text = self.raw_group()?;
                            out.push(Node::Space(24));
                            out.push(Node::Sym {
                                text: format!("({text})"),
                                class: Class::Ord,
                                italic: false,
                                bold: false,
                            });
                        }
                        "label" => {
                            let _ = self.raw_group();
                        }
                        "displaystyle" | "textstyle" | "scriptstyle" | "limits" | "nolimits"
                        | "!" | "nonumber" | "notag" | "hline" | "midrule" | "toprule"
                        | "bottomrule" => {}
                        "," | ":" | ";" | " " => out.push(Node::Space(6)),
                        "quad" => out.push(Node::Space(12)),
                        "qquad" => out.push(Node::Space(24)),
                        "begin" => {
                            let env = self.raw_group()?;
                            out.push(self.environment(&env)?);
                        }
                        "end" => {
                            let _ = self.raw_group();
                            if stop == Some("cell") {
                                self.term = Term::End;
                                return Some(out);
                            }
                        }
                        _ => {
                            if symbol(&name).is_none()
                                && let Some(limits) = named_operator(&name)
                            {
                                let node = Node::Sym {
                                    text: name,
                                    class: Class::Op,
                                    italic: false,
                                    bold: false,
                                };
                                out.push(self.attach_scripts(node, limits));
                                continue;
                            }
                            let text = symbol(&name).map(str::to_string).unwrap_or(name);
                            let class = class_of(&text);
                            let italic = text.chars().count() == 1
                                && text.chars().all(|c| c.is_alphabetic())
                                && !is_greek_upper(&text);
                            let node = Node::Sym {
                                text: text.clone(),
                                class,
                                italic,
                                bold: false,
                            };
                            out.push(self.attach_scripts(node, is_big_operator(&text)));
                        }
                    }
                }
                '{' => {
                    self.i += 1;
                    let inner = self.row(Some("}"))?;
                    if self.chars.get(self.i) != Some(&'}') {
                        return None;
                    }
                    self.i += 1;
                    let node = Node::Row(inner);
                    out.push(self.attach_scripts(node, false));
                }
                '^' | '_' => {
                    // A script with nothing before it: attach to an empty base.
                    let node = Node::Row(Vec::new());
                    out.push(self.attach_scripts(node, false));
                }
                '&' if stop == Some("cell") => {
                    self.i += 1;
                    self.term = Term::Amp;
                    return Some(out);
                }
                '&' | ' ' => {
                    self.i += 1;
                    out.push(Node::Space(6));
                }
                _ => {
                    self.i += 1;
                    if c == '-' {
                        out.push(Node::Sym {
                            text: "−".into(),
                            class: Class::Bin,
                            italic: false,
                            bold: false,
                        });
                        continue;
                    }
                    let class = match c {
                        '+' | '=' | '<' | '>' | ':' => Class::Rel,
                        '−' | '±' | '∓' => Class::Bin,
                        '(' | '[' => Class::Open,
                        ')' | ']' => Class::Close,
                        ',' | ';' => Class::Punct,
                        _ => Class::Ord,
                    };
                    let italic = c.is_ascii_alphabetic();
                    let node = Node::Sym {
                        text: c.to_string(),
                        class,
                        italic,
                        bold: false,
                    };
                    out.push(self.attach_scripts(node, false));
                }
            }
            // Digits run together as one upright atom.
            if let Some(Node::Sym { text, .. }) = out.last()
                && text.len() == 1
                && text.chars().all(|c| c.is_ascii_digit())
            {
                self.digits(&mut out);
            }
        }
    }
    fn digits(&mut self, out: &mut [Node]) {
        let Some(Node::Sym { text, .. }) = out.last_mut() else {
            return;
        };
        if !text.chars().all(|c| c.is_ascii_digit()) {
            return;
        }
        while let Some(&c) = self.chars.get(self.i) {
            let digit = c.is_ascii_digit()
                || (c == '.' && self.chars.get(self.i + 1).is_some_and(char::is_ascii_digit));
            if !digit {
                break;
            }
            text.push(c);
            self.i += 1;
        }
    }
    fn skip_space(&mut self) {
        while self.chars.get(self.i) == Some(&' ') {
            self.i += 1;
        }
    }
    /// Skips an optional `[…]` argument, such as the `[2pt]` after a line break.
    fn skip_bracket(&mut self) {
        if self.chars.get(self.i) == Some(&'[') {
            let mut n = self.i + 1;
            while n < self.chars.len() && self.chars[n] != ']' {
                n += 1;
            }
            if n < self.chars.len() {
                self.i = n + 1;
            }
        }
    }
    /// The label after `\underbrace{…}` (`_`) or `\overbrace{…}` (`^`): `Some(None)`
    /// when there is none, `None` when it is malformed.
    fn brace_label(&mut self, mark: char) -> Option<Option<Box<Node>>> {
        self.skip_space();
        if self.chars.get(self.i) != Some(&mark) {
            return Some(None);
        }
        self.i += 1;
        Some(Some(Box::new(self.script_operand()?)))
    }
    /// The rows of `\begin{env} … \end{env}`: cells split by `&`, rows by `\\`.
    fn environment(&mut self, env: &str) -> Option<Node> {
        let name = env.trim_end_matches('*');
        let (open, close, mut cols) = match name {
            "pmatrix" => ("(", ")", Cols::Center),
            "bmatrix" => ("[", "]", Cols::Center),
            "Bmatrix" => ("{", "}", Cols::Center),
            "vmatrix" => ("|", "|", Cols::Center),
            "Vmatrix" => ("‖", "‖", Cols::Center),
            "cases" => ("{", ".", Cols::Left),
            "aligned" | "align" | "alignat" | "alignedat" | "flalign" | "split" | "eqnarray" => {
                ("", "", Cols::Aligned)
            }
            _ => ("", "", Cols::Center),
        };
        match name {
            "array" => {
                let spec = self.raw_group()?;
                let letters: Vec<u8> = spec
                    .bytes()
                    .filter(|b| matches!(b, b'l' | b'c' | b'r'))
                    .collect();
                cols = Cols::Spec(letters);
            }
            "alignat" | "alignedat" | "subarray" => {
                let _ = self.raw_group();
            }
            "aligned" | "gathered" | "split" => self.skip_bracket(),
            _ => {}
        }
        let mut rows: Vec<Vec<Node>> = Vec::new();
        let mut current: Vec<Node> = Vec::new();
        loop {
            let cell = self.row(Some("cell"))?;
            current.push(Node::Row(cell));
            match self.term {
                Term::Amp => {}
                Term::Newline => rows.push(std::mem::take(&mut current)),
                Term::End => {
                    rows.push(current);
                    break;
                }
            }
        }
        // A closing `\\` leaves an empty last row.
        if rows.last().is_some_and(|row| {
            row.iter()
                .all(|cell| matches!(cell, Node::Row(n) if n.is_empty()))
        }) && rows.len() > 1
        {
            rows.pop();
        }
        let table = Node::Table { rows, cols };
        Some(if open.is_empty() {
            table
        } else {
            Node::Delim {
                open: open.into(),
                close: close.into(),
                body: Box::new(table),
            }
        })
    }
    /// One atom: a group, a command, or a single character.
    fn atom(&mut self) -> Option<Node> {
        if self.depth >= MAX_DEPTH {
            return None;
        }
        self.depth += 1;
        let node = self.atom_inner();
        self.depth -= 1;
        node
    }
    fn atom_inner(&mut self) -> Option<Node> {
        self.skip_space();
        let c = *self.chars.get(self.i)?;
        if c == '{' {
            self.i += 1;
            let inner = self.row(Some("}"))?;
            if self.chars.get(self.i) != Some(&'}') {
                return None;
            }
            self.i += 1;
            return Some(Node::Row(inner));
        }
        self.atom_only()
    }
    fn atom_only(&mut self) -> Option<Node> {
        self.skip_space();
        let c = *self.chars.get(self.i)?;
        match c {
            '\\' => {
                let (name, next) = command(&self.chars, self.i + 1);
                self.i = next;
                match name.as_str() {
                    "frac" | "dfrac" | "tfrac" | "cfrac" => {
                        let a = self.atom()?;
                        let b = self.atom()?;
                        Some(Node::Frac(Box::new(a), Box::new(b), true))
                    }
                    "sqrt" => {
                        let body = self.atom()?;
                        Some(Node::Sqrt(None, Box::new(body)))
                    }
                    "operatorname" | "mathrm" | "text" | "mathcal" | "mathbb" | "mathbf" => {
                        let text = self.raw_group()?;
                        let mapped: String = if matches!(name.as_str(), "mathcal" | "mathbb") {
                            text.chars()
                                .map(|c| script_letter(c, name == "mathbb").unwrap_or(c))
                                .collect()
                        } else {
                            text
                        };
                        Some(Node::Sym {
                            text: mapped,
                            class: Class::Ord,
                            italic: false,
                            bold: name == "mathbf",
                        })
                    }
                    _ => {
                        let text = symbol(&name).map(str::to_string).unwrap_or(name);
                        let class = class_of(&text);

                        let italic = text.chars().count() == 1
                            && text.chars().all(|c| c.is_alphabetic())
                            && !is_greek_upper(&text);
                        let node = Node::Sym {
                            text,
                            class,
                            italic,
                            bold: false,
                        };
                        Some(self.attach_scripts(node, false))
                    }
                }
            }
            '{' => {
                self.i += 1;
                let inner = self.row(Some("}"))?;
                if self.chars.get(self.i) != Some(&'}') {
                    return None;
                }
                self.i += 1;
                Some(Node::Row(inner))
            }
            '}' => None,
            _ => {
                self.i += 1;
                let class = match c {
                    '+' | '=' | '<' | '>' => Class::Rel,
                    '(' | '[' => Class::Open,
                    ')' | ']' => Class::Close,
                    ',' | ';' => Class::Punct,
                    _ => Class::Ord,
                };
                let node = Node::Sym {
                    text: if c == '-' {
                        "−".into()
                    } else {
                        c.to_string()
                    },
                    class,
                    italic: c.is_ascii_alphabetic(),
                    bold: false,
                };
                Some(self.attach_scripts(node, false))
            }
        }
    }
    /// Reads `{...}` as literal text, keeping inner spaces.
    fn raw_group(&mut self) -> Option<String> {
        self.skip_space();
        if self.chars.get(self.i) != Some(&'{') {
            return self.chars.get(self.i).map(|c| {
                self.i += 1;
                c.to_string()
            });
        }
        let mut depth = 0;
        let mut out = String::new();
        while self.i < self.chars.len() {
            let c = self.chars[self.i];
            self.i += 1;
            match c {
                '{' => {
                    depth += 1;
                    if depth > 1 {
                        out.push(c);
                    }
                }
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(out);
                    }
                    out.push(c);
                }
                _ => out.push(c),
            }
        }
        None
    }
    fn attach_scripts(&mut self, base: Node, limits: bool) -> Node {
        let mut sub = None;
        let mut sup = None;
        loop {
            self.skip_space();
            match self.chars.get(self.i) {
                Some('^') => {
                    self.i += 1;
                    if let Some(node) = self.script_operand() {
                        sup = Some(Box::new(node));
                    }
                }
                Some('_') => {
                    self.i += 1;
                    if let Some(node) = self.script_operand() {
                        sub = Some(Box::new(node));
                    }
                }
                _ => break,
            }
        }
        if sub.is_none() && sup.is_none() {
            return base;
        }
        let class = base.class();
        Node::Script {
            base: Box::new(base),
            sub,
            sup,
            limits,
            class,
        }
    }
    fn script_operand(&mut self) -> Option<Node> {
        self.skip_space();
        let c = *self.chars.get(self.i)?;
        if c == '{' {
            self.i += 1;
            let inner = self.row(Some("}"))?;
            if self.chars.get(self.i) != Some(&'}') {
                return None;
            }
            self.i += 1;
            Some(Node::Row(inner))
        } else {
            self.atom_only()
        }
    }
}
fn is_greek_upper(text: &str) -> bool {
    text.chars()
        .next()
        .is_some_and(|c| ('Α'..='Ω').contains(&c))
}
fn spacing(before: Class, after: Class) -> i32 {
    use Class::*;
    match (before, after) {
        (_, Rel) | (Rel, _) => 5,
        (_, Bin) | (Bin, _) => 4,
        (Punct, _) => 3,
        (Op, _) => 3,
        _ => 0,
    }
}
fn layout_row(nodes: &[Node], ctx: &mut Ctx) -> Bx {
    let mut out = Bx::default();
    let mut cursor = 0;
    let mut previous = None;
    for node in nodes {
        let class = node.class();
        if let Some(before) = previous {
            let space = spacing(before, class);
            if space > 0 {
                cursor += ctx.base * space / 18;
            }
        }
        let child = layout(node, ctx);
        let width = child.width;
        out.grow(&child, cursor, 0);
        out.add_at(child, cursor, 0);
        cursor += width;
        previous = Some(class);
    }
    out.width = out.width.max(cursor).max(1);
    out
}
fn layout(node: &Node, ctx: &mut Ctx) -> Bx {
    match node {
        Node::Row(nodes) => layout_row(nodes, ctx),
        Node::Space(units) => Bx {
            width: ctx.base * units / 18,
            ..Bx::default()
        },
        Node::Sym {
            text, italic, bold, ..
        } => text_box(text, ctx.base, *italic, *bold, ctx),
        Node::Frac(num, den, bar) => layout_frac(num, den, *bar, ctx),
        Node::Accent { body, mark, wide } => layout_accent(body, *mark, *wide, ctx),
        Node::Table { rows, cols } => layout_table(rows, cols, ctx),
        Node::Brace {
            body,
            label,
            over,
            ticks,
        } => layout_brace(body, label.as_deref(), *over, *ticks, ctx),
        Node::Big { text, percent } => layout_big(text, *percent, ctx),
        Node::Sqrt(index, body) => layout_sqrt(index.as_deref(), body, ctx),
        Node::Delim { open, close, body } => layout_delim(open, close, body, ctx),
        Node::Script {
            base,
            sub,
            sup,
            limits,
            ..
        } => layout_script(base, sub.as_deref(), sup.as_deref(), *limits, ctx),
    }
}
fn text_box(text: &str, size: i32, italic: bool, bold: bool, ctx: &mut Ctx) -> Bx {
    if text.is_empty() {
        return Bx::default();
    }
    let width = ctx.m.width(text, size, italic, bold);
    let (ascent, descent) = ctx.m.metrics(size, italic);
    Bx {
        width,
        ascent,
        descent,
        glyphs: vec![Glyph {
            text: text.to_string(),
            x: 0,
            y: 0,
            size,
            italic,
            bold,
        }],
        rules: Vec::new(),
    }
}
fn layout_frac(num: &Node, den: &Node, bar: bool, ctx: &mut Ctx) -> Bx {
    let size = ctx.base;
    let num_box = with_size(ctx, size, |ctx| layout(num, ctx));
    let den_box = with_size(ctx, size, |ctx| layout(den, ctx));
    let axis = ctx.base * 25 / 100;
    let gap = (ctx.base as f32 * 0.12).round() as i32;
    let rule = if bar { (ctx.base / 16).max(1) } else { 0 };
    let pad = ctx.base * 8 / 100;
    let width = num_box.width.max(den_box.width) + 2 * pad;
    let num_dy = -axis - gap - num_box.descent;
    let den_dy = -axis + rule + gap + den_box.ascent;
    let mut out = Bx {
        width,
        rules: if bar {
            vec![Rule {
                x: 0,
                y: -axis,
                width,
                height: rule,
            }]
        } else {
            Vec::new()
        },
        ..Bx::default()
    };
    let (num_width, den_width) = (num_box.width, den_box.width);
    out.grow(&num_box, (width - num_width) / 2, num_dy);
    out.grow(&den_box, (width - den_width) / 2, den_dy);
    out.add_at(num_box, (width - num_width) / 2, num_dy);
    out.add_at(den_box, (width - den_width) / 2, den_dy);
    out
}
/// The text, italic and bold flags of a body that is one symbol.
fn single_symbol(node: &Node) -> Option<(&str, bool, bool)> {
    match node {
        Node::Sym {
            text, italic, bold, ..
        } if text.chars().count() == 1 => Some((text, *italic, *bold)),
        Node::Row(nodes) if nodes.len() == 1 => single_symbol(&nodes[0]),
        _ => None,
    }
}
/// Height of the body's ink above the baseline: the font cell is far taller than
/// letters, so plain text is measured by its letters instead.
fn ink_top(inner: &Bx) -> i32 {
    let plain_text =
        inner.rules.is_empty() && !inner.glyphs.is_empty() && inner.glyphs.iter().all(|g| g.y == 0);
    if !plain_text {
        return inner.ascent;
    }
    inner
        .glyphs
        .iter()
        .map(|g| {
            let low = g
                .text
                .chars()
                .all(|c| "acemnorsuvwxzαγεηικμνοπρστυωχ".contains(c));
            let em = if low { 0.47 } else { 0.68 };
            (em * g.size as f32).round() as i32
        })
        .max()
        .unwrap_or(inner.ascent)
}
fn layout_accent(body: &Node, mark: Mark, wide: bool, ctx: &mut Ctx) -> Bx {
    // One letter takes its mark as a combining character, which the font places.
    if !wide && let Some((text, italic, bold)) = single_symbol(body) {
        let mut marked = text.to_string();
        marked.push(mark.combining());
        return text_box(&marked, ctx.base, italic, bold, ctx);
    }
    let inner = layout(body, ctx);
    let gap = ctx.base * 4 / 100 + 1;
    let top = ink_top(&inner);
    let width = inner.width;
    let mut out = Bx {
        width,
        ..Bx::default()
    };
    out.grow(&inner, 0, 0);
    out.add_at(inner, 0, 0);
    if mark == Mark::Bar {
        let rule = (ctx.base / 16).max(1);
        out.rules.push(Rule {
            x: 0,
            y: -(top + gap + rule),
            width,
            height: rule,
        });
        out.ascent = out.ascent.max(top + gap + rule);
        return out;
    }
    // An arrow is drawn smaller than the letters under it.
    let size = if mark == Mark::Vec {
        ctx.base * 6 / 10
    } else {
        ctx.base
    };
    let glyph = text_box(mark.spacing(), size, false, false, ctx);
    let dy = -(top + gap) + (mark.ink_bottom() * size as f32).round() as i32;
    let dx = (width - glyph.width) / 2;
    out.grow(&glyph, dx, dy);
    out.add_at(glyph, dx, dy);
    out
}
fn layout_big(text: &str, percent: i32, ctx: &mut Ctx) -> Bx {
    if text.is_empty() || text == "." {
        return Bx::default();
    }
    let size = ctx.base * percent / 100;
    let glyph = text_box(text, size, false, false, ctx);
    // Centre the glyph on the math axis, as `\left` and `\right` delimiters are.
    let dy = -(ctx.base * 25 / 100) + size * 3 / 10;
    let width = glyph.width;
    let mut out = Bx::default();
    out.grow(&glyph, 0, dy);
    out.add_at(glyph, 0, dy);
    out.width = width;
    out
}
fn layout_brace(body: &Node, label: Option<&Node>, over: bool, ticks: bool, ctx: &mut Ctx) -> Bx {
    let inner = layout(body, ctx);
    let rule = (ctx.base / 16).max(1);
    let gap = ctx.base * 8 / 100 + 1;
    let tick = if ticks { ctx.base * 15 / 100 + 1 } else { 0 };
    let width = inner.width.max(1);
    let (ascent, descent) = (inner.ascent, inner.descent);
    let mut out = Bx {
        width,
        ..Bx::default()
    };
    out.grow(&inner, 0, 0);
    out.add_at(inner, 0, 0);
    // `bar_y` is the bar's top edge; downwards is positive.
    let bar_y = if over {
        -(ascent + gap + rule)
    } else {
        descent + gap
    };
    out.rules.push(Rule {
        x: 0,
        y: bar_y,
        width,
        height: rule,
    });
    if ticks {
        // The ends turn toward the body.
        let y = if over { bar_y + rule } else { bar_y - tick };
        for x in [0, width - rule] {
            out.rules.push(Rule {
                x,
                y,
                width: rule,
                height: tick,
            });
        }
    }
    if over {
        out.ascent = out.ascent.max(-bar_y);
    } else {
        out.descent = out.descent.max(bar_y + rule);
    }
    if let Some(label) = label {
        let small = (ctx.base as f32 * SCRIPT_RATIO).round() as i32;
        let label_box = with_size(ctx, small, |ctx| layout(label, ctx));
        let dy = if over {
            bar_y - gap - label_box.descent
        } else {
            bar_y + rule + gap + label_box.ascent
        };
        let x = ((width - label_box.width) / 2).max(0);
        let label_width = label_box.width;
        out.grow(&label_box, x, dy);
        out.add_at(label_box, x, dy);
        out.width = out.width.max(x + label_width);
    }
    out
}
/// Cells in a grid: each column as wide as its widest cell, each row as tall as
/// its tallest, the whole centred on the math axis.
fn layout_table(rows: &[Vec<Node>], cols: &Cols, ctx: &mut Ctx) -> Bx {
    let base = ctx.base;
    let mut cells: Vec<Vec<Bx>> = Vec::with_capacity(rows.len());
    for row in rows {
        let mut boxes = Vec::with_capacity(row.len());
        for cell in row {
            boxes.push(layout(cell, ctx));
        }
        cells.push(boxes);
    }
    let columns = cells.iter().map(Vec::len).max().unwrap_or(0);
    if columns == 0 {
        return Bx::default();
    }
    let mut widths = vec![0; columns];
    for row in &cells {
        for (c, cell) in row.iter().enumerate() {
            widths[c] = widths[c].max(cell.width);
        }
    }
    // The space before column `c`: tight inside an aligned pair, wide between pairs.
    let gap = |c: usize| match cols {
        Cols::Aligned if c % 2 == 1 => base * 5 / 18,
        Cols::Aligned => base * 2,
        _ => base,
    };
    let mut xs = vec![0; columns];
    for c in 1..columns {
        xs[c] = xs[c - 1] + widths[c - 1] + gap(c);
    }
    let shift = |c: usize, room: i32| match cols {
        Cols::Left => 0,
        Cols::Aligned if c.is_multiple_of(2) => room,
        Cols::Aligned => 0,
        Cols::Spec(spec) => match spec.get(c) {
            Some(b'l') => 0,
            Some(b'r') => room,
            _ => room / 2,
        },
        Cols::Center => room / 2,
    };
    let (strut_up, strut_down, row_gap) = (base * 7 / 10, base * 3 / 10, base / 5);
    let heights: Vec<(i32, i32)> = cells
        .iter()
        .map(|row| {
            row.iter().fold((strut_up, strut_down), |(a, d), cell| {
                (a.max(cell.ascent), d.max(cell.descent))
            })
        })
        .collect();
    let total: i32 = heights.iter().map(|(a, d)| a + d).sum::<i32>()
        + row_gap * (heights.len() as i32 - 1).max(0);
    let axis = base * 25 / 100;
    let mut top = -(axis + total / 2);
    let mut out = Bx {
        width: xs[columns - 1] + widths[columns - 1],
        ascent: -top,
        descent: total + top,
        ..Bx::default()
    };
    for (row, &(up, down)) in cells.into_iter().zip(&heights) {
        let baseline = top + up;
        for (c, cell) in row.into_iter().enumerate() {
            let x = xs[c] + shift(c, widths[c] - cell.width);
            out.grow(&cell, x, baseline);
            out.add_at(cell, x, baseline);
        }
        top += up + down + row_gap;
    }
    out
}
fn with_size<T>(ctx: &mut Ctx, size: i32, f: impl FnOnce(&mut Ctx) -> T) -> T {
    let saved = ctx.base;
    ctx.base = size;
    let out = f(ctx);
    ctx.base = saved;
    out
}
fn layout_sqrt(index: Option<&Node>, body: &Node, ctx: &mut Ctx) -> Bx {
    let inner = layout(body, ctx);
    let pad = (ctx.base as f32 * 0.12).round() as i32;
    let rule = (ctx.base / 16).max(1);
    // The radical's ink reaches about three quarters of its size above the
    // baseline; size it so its top meets the overline over the radicand.
    let top = inner.ascent + pad;
    let size = ((top as f32 / 0.75).round() as i32).max(ctx.base);
    let root = text_box("√", size, false, false, ctx);
    let root_width = root.width;
    let dx = root_width * 3 / 4;
    let mut out = Bx::default();
    let rule_y = -top;
    out.rules.push(Rule {
        x: dx - rule,
        y: rule_y,
        width: inner.width + pad + rule,
        height: rule,
    });
    out.grow(&root, 0, 0);
    out.add_at(root, 0, 0);
    out.grow(&inner, dx, 0);
    let width = inner.width;
    out.add_at(inner, dx, 0);
    out.width = dx + width + pad;
    if let Some(index) = index {
        let small = (ctx.base as f32 * SCRIPTSCRIPT_RATIO).round() as i32;
        let index_box = with_size(ctx, small, |ctx| layout(index, ctx));
        let dy = rule_y - index_box.descent;
        out.grow(&index_box, 0, dy);
        out.add_at(index_box, 0, dy);
    }
    out
}
fn layout_delim(open: &str, close: &str, body: &Node, ctx: &mut Ctx) -> Bx {
    let inner = layout(body, ctx);
    let needed = inner.ascent + inner.descent + ctx.base / 5;
    let (ascent, descent) = ctx.m.metrics(ctx.base, false);
    let natural = (ascent + descent).max(1);
    let scale = (needed as f32 / natural as f32).max(1.0);
    let size = ((ctx.base as f32) * scale).round() as i32;
    let (a, d) = ctx.m.metrics(size, false);
    let mut out = Bx::default();
    let mut x = 0;
    let center = (inner.descent - inner.ascent) / 2;
    // Downwards is positive: a taller glyph's centre sits half its span lower.
    let dy = center + (a - d) / 2;
    if !open.is_empty() && open != "." {
        let glyph = text_box(open, size, false, false, ctx);
        let width = glyph.width;
        out.grow(&glyph, x, dy);
        out.add_at(glyph, x, dy);
        x += width;
    }
    out.grow(&inner, x, 0);
    let width = inner.width;
    out.add_at(inner, x, 0);
    x += width;
    if !close.is_empty() && close != "." {
        let glyph = text_box(close, size, false, false, ctx);
        let w = glyph.width;
        out.grow(&glyph, x, dy);
        out.add_at(glyph, x, dy);
        x += w;
    }
    out.width = x;
    out
}
fn layout_script(
    base: &Node,
    sub: Option<&Node>,
    sup: Option<&Node>,
    limits: bool,
    ctx: &mut Ctx,
) -> Bx {
    let base_box = layout(base, ctx);
    let small = (ctx.base as f32 * SCRIPT_RATIO).round() as i32;
    let sub_box = sub.map(|node| with_size(ctx, small, |ctx| layout(node, ctx)));
    let sup_box = sup.map(|node| with_size(ctx, small, |ctx| layout(node, ctx)));
    if limits {
        let gap = (ctx.base as f32 * 0.18).round() as i32;
        // Symbol and limits are centred on each other inside the widest of them,
        // so limits wider than the symbol widen the box instead of spilling out
        // to the left and over the next atom.
        let total = base_box
            .width
            .max(sup_box.as_ref().map_or(0, |b| b.width))
            .max(sub_box.as_ref().map_or(0, |b| b.width));
        let mut out = Bx {
            width: total,
            ..Bx::default()
        };
        let base_x = (total - base_box.width) / 2;
        out.grow(&base_box, base_x, 0);
        out.add_at(base_box, base_x, 0);
        if let Some(sup_box) = sup_box {
            let dy = -out.ascent - gap - sup_box.descent;
            let x = (total - sup_box.width) / 2;
            out.grow(&sup_box, x, dy);
            out.add_at(sup_box, x, dy);
        }
        if let Some(sub_box) = sub_box {
            let dy = out.descent + gap + sub_box.ascent;
            let x = (total - sub_box.width) / 2;
            out.grow(&sub_box, x, dy);
            out.add_at(sub_box, x, dy);
        }
        return out;
    }
    let kern = (ctx.base as f32 * 0.05).round() as i32;
    let mut out = Bx {
        width: base_box.width,
        ..Bx::default()
    };
    let base_width = base_box.width;
    out.grow(&base_box, 0, 0);
    out.add_at(base_box, 0, 0);
    let mut extra = 0;
    if let Some(sup_box) = sup_box {
        let dy = -(ctx.base * 45 / 100) - sup_box.ascent / 2;
        out.grow(&sup_box, base_width + kern, dy);
        let w = sup_box.width;
        out.add_at(sup_box, base_width + kern, dy);
        extra = extra.max(w);
    }
    if let Some(sub_box) = sub_box {
        let dy = (ctx.base * 15 / 100).max(0) + sub_box.descent / 2;
        out.grow(&sub_box, base_width + kern, dy);
        let w = sub_box.width;
        out.add_at(sub_box, base_width + kern, dy);
        extra = extra.max(w);
    }
    out.width = base_width + kern + extra;
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    struct Fake;
    impl Metrics for Fake {
        fn width(&mut self, text: &str, size: i32, _italic: bool, _bold: bool) -> i32 {
            text.chars().count() as i32 * size / 2
        }
        fn metrics(&mut self, size: i32, _italic: bool) -> (i32, i32) {
            (size * 3 / 4, size / 4)
        }
    }
    fn draw(tex: &str) -> Formula {
        typeset(tex, 16, &mut Fake).expect("typeset")
    }
    #[test]
    fn glyphs_advance_once_per_atom() {
        let f = draw("x");
        assert_eq!(f.width, 8);
        assert_eq!(f.glyphs[0].x, 0);
        let f = draw("ab");
        assert_eq!(f.width, 16);
        assert_eq!(f.glyphs[1].x, 8);
    }
    #[test]
    fn typesets_scripts_and_symbols() {
        let f = draw(r"w_j(s)L_{j,s}");
        assert!(f.width > 30);
        assert!(f.glyphs.iter().any(|g| g.text == "w"));
        assert!(
            f.glyphs
                .iter()
                .any(|g| g.text == "j" && g.size < 16 && g.y > 0)
        );
    }
    #[test]
    fn fraction_draws_a_rule() {
        let f = draw(r"\frac{a+b}{c}");
        assert_eq!(f.rules.len(), 1);
        assert!(f.rules[0].width > 0);
        assert!(f.ascent > 16 && f.descent > 8);
    }
    #[test]
    fn sqrt_has_an_overline() {
        let f = draw(r"\sqrt{x^2+y}");
        assert!(f.glyphs.iter().any(|g| g.text == "√"));
        assert!(f.rules.iter().any(|r| r.width > 4));
    }
    #[test]
    fn operators_take_limits() {
        let f = draw(r"\sum_{i=1}^{n} x_i");
        assert!(f.glyphs.iter().any(|g| g.text == "∑"));
        let sup = f.glyphs.iter().find(|g| g.text == "n").unwrap();
        let sub = f.glyphs.iter().find(|g| g.text == "i").unwrap();
        assert!(sup.y < 0 && sub.y > 0);
    }
    #[test]
    fn wide_limits_widen_the_box_instead_of_spilling_out() {
        // The limits are wider than the symbol: nothing may start left of the
        // box, and the next operator's limits must start after these end.
        let f = draw(r"\sum_{i=1}^{N}\sum_{t=0}^{T}x");
        assert!(f.glyphs.iter().all(|g| g.x >= 0), "{:?}", f.glyphs);
        let right = |text: &str, from: i32| {
            f.glyphs
                .iter()
                .filter(|g| g.text == text && g.x >= from)
                .map(|g| g.x)
                .min()
                .unwrap()
        };
        let sums: Vec<&Glyph> = f.glyphs.iter().filter(|g| g.text == "∑").collect();
        assert_eq!(sums.len(), 2);
        // Right edge of the first limits: its "1" starts at `one` and is 11/2 wide.
        let one = right("1", 0);
        let second_sub = f.glyphs.iter().find(|g| g.text == "t").unwrap().x;
        assert!(second_sub >= one + 5, "{second_sub} vs {one}");
    }
    #[test]
    fn delimiters_scale_to_their_body() {
        let f = draw(r"\left[\frac{a}{b}\right]");
        let bracket = f.glyphs.iter().find(|g| g.text == "[").unwrap();
        assert!(bracket.size > 16);
    }
    #[test]
    fn unknown_commands_keep_their_name() {
        let pieces = inline(r"\foo{x}+1");
        let text: String = pieces.into_iter().map(|p| p.0).collect();
        assert!(text.contains("foo"));
    }
    #[test]
    fn unbalanced_input_is_rejected() {
        assert!(typeset(r"\frac{a}{b", 16, &mut Fake).is_none());
    }
    #[test]
    fn inline_math_marks_scripts() {
        let pieces = inline(r"x_i^2");
        assert!(pieces.iter().any(|(t, s, _)| t == "i" && *s == -1));
        assert!(pieces.iter().any(|(t, s, _)| t == "2" && *s == 1));
    }
}
