//! Display-formula coverage: what notes and papers write between `$$` marks should
//! typeset, not leak command names into the text. One check per snippet; the
//! summary line (`cargo test --test math_syntax -- --nocapture`) is metric M1 of
//! 测试记录.md.
use feathermd::math::{self, Formula, Glyph, Metrics};
use std::time::Instant;

struct Fake;
impl Metrics for Fake {
    fn width(&mut self, text: &str, size: i32, _italic: bool, _bold: bool) -> i32 {
        text.chars().count() as i32 * size / 2
    }
    fn metrics(&mut self, size: i32, _italic: bool) -> (i32, i32) {
        (size * 4 / 5, size / 5)
    }
}

const BASE: i32 = 16;
type Check = fn(&Formula) -> bool;

fn draw(tex: &str) -> Option<Formula> {
    math::typeset(tex, BASE, &mut Fake)
}
fn glyph<'a>(f: &'a Formula, text: &str) -> Option<&'a Glyph> {
    f.glyphs.iter().find(|g| g.text == text)
}
/// The lowest glyph with this text (largest y), for the last row of a stack.
fn lowest<'a>(f: &'a Formula, text: &str) -> Option<&'a Glyph> {
    f.glyphs
        .iter()
        .filter(|g| g.text == text)
        .max_by_key(|g| g.y)
}
fn has(f: &Formula, needle: &str) -> bool {
    f.glyphs.iter().any(|g| g.text.contains(needle))
}
fn styled(f: &Formula, text: &str, bold: bool, italic: Option<bool>) -> bool {
    f.glyphs
        .iter()
        .any(|g| g.text == text && g.bold == bold && italic.is_none_or(|i| g.italic == i))
}

fn cases() -> Vec<(&'static str, &'static str, Check)> {
    vec![
        // Accents: the mark must show, the command name must not.
        ("hat", r"\hat{y}=\sigma(Wx+b)", |f| {
            has(f, "\u{302}") && !has(f, "hat")
        }),
        ("bar", r"\bar{x}", |f| {
            (has(f, "\u{304}") || !f.rules.is_empty()) && !has(f, "√") && !has(f, "bar")
        }),
        ("tilde", r"\tilde{w}", |f| {
            has(f, "\u{303}") && !has(f, "tilde")
        }),
        ("vec", r"\vec{v}", |f| has(f, "\u{20d7}") && !has(f, "vec")),
        ("dot and ddot", r"\dot{x}+\ddot{x}", |f| {
            has(f, "\u{307}") && has(f, "\u{308}") && !has(f, "dot")
        }),
        ("widehat", r"\widehat{xy}", |f| {
            has(f, "\u{2c6}") && !has(f, "widehat")
        }),
        ("overline", r"\overline{AB}", |f| {
            !f.rules.is_empty() && !has(f, "√")
        }),
        // Bold and blackboard faces.
        ("boldsymbol", r"\boldsymbol{\theta}^{*}", |f| {
            styled(f, "θ", true, None) && !has(f, "boldsymbol")
        }),
        ("bm", r"\bm{x}+1", |f| {
            styled(f, "x", true, None) && !has(f, "bm")
        }),
        ("mathbf with a greek letter", r"\mathbf{\Sigma}", |f| {
            styled(f, "Σ", true, None) && !has(f, "mathbf")
        }),
        ("mathit is italic", r"\mathit{ab}", |f| {
            f.glyphs.iter().any(|g| g.text.contains('a') && g.italic)
        }),
        ("textbf", r"\textbf{loss}", |f| {
            styled(f, "loss", true, None) && !has(f, "textbf")
        }),
        ("mathbb R", r"\mathbb{R}^n", |f| has(f, "ℝ") && !has(f, "ℛ")),
        ("mathbb E", r"\mathbb{E}_{x\sim p}[f(x)]", |f| has(f, "𝔼")),
        ("mathcal L", r"\mathcal{L}(\theta)", |f| has(f, "ℒ")),
        ("mathbb one", r"\mathbb{1}[x>0]", |f| has(f, "𝟙")),
        // Environments are stacks of rows, not one line.
        (
            "aligned",
            r"\begin{aligned} a &= b+c \\ d &= e \end{aligned}",
            |f| {
                let eq: Vec<&Glyph> = f.glyphs.iter().filter(|g| g.text == "=").collect();
                let (a, d) = (glyph(f, "a"), glyph(f, "d"));
                !has(f, "begin")
                    && !has(f, "aligned")
                    && eq.len() == 2
                    && eq[0].x == eq[1].x
                    && matches!((a, d), (Some(a), Some(d)) if a.y != d.y && a.x == d.x)
            },
        ),
        (
            "cases",
            r"f(x)=\begin{cases} x & x>0 \\ 0 & \text{otherwise} \end{cases}",
            |f| {
                let brace = f.glyphs.iter().any(|g| g.text == "{" && g.size > BASE);
                let other = glyph(f, "otherwise");
                let zero = lowest(f, "0");
                !has(f, "cases")
                    && brace
                    && matches!((other, zero), (Some(o), Some(z)) if o.y == z.y && o.y > 0)
            },
        ),
        (
            "pmatrix",
            r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}",
            |f| {
                let (a, b, c) = (glyph(f, "a"), glyph(f, "b"), glyph(f, "c"));
                !has(f, "pmatrix")
                    && f.glyphs.iter().any(|g| g.text == "(" && g.size > BASE)
                    && matches!((a, b, c), (Some(a), Some(b), Some(c))
                        if a.y == b.y && a.y != c.y && a.x == c.x && b.x > a.x)
            },
        ),
        ("bmatrix", r"\begin{bmatrix}1&2\\3&4\end{bmatrix}", |f| {
            has(f, "[")
                && matches!((glyph(f, "1"), glyph(f, "3")), (Some(a), Some(c)) if a.y != c.y)
        }),
        (
            "vmatrix",
            r"\begin{vmatrix} a & b \\ c & d \end{vmatrix}",
            |f| has(f, "|") && !has(f, "vmatrix"),
        ),
        (
            "array with a column spec",
            r"\begin{array}{cc} a & b \\ c & d \end{array}",
            |f| {
                !has(f, "cc")
                    && !has(f, "array")
                    && matches!((glyph(f, "a"), glyph(f, "c")), (Some(a), Some(c)) if a.y != c.y)
            },
        ),
        // Equation numbers and sizing commands.
        ("tag", r"E=mc^2 \tag{1}", |f| {
            has(f, "(1)") && !has(f, "tag")
        }),
        ("Big parentheses", r"\Big( \frac{a}{b} \Big)", |f| {
            !has(f, "Big") && has(f, "(")
        }),
        ("bigl and bigr", r"\bigl( x \bigr)", |f| !has(f, "big")),
        ("binom", r"\binom{n}{k}", |f| {
            !has(f, "binom") && has(f, "(") && f.rules.is_empty()
        }),
        ("underbrace", r"\underbrace{a+b}_{n}", |f| {
            !has(f, "underbrace") && !f.rules.is_empty() && glyph(f, "n").is_some_and(|g| g.y > 0)
        }),
        ("overbrace", r"\overbrace{a+b}^{n}", |f| {
            !has(f, "overbrace") && !f.rules.is_empty() && glyph(f, "n").is_some_and(|g| g.y < 0)
        }),
        ("cfrac", r"\cfrac{1}{2}", |f| {
            !has(f, "cfrac") && !f.rules.is_empty()
        }),
        // Named operators: limits underneath, a thin space after the name.
        ("lim puts its limit below", r"\lim_{x\to 0} f(x)", |f| {
            glyph(f, "x").is_some_and(|g| g.size < BASE && g.y > 0 && g.x < 24)
        }),
        ("max puts its limit below", r"\max_{i} a_i", |f| {
            glyph(f, "i").is_some_and(|g| g.size < BASE && g.y > 0 && g.x < 24)
        }),
        ("sin x is spaced", r"\sin x", |f| {
            glyph(f, "x").is_some_and(|g| g.x > 24)
        }),
        ("log p is spaced", r"\log p", |f| {
            glyph(f, "p").is_some_and(|g| g.x > 24)
        }),
        (
            "operatorname with a star",
            r"\operatorname*{argmax}_{x} f(x)",
            |f| !has(f, "*") && glyph(f, "x").is_some_and(|g| g.y > 0),
        ),
        // Delimiters and symbols that used to vanish or print their names.
        ("floor", r"\left\lfloor x \right\rfloor", |f| {
            has(f, "⌊") && has(f, "⌋")
        }),
        ("ceil", r"\left\lceil x \right\rceil", |f| {
            has(f, "⌈") && has(f, "⌉")
        }),
        ("angle brackets from < and >", r"\left< x \right>", |f| {
            has(f, "⟨") && has(f, "⟩")
        }),
        ("because and therefore", r"a \because b \therefore c", |f| {
            has(f, "∵") && has(f, "∴")
        }),
        ("implies and iff", r"A \implies B \iff C", |f| {
            has(f, "⟹") && has(f, "⟺")
        }),
        ("cong", r"A \cong B", |f| has(f, "≅")),
        ("xrightarrow", r"A \xrightarrow{f} B", |f| {
            !has(f, "xrightarrow") && glyph(f, "f").is_some_and(|g| g.y < 0)
        }),
        // Controls: these already worked and must keep working.
        ("fraction and root", r"\frac{a}{b}+\sqrt{x}", |f| {
            !f.rules.is_empty() && has(f, "√")
        }),
        ("sum with limits", r"\sum_{i=1}^{n} x_i", |f| has(f, "∑")),
        (
            "right bar with a subscript",
            r"\left.\frac{df}{dx}\right|_{x=0}",
            |f| has(f, "|"),
        ),
    ]
}

#[test]
fn display_formula_snippets_typeset_without_leaking_commands() {
    let cases = cases();
    let total = cases.len();
    let mut failed = Vec::new();
    for (name, tex, check) in cases {
        match draw(tex) {
            Some(f) if check(&f) => {}
            Some(f) => failed.push(format!(
                "{name}: {tex}  ->  {:?}",
                f.glyphs.iter().map(|g| g.text.as_str()).collect::<Vec<_>>()
            )),
            None => failed.push(format!("{name}: {tex}  ->  rejected")),
        }
    }
    println!(
        "M1 display formula coverage: {}/{} ({:.1}%)",
        total - failed.len(),
        total,
        100.0 * (total - failed.len()) as f64 / total as f64
    );
    assert!(
        failed.is_empty(),
        "{} of {total} snippets failed:\n{}",
        failed.len(),
        failed.join("\n")
    );
}

#[test]
fn malformed_input_is_rejected_not_panicked() {
    for tex in [
        r"\frac{a}{b",
        r"\begin{pmatrix} a & b",
        r"\left( x",
        r"\hat",
        r"\begin{cases}",
        r"x^",
        r"\underbrace",
        r"}{",
        r"\begin{aligned} a &= \end{aligned}",
    ] {
        // Either outcome is fine; what matters is that it returns.
        let _ = draw(tex);
    }
}

/// M7: a long formula (300 fractions) typeset in release mode; run with
/// `cargo test --release --test math_syntax -- --ignored --nocapture`.
#[test]
#[ignore]
fn long_formula_timing() {
    let tex = vec![r"\frac{a_i}{b_i}"; 300].join("+");
    let mut samples = Vec::new();
    for _ in 0..7 {
        let start = Instant::now();
        let f = draw(&tex).expect("typeset");
        samples.push(start.elapsed().as_secs_f64() * 1000.0);
        assert!(f.width > 0);
    }
    samples.sort_by(f64::total_cmp);
    println!("M7 long formula typeset p50: {:.3} ms", samples[3]);
}
