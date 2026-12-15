//! Hostile or broken formulas must not overflow the stack: the reader parses
//! them on its UI thread (1 MiB stack), and a crash there would lose the window.
use feathermd::math::{self, Metrics};

struct Fake;
impl Metrics for Fake {
    fn width(&mut self, text: &str, size: i32, _italic: bool, _bold: bool) -> i32 {
        text.chars().count() as i32 * size / 2
    }
    fn metrics(&mut self, size: i32, _italic: bool) -> (i32, i32) {
        (size * 4 / 5, size / 5)
    }
}

/// Runs `f` on a thread with the UI thread's 1 MiB stack.
fn on_small_stack(f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn nested_groups_and_fractions_are_refused_before_the_stack_runs_out() {
    on_small_stack(|| {
        let braces = format!("{}x{}", "{".repeat(20_000), "}".repeat(20_000));
        assert!(math::typeset(&braces, 16, &mut Fake).is_none());
        let fracs = format!("{}x", r"\frac".repeat(20_000));
        assert!(math::typeset(&fracs, 16, &mut Fake).is_none());
        let scripts = format!("x{}", "^{".repeat(20_000));
        assert!(math::typeset(&scripts, 16, &mut Fake).is_none());
        let lefts = format!("{}x{}", r"\left(".repeat(5_000), r"\right)".repeat(5_000));
        assert!(math::typeset(&lefts, 16, &mut Fake).is_none());
    });
}

#[test]
fn nested_inline_commands_are_bounded() {
    on_small_stack(|| {
        let nested = format!("{}x{}", r"\mathbf{".repeat(20_000), "}".repeat(20_000));
        let _ = math::inline(&nested);
        let hats = format!("{}x{}", r"\hat{".repeat(20_000), "}".repeat(20_000));
        let _ = math::inline(&hats);
    });
}

#[test]
fn an_oversized_formula_falls_back_to_text() {
    on_small_stack(|| {
        let long = "x+".repeat(40_000);
        assert!(math::typeset(&long, 16, &mut Fake).is_none());
        let sane = "x+".repeat(200);
        assert!(math::typeset(&sane, 16, &mut Fake).is_some());
    });
}
