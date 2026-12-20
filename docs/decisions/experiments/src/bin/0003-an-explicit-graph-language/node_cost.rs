//! What a node costs, against what it runs.
//!
//! The same work, adding 1 to an input n times, built four ways, and timed
//! per send:
//!
//! - **n nodes**: a `map_cell` per addition, the way the REPL builds a
//!   definition today, one node per registry function.
//! - **1 node, tree-walk**: one `map_cell` whose function walks an
//!   expression tree of the n additions.
//! - **1 node, closures**: one `map_cell` running the same tree compiled to
//!   nested closures.
//! - **1 node, native**: one `map_cell` adding n in one step. Compiled code
//!   can't do better than this: it is what's left of the node once its body
//!   costs nothing.
//!
//! Each cell is the median of five runs of 200,000 sends, after a warm-up.
//! A send with no nodes but the input and its listener is the baseline. The
//! listener sums every value it sees, and the run asserts that the sum is the
//! same for all four builds at each n, which is what makes them the same
//! work.
use std::cell::Cell as StdCell;
use std::hint::black_box;
use std::rc::Rc;
use std::time::Instant;

use portia::prelude::*;

const SENDS: i64 = 200_000;
const RUNS: usize = 5;

/// An expression over one input, `x`.
enum Expr {
    X,
    Lit(i64),
    Add(Box<Expr>, Box<Expr>),
}

/// `(add (add (add x 1) 1) ... 1)`, `n` additions deep.
fn chain(n: usize) -> Expr {
    (0..n).fold(Expr::X, |acc, _| {
        Expr::Add(Box::new(acc), Box::new(Expr::Lit(1)))
    })
}

fn walk(expr: &Expr, x: i64) -> i64 {
    match expr {
        Expr::X => x,
        Expr::Lit(n) => *n,
        Expr::Add(a, b) => walk(a, x).wrapping_add(walk(b, x)),
    }
}

type Code = Rc<dyn Fn(i64) -> i64>;

fn compile(expr: &Expr) -> Code {
    match expr {
        Expr::X => Rc::new(|x| x),
        Expr::Lit(n) => {
            let n = *n;
            Rc::new(move |_| n)
        }
        Expr::Add(a, b) => {
            let (a, b) = (compile(a), compile(b));
            Rc::new(move |x| a(x).wrapping_add(b(x)))
        }
    }
}

/// How one row builds its output cell from the input cell.
#[derive(Clone, Copy)]
enum Build {
    Baseline,
    Nodes,
    TreeWalk,
    Closures,
    Native,
}

impl Build {
    fn label(self) -> &'static str {
        match self {
            Build::Baseline => "input and listener only",
            Build::Nodes => "n nodes",
            Build::TreeWalk => "1 node, tree-walk",
            Build::Closures => "1 node, closures",
            Build::Native => "1 node, native",
        }
    }

    fn build(self, b: &mut BuildContext, x: Cell<i64>, n: usize) -> Cell<i64> {
        match self {
            Build::Baseline => x,
            Build::Nodes => (0..n).fold(x, |cell, _| cell.map_cell(b, |v| v.wrapping_add(1))),
            Build::TreeWalk => {
                let expr = black_box(chain(n));
                x.map_cell(b, move |v| walk(&expr, *v))
            }
            Build::Closures => {
                let code = compile(&black_box(chain(n)));
                x.map_cell(b, move |v| code(*v))
            }
            Build::Native => {
                let k = black_box(i64::try_from(n).unwrap_or(i64::MAX));
                x.map_cell(b, move |v| v.wrapping_add(k))
            }
        }
    }
}

/// One run: nanoseconds per send, and the checksum.
fn run(build: Build, n: usize) -> (f64, i64) {
    let mut rt = Runtime::local();
    let (input, out) = rt.build(|b| {
        let (x, input) = b.input_cell(0i64);
        (input, build.build(b, x, n))
    });
    let sum = Rc::new(StdCell::new(0i64));
    let seen = sum.clone();
    let _listener = rt.listen_cell(out, move |v: &i64| seen.set(seen.get().wrapping_add(*v)));
    for i in 0..1000 {
        rt.send(input, i);
    }
    sum.set(0);
    let start = Instant::now();
    for i in 0..SENDS {
        rt.send(input, black_box(i));
    }
    let ns =
        start.elapsed().as_secs_f64() * 1e9 / f64::from(u32::try_from(SENDS).unwrap_or(u32::MAX));
    (ns, sum.get())
}

/// The median of [`RUNS`] runs, and their checksum, which must agree.
fn measure(build: Build, n: usize) -> (f64, i64) {
    let mut times = Vec::with_capacity(RUNS);
    let mut checksum = None;
    for _ in 0..RUNS {
        let (ns, sum) = run(build, n);
        assert!(checksum.is_none_or(|c| c == sum), "runs disagree");
        checksum = Some(sum);
        times.push(ns);
    }
    times.sort_by(f64::total_cmp);
    (times[RUNS / 2], checksum.unwrap_or_default())
}

pub fn main() {
    let (ns, _) = measure(Build::Baseline, 0);
    println!("{:<24} {ns:>6.0} ns/send", Build::Baseline.label());
    println!();
    println!("{:<24} {:>8} {:>8} {:>8}", "", "n=1", "n=10", "n=100");
    let builds = [
        Build::Nodes,
        Build::TreeWalk,
        Build::Closures,
        Build::Native,
    ];
    let sizes = [1, 10, 100];
    let mut checksums = [None; 3];
    for build in builds {
        print!("{:<24}", build.label());
        for (column, &n) in sizes.iter().enumerate() {
            let (ns, sum) = measure(build, n);
            assert!(
                checksums[column].is_none_or(|c| c == sum),
                "{} at n={n} did different work",
                build.label()
            );
            checksums[column] = Some(sum);
            print!(" {:>8}", format!("{ns:.0} ns"));
        }
        println!();
    }
}
