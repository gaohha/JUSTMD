//! Formulas inside Markdown: where a formula starts and ends, and what stays
//! literal. The summary line (`cargo test --test math_markdown -- --nocapture`) is
//! metric M2 of 测试记录.md.
use feathermd::{
    document::SourceLine,
    markdown::{self, Block, Kind, Span},
};

fn lines(texts: &[&str]) -> Vec<SourceLine> {
    let mut start = 0;
    texts
        .iter()
        .map(|text| {
            let line = SourceLine {
                start,
                end: start + text.len() as u64 + 1,
                text: (*text).to_string(),
                continued: false,
            };
            start = line.end;
            line
        })
        .collect()
}
fn blocks(texts: &[&str]) -> Vec<Block> {
    markdown::blocks(&lines(texts), false)
}
fn math_text(spans: &[Span]) -> String {
    spans
        .iter()
        .filter(|s| s.math)
        .map(|s| s.text.as_str())
        .collect()
}
fn plain_text(spans: &[Span]) -> String {
    spans
        .iter()
        .filter(|s| !s.math)
        .map(|s| s.text.as_str())
        .collect()
}
fn all_text(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

type Check = fn() -> bool;

fn cases() -> Vec<(&'static str, Check)> {
    vec![
        (
            "paren delimiters end at the matching backslash-paren",
            || {
                let spans = markdown::inline(r"so \(f(x)\) holds");
                math_text(&spans) == "f(x)" && !all_text(&spans).contains('\\')
            },
        ),
        ("a dollar inside a code span stays literal", || {
            let spans = markdown::inline("write `$x^2$` for math");
            spans.iter().any(|s| s.code && s.text == "$x^2$") && math_text(&spans).is_empty()
        }),
        ("a double-backtick code span keeps its dollars", || {
            let spans = markdown::inline("use ``a $b$ c`` here");
            spans.iter().any(|s| s.code && s.text.contains("$b$")) && math_text(&spans).is_empty()
        }),
        ("an escaped dollar is not an opening mark", || {
            let spans = markdown::inline(r"costs \$5, and $x$ is a symbol");
            plain_text(&spans).contains("$5, and ") && math_text(&spans) == "x"
        }),
        ("prices stay text", || {
            let spans = markdown::inline("it costs $5 and $6 in total");
            math_text(&spans).is_empty() && all_text(&spans) == "it costs $5 and $6 in total"
        }),
        ("double dollars inside a sentence", || {
            let spans = markdown::inline("see $$a+b$$ here");
            math_text(&spans) == "a+b" && !all_text(&spans).contains('$')
        }),
        (
            "a display formula keeps the text after its closing marks",
            || {
                let blocks = blocks(&["$$E=mc^2$$ (1)"]);
                blocks.len() == 1
                    && blocks[0].kind == Kind::Math
                    && blocks[0].spans[0].text.contains("E=mc^2")
                    && blocks[0].spans[0].text.contains("(1)")
            },
        ),
        (
            "a multi-line display formula keeps its trailing number",
            || {
                let blocks = blocks(&["$$", "a=b", "$$ (2)"]);
                blocks.len() == 1
                    && blocks[0].kind == Kind::Math
                    && blocks[0].spans[0].text.contains("a=b")
                    && blocks[0].spans[0].text.contains("(2)")
            },
        ),
        ("a bare align environment is a display formula", || {
            let blocks = blocks(&[r"\begin{align}", r"a &= b \\", "c &= d", r"\end{align}"]);
            blocks.len() == 1 && blocks[0].kind == Kind::Math
        }),
        (
            "an equation* environment on one line is a display formula",
            || {
                let blocks = blocks(&[r"\begin{equation*} x=1 \end{equation*}"]);
                blocks.len() == 1 && blocks[0].kind == Kind::Math
            },
        ),
        ("a multi-line dollar block is one formula", || {
            let blocks = blocks(&["$$", r"\frac{a}{b}", "$$"]);
            blocks.len() == 1 && blocks[0].kind == Kind::Math
        }),
        ("an unclosed dollar block stays text", || {
            let blocks = blocks(&["$$ x = 1", "no closing mark"]);
            blocks.iter().all(|b| b.kind != Kind::Math)
        }),
        ("a fenced block is never a formula", || {
            let blocks = blocks(&["```", "$$x$$", "```"]);
            blocks.iter().all(|b| b.kind != Kind::Math)
        }),
        ("inline hat shows its mark, not its name", || {
            let spans = markdown::inline(r"$\hat{y}$");
            let text = all_text(&spans);
            text.contains('\u{302}') && !text.contains("hat")
        }),
        ("inline boldsymbol shows the letter", || {
            let text = all_text(&markdown::inline(r"$\boldsymbol{\theta}$"));
            text.contains('θ') && !text.contains("bold") && !text.contains('\\')
        }),
        ("inline blackboard letters", || {
            let text = all_text(&markdown::inline(r"$x\in\mathbb{R}^n$"));
            text.contains('ℝ') && !text.contains('ℛ')
        }),
        ("an inline matrix is flattened without markup", || {
            let text = all_text(&markdown::inline(r"$\begin{pmatrix}a&b\\c&d\end{pmatrix}$"));
            !text.contains("begin")
                && !text.contains("pmatrix")
                && !text.contains('\\')
                && !text.contains('&')
        }),
        (
            "an inline function name is spaced from its argument",
            || all_text(&markdown::inline(r"$\sin x$")).contains("sin x"),
        ),
    ]
}

#[test]
fn markdown_math_boundaries() {
    let cases = cases();
    let total = cases.len();
    let failed: Vec<&str> = cases
        .iter()
        .filter(|(_, check)| !check())
        .map(|(name, _)| *name)
        .collect();
    println!(
        "M2 markdown math: {}/{} ({:.1}%)",
        total - failed.len(),
        total,
        100.0 * (total - failed.len()) as f64 / total as f64
    );
    assert!(
        failed.is_empty(),
        "{} of {total} cases failed:\n{}",
        failed.len(),
        failed.join("\n")
    );
}
