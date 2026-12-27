//! Steps 4 and 5: `tick`, and FizzBuzz, first with sentinels and then with
//! strings. The timer keeps ticking while `out` is redefined under it, and
//! through both demos, and nothing restarts.

mod common;

use common::{TICK, Ticks, listing, ticking, with_manual_clock};
use portia_repl::Repl;

/// The brief's sentinel demo, with ticks between its commands. Each
/// redefinition of `out` shows at once, since the switch steps when it
/// moves, and every tick after it prints exactly one line for `out`. Since
/// step 5, `watch` prints what it is handed, so the sentinels print raw;
/// in step 4 they printed as Fizz, Buzz and FizzBuzz.
fn sentinel_demo(seed: Option<u64>) -> (Repl, Ticks) {
    let (mut repl, ticks) = with_manual_clock();
    repl.set_shuffle_seed(seed);
    ticking(
        &mut repl,
        &ticks,
        &[
            ("(tick t-in 1000)", &[]),
            ("(def t (hold t-in 0))", &[]),
            ("(def out t)", &[]),
            ("(watch out)", &["out = 0"]),
            (TICK, &["out = 1"]),
            (TICK, &["out = 2"]),
            ("(def m3 (lift (fn [t] (mod t 3)) t))", &[]),
            ("(def fizz (lift (fn [m3] (eq m3 0)) m3))", &[]),
            (TICK, &["out = 3"]),
            (
                "(def out (lift (fn [fizz t] (if fizz -1 t)) fizz t))",
                &["out = -1"],
            ),
            (TICK, &["out = 4"]),
            (TICK, &["out = 5"]),
            ("(def m5 (lift (fn [t] (mod t 5)) t))", &[]),
            ("(def buzz (lift (fn [m5] (eq m5 0)) m5))", &[]),
            (
                "(def fb (lift (fn [fizz buzz] (and fizz buzz)) fizz buzz))",
                &[],
            ),
            ("(def o1 (lift (fn [buzz t] (if buzz -2 t)) buzz t))", &[]),
            (
                "(def o2 (lift (fn [fizz o1] (if fizz -1 o1)) fizz o1))",
                &[],
            ),
            (TICK, &["out = -1"]),
            (TICK, &["out = 7"]),
            (TICK, &["out = 8"]),
            (TICK, &["out = -1"]),
            // `out` doesn't read the new bindings yet.
            (TICK, &["out = 10"]),
            (
                "(def out (lift (fn [fb o2] (if fb -3 o2)) fb o2))",
                &["out = -2"],
            ),
            (TICK, &["out = 11"]),
            (TICK, &["out = -1"]),
            (TICK, &["out = 13"]),
            (TICK, &["out = 14"]),
            (TICK, &["out = -3"]),
            (TICK, &["out = 16"]),
        ],
    );
    assert_eq!(
        listing(&mut repl),
        [
            "t-in : Stream Int = (tick 1000)",
            "t : Cell Int = (hold t-in 0)",
            "out : Cell Int = (lift (fn [fb o2] (if fb -3 o2)) fb o2)",
            "m3 : Cell Int = (lift (fn [t] (mod t 3)) t)",
            "fizz : Cell Bool = (lift (fn [m3] (eq m3 0)) m3)",
            "m5 : Cell Int = (lift (fn [t] (mod t 5)) t)",
            "buzz : Cell Bool = (lift (fn [m5] (eq m5 0)) m5)",
            "fb : Cell Bool = (lift (fn [fizz buzz] (and fizz buzz)) fizz buzz)",
            "o1 : Cell Int = (lift (fn [buzz t] (if buzz -2 t)) buzz t)",
            "o2 : Cell Int = (lift (fn [fizz o1] (if fizz -1 o1)) fizz o1)",
        ]
    );
    (repl, ticks)
}

#[test]
fn the_sentinel_demo_redefines_out_under_a_running_timer() {
    let (_, ticks) = sentinel_demo(None);
    assert_eq!(ticks.timers(), 1, "the timer was never restarted");
}

/// The brief's string demo, on from the sentinel demo under the same
/// timer. `out` can't become a `Str`, so the labels are a binding of their
/// own, watched beside it.
#[test]
fn the_string_demo_labels_beside_the_raw_sentinels() {
    let (mut repl, ticks) = sentinel_demo(None);
    ticking(
        &mut repl,
        &ticks,
        &[
            (
                "(def out (lift (fn [t] (str t)) t))",
                &["error: out is Cell Int, and (lift (fn [t] (str t)) t) is Cell Str"],
            ),
            ("(def n (lift (fn [t] (str t)) t))", &[]),
            (
                "(def s1 (lift (fn [buzz n] (if buzz \"Buzz\" n)) buzz n))",
                &[],
            ),
            (
                "(def s2 (lift (fn [fizz s1] (if fizz \"Fizz\" s1)) fizz s1))",
                &[],
            ),
            (
                "(def label (lift (fn [fb s2] (if fb \"FizzBuzz\" s2)) fb s2))",
                &[],
            ),
            ("(watch label)", &["label = 16"]),
            (TICK, &["out = 17", "label = 17"]),
            (TICK, &["out = -1", "label = Fizz"]),
            (TICK, &["out = 19", "label = 19"]),
            (TICK, &["out = -2", "label = Buzz"]),
            (TICK, &["out = -1", "label = Fizz"]),
            (TICK, &["out = 22", "label = 22"]),
            (TICK, &["out = 23", "label = 23"]),
            (TICK, &["out = -1", "label = Fizz"]),
            (TICK, &["out = -2", "label = Buzz"]),
            (TICK, &["out = 26", "label = 26"]),
            (TICK, &["out = -1", "label = Fizz"]),
            (TICK, &["out = 28", "label = 28"]),
            (TICK, &["out = 29", "label = 29"]),
            (TICK, &["out = -3", "label = FizzBuzz"]),
        ],
    );
    assert_eq!(
        listing(&mut repl)[10..],
        [
            "n : Cell Str = (lift (fn [t] (str t)) t)",
            "s1 : Cell Str = (lift (fn [buzz n] (if buzz \"Buzz\" n)) buzz n)",
            "s2 : Cell Str = (lift (fn [fizz s1] (if fizz \"Fizz\" s1)) fizz s1)",
            "label : Cell Str = (lift (fn [fb s2] (if fb \"FizzBuzz\" s2)) fb s2)",
        ]
    );
    assert_eq!(ticks.timers(), 1, "the timer was never restarted");
}

#[test]
fn the_sentinel_demo_prints_the_same_in_every_evaluation_order() {
    for seed in 1..=16 {
        sentinel_demo(Some(seed));
    }
}

#[test]
fn a_tick_is_a_stream_only_its_timer_sends_to() {
    let (mut repl, ticks) = with_manual_clock();
    ticking(
        &mut repl,
        &ticks,
        &[
            ("(tick t 10)", &[]),
            ("(tick u 0)", &["error: 0 is not a period in milliseconds"]),
            (
                "(tick u soon)",
                &["error: soon is not a period in milliseconds"],
            ),
            ("(tick t 10)", &["error: t is already bound"]),
            (
                "(send t 5)",
                &["error: t is a tick, and only its timer sends to it"],
            ),
            (
                "(def t 5)",
                &["error: t is an input, and an input cannot be redefined"],
            ),
            ("(tick u 20)", &[]),
            ("(watch t)", &[]),
            ("(def m (hold t 0))", &[]),
            ("(def n (hold u 0))", &[]),
            ("(def sum (lift (fn [m n] (add m n)) m n))", &[]),
            ("(watch sum)", &["sum = 0"]),
            // Each timer's send is a transaction of its own.
            (TICK, &["t = 1", "sum = 1", "sum = 2"]),
            (TICK, &["t = 2", "sum = 3", "sum = 4"]),
        ],
    );
    assert_eq!(ticks.timers(), 2);
}

/// Only the binding in the namespace holds a tick's input: nothing anchors
/// the token its timer sends to. So a collection before anything watches
/// it must leave the input live, or the next tick is a send to a collected
/// input, which panics a debug build.
#[test]
fn a_tick_keeps_ticking_after_a_collection() {
    let (mut repl, ticks) = with_manual_clock();
    ticking(&mut repl, &ticks, &[("(tick t 1000)", &[])]);
    repl.live_nodes();
    ticking(
        &mut repl,
        &ticks,
        &[(TICK, &[]), ("(watch t)", &[]), (TICK, &["t = 2"])],
    );
}

/// The demo as it's shown, nested: FizzBuzz fed by hand, then handed to
/// the timer, then splash on multiples of 7 as one new binding and one
/// redefinition, under the running timer.
#[test]
fn the_nested_demo_grows_splash_in_one_line() {
    let (mut repl, ticks) = with_manual_clock();
    ticking(
        &mut repl,
        &ticks,
        &[
            ("(input in Int)", &[]),
            ("(tick t 1000)", &[]),
            ("(def x (hold in 1))", &[]),
            (
                "(def fizz (lift (fn [x] (if (eq (mod x 3) 0) \"Fizz\" \"\")) x))",
                &[],
            ),
            (
                "(def buzz (lift (fn [x] (if (eq (mod x 5) 0) \"Buzz\" \"\")) x))",
                &[],
            ),
            (
                "(def words (lift (fn [fizz buzz] (cat fizz buzz)) fizz buzz))",
                &[],
            ),
            (
                "(def out (lift (fn [words x] (if (eq words \"\") (str x) words)) words x))",
                &[],
            ),
            ("(watch out)", &["out = 1"]),
            ("(send in 3)", &["out = Fizz"]),
            ("(send in 10)", &["out = Buzz"]),
            ("(send in 30)", &["out = FizzBuzz"]),
            // The timer has been counting all along, but nothing held the
            // count, so the hold starts at its own initial value.
            (TICK, &[]),
            (TICK, &[]),
            (TICK, &[]),
            ("(def x (hold t 0))", &["out = FizzBuzz"]),
            (TICK, &["out = 4"]),
            (TICK, &["out = Buzz"]),
            (TICK, &["out = Fizz"]),
            (TICK, &["out = 7"]),
            (
                "(def splash (lift (fn [x] (if (eq (mod x 7) 0) \"Splash\" \"\")) x))",
                &[],
            ),
            (
                "(def words (lift (fn [fizz buzz splash] (cat (cat fizz buzz) splash)) fizz buzz splash))",
                &["out = Splash"],
            ),
            (TICK, &["out = 8"]),
            (TICK, &["out = Fizz"]),
            (TICK, &["out = Buzz"]),
            (TICK, &["out = 11"]),
            (TICK, &["out = Fizz"]),
            (TICK, &["out = 13"]),
            (TICK, &["out = Splash"]),
            (TICK, &["out = FizzBuzz"]),
            (TICK, &["out = 16"]),
            (TICK, &["out = 17"]),
            (TICK, &["out = Fizz"]),
            (TICK, &["out = 19"]),
            (TICK, &["out = Buzz"]),
            (TICK, &["out = FizzSplash"]),
        ],
    );
    assert_eq!(ticks.timers(), 1, "the timer was never restarted");
}

#[test]
fn an_unwatched_binding_prints_nothing_under_a_running_timer() {
    let (mut repl, ticks) = with_manual_clock();
    ticking(
        &mut repl,
        &ticks,
        &[
            ("(tick t-in 1000)", &[]),
            ("(def t (hold t-in 0))", &[]),
            ("(def u (lift (fn [t] (mul t 2)) t))", &[]),
            ("(watch t)", &["t = 0"]),
            ("(watch u)", &["u = 0"]),
            (TICK, &["t = 1", "u = 2"]),
            ("(unwatch u)", &[]),
            (TICK, &["t = 2"]),
            ("(unwatch t)", &[]),
            (TICK, &[]),
            ("(watch u)", &["u = 6"]),
            (TICK, &["u = 8"]),
        ],
    );
    assert_eq!(ticks.timers(), 1);
}
