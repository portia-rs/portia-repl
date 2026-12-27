//! Loops through a `hold`: how a graph accumulates. A snapshot or a filter
//! reads a cell from before the instant, so a hold that reads itself through
//! one waits on nothing, and the cycle check lets it through.

mod common;

use common::{TICK, listing, ticking, transcript, with_manual_clock};
use portia_repl::Repl;

const SUM: &str = "(def sum (hold (snapshot (fn [e sum] (add e sum)) s sum) 0))";

#[test]
fn a_new_hold_accumulates_by_naming_itself() {
    for seed in 0..16 {
        let mut repl = Repl::new();
        repl.set_shuffle_seed(Some(seed));
        transcript(
            &mut repl,
            &[
                ("(input s Int)", &[]),
                (SUM, &[]),
                ("(watch sum)", &["sum = 0"]),
                ("(send s 1)", &["sum = 1"]),
                ("(send s 2)", &["sum = 3"]),
                ("(send s 3)", &["sum = 6"]),
            ],
        );
    }
}

#[test]
fn an_accumulator_is_redefined_with_its_state_or_without() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            (SUM, &[]),
            ("(watch sum)", &["sum = 0"]),
            ("(send s 5)", &["sum = 5"]),
            // Count down from here.
            (
                "(def sum (hold (snapshot (fn [e sum] (sub sum e)) s sum) (sample sum)))",
                &["sum = 5"],
            ),
            ("(send s 1)", &["sum = 4"]),
            ("(send s 1)", &["sum = 3"]),
            (
                "(def sum (hold (snapshot (fn [e sum] (add sum e)) s sum) (default sum)))",
                &["sum = 5"],
            ),
            ("(send s 1)", &["sum = 6"]),
        ],
    );
}

#[test]
fn a_redefinition_can_close_a_loop_through_another_binding() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            ("(def c (hold s 0))", &[]),
            ("(def t (snapshot (fn [e c] (add e c)) s c))", &[]),
            ("(watch c)", &["c = 0"]),
            ("(send s 5)", &["c = 5"]),
            ("(def c (hold t (sample c)))", &["c = 5"]),
            ("(send s 1)", &["c = 6"]),
            ("(send s 2)", &["c = 8"]),
            // The other side can be redefined under it.
            ("(def t (snapshot (fn [e c] (mul e c)) s c))", &[]),
            ("(send s 2)", &["c = 16"]),
        ],
    );
}

#[test]
fn a_filter_closes_a_loop_too() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            // The greatest so far.
            (
                "(def most (hold (filter (fn [e most] (gt e most)) s most) 0))",
                &[],
            ),
            ("(watch most)", &["most = 0"]),
            ("(send s 3)", &["most = 3"]),
            ("(send s 2)", &[]),
            ("(send s 4)", &["most = 4"]),
        ],
    );
}

#[test]
fn scan_is_an_accumulator_and_a_second_snapshot() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Str)", &[]),
            // Number each event: the count is the state, and not the output.
            ("(def n (hold (snapshot (fn [e n] (add n 1)) s n) 0))", &[]),
            (
                "(def numbered (snapshot (fn [e n] (cat (str (add n 1)) e)) s n))",
                &[],
            ),
            ("(watch numbered)", &[]),
            ("(send s \"a\")", &["numbered = 1a"]),
            ("(send s \"b\")", &["numbered = 2b"]),
        ],
    );
}

#[test]
fn a_hold_reads_itself_through_a_lift_or_a_defgraph() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            // The lift steps with `c`, and the snapshot reads it before that.
            (
                "(def c (hold (snapshot (fn [e d] (add e d)) s (lift (fn [c] (mul c 10)) c)) 1))",
                &[],
            ),
            ("(watch c)", &["c = 1"]),
            ("(send s 2)", &["c = 12"]),
            ("(send s 3)", &["c = 123"]),
            // A call only depends on what its body does.
            (
                "(defgraph summed [s c] (snapshot (fn [e c] (add e c)) s c))",
                &[],
            ),
            ("(def d (hold (summed s d) 0))", &[]),
            ("(watch d)", &["d = 0"]),
            ("(send s 4)", &["c = 1234", "d = 4"]),
            ("(def d (hold (summed s d) (sample d)))", &["d = 4"]),
            ("(send s 5)", &["c = 12345", "d = 9"]),
        ],
    );
}

#[test]
fn a_timer_drives_an_accumulator() {
    let (mut repl, ticks) = with_manual_clock();
    ticking(
        &mut repl,
        &ticks,
        &[
            ("(tick t 1000)", &[]),
            (
                "(def sum (hold (snapshot (fn [e sum] (add e sum)) t sum) 0))",
                &[],
            ),
            ("(watch sum)", &["sum = 0"]),
            (TICK, &["sum = 1"]),
            (TICK, &["sum = 3"]),
            (TICK, &["sum = 6"]),
        ],
    );
}

#[test]
fn a_loop_is_collected_when_it_is_left_behind() {
    let mut repl = Repl::new();
    repl.run("(input s Int)");
    let start = repl.live_nodes();
    repl.run(SUM);
    // The binding's four, the hold and its slot, and the snapshot's two. A
    // new hold also reads itself through a loop's node, and a redefined one
    // names the binding.
    let new = repl.live_nodes() - start;
    for _ in 0..20 {
        repl.run("(def sum (hold (snapshot (fn [e sum] (add e sum)) s sum) (sample sum)))");
    }
    let redefined = repl.live_nodes() - start;
    assert_eq!((new, redefined), (4 + 2 + 2 + 1, 4 + 2 + 2));
    repl.run("(def sum 1)");
    assert_eq!(repl.live_nodes() - start, 4 + 1);
    transcript(
        &mut repl,
        &[("(watch sum)", &["sum = 1"]), ("(send s 1)", &[])],
    );
}

#[test]
fn a_loop_that_reads_nothing_is_still_a_cycle() {
    let mut repl = Repl::new();
    for line in [
        "(input s Int)",
        SUM,
        "(def x 1)",
        "(def y (lift (fn [x] (add x 1)) x))",
        "(def t (map (fn [e] e) s))",
        "(def u (filter (fn [e sum] true) t sum))",
        "(defgraph up [a] (lift (fn [a] (add a 1)) a))",
        "(watch sum)",
    ] {
        repl.run(line);
    }
    let before = listing(&mut repl);
    let nodes = repl.live_nodes();
    transcript(
        &mut repl,
        &[
            (
                "(def x (lift (fn [y] y) y))",
                &["error: (def x (lift (fn [y] y) y)) would make a cycle: x -> y -> x"],
            ),
            (
                "(def x (up y))",
                &["error: (def x (up y)) would make a cycle: x -> y -> x"],
            ),
            // A snapshot depends on its stream, whatever it reads.
            (
                "(def t (snapshot (fn [e sum] e) u sum))",
                &["error: (def t (snapshot (fn [e sum] e) u sum)) would make a cycle: t -> u -> t"],
            ),
            (
                "(def t (merge (fn [a b] a) s u))",
                &["error: (def t (merge (fn [a b] a) s u)) would make a cycle: t -> u -> t"],
            ),
            // Only a hold can name itself before it's bound.
            (
                "(def z (lift (fn [z] z) z))",
                &["error: no binding named z"],
            ),
            (
                "(def z (snapshot (fn [e z] e) s z))",
                &["error: no binding named z"],
            ),
            // It's a cell there, of its initial value's type.
            (
                "(def z (hold z 0))",
                &["error: z is a cell, and a hold takes a stream"],
            ),
            (
                "(def z (hold (map (fn [e] e) z) 0))",
                &["error: z is a cell, and a map takes a stream"],
            ),
            (
                "(def z (hold (snapshot (fn [e z] (add e z)) s z) \"\"))",
                &["error: add takes Int as argument 2, and z is Str"],
            ),
            // And there's nothing in it yet to start from.
            (
                "(def z (hold (snapshot (fn [e z] z) s z) (sample z)))",
                &["error: no binding named z"],
            ),
        ],
    );
    assert_eq!(listing(&mut repl), before);
    assert_eq!(repl.live_nodes(), nodes);
    transcript(&mut repl, &[("(send s 5)", &["sum = 5"])]);
}

#[test]
fn a_new_hold_named_in_a_fn_is_refused_as_the_cell_it_will_be() {
    let mut repl = Repl::new();
    transcript(
        &mut repl,
        &[
            ("(input s Int)", &[]),
            ("(def x 1)", &[]),
            // The way to write an accumulator that doesn't work.
            (
                "(def n (hold (map (fn [e] (add e n)) s) 0))",
                &["error: n is a cell, and a fn sees only its parameters: pass n to a snapshot"],
            ),
            (
                "(def n (hold (snapshot (fn [e x] (add e n)) s x) 0))",
                &["error: n is a cell, and a fn sees only its parameters: pass n to the snapshot"],
            ),
            (
                "(def n (hold (filter (fn [e] (gt e n)) s) 0))",
                &["error: n is a cell, and a fn sees only its parameters: pass n to the filter"],
            ),
            // However deep it is.
            (
                "(def n (hold (map (fn [e] e) (map (fn [e] (add e n)) s)) 0))",
                &["error: n is a cell, and a fn sees only its parameters: pass n to a snapshot"],
            ),
            // A parameter of the same name is the parameter.
            ("(def n (hold (snapshot (fn [e n] (add e n)) s n) 0))", &[]),
            // Nothing else can name itself, so there it's only unknown.
            (
                "(def y (lift (fn [x] (add x y)) x))",
                &["error: the fn has no parameter named y"],
            ),
        ],
    );
}
