//! What docfit decides with no I/O: each command as data (`Request`, and
//! its `Answer`), and of a measure the baseline (`.docfit/baseline.json`)
//! holds, the most it may be and where the ratchet moves the hold, which
//! only tightens. Flux checks every function, none trusted or ignored.

// Flux's refinements of the standard library. Both are empty outside Flux.
extern crate flux_alloc;
extern crate flux_core;

mod command;

pub use command::{Answer, Request};

/// The most a measure may be: its `budget`, or what the baseline holds it
/// at (`held`, 0 for none) when that is more.
#[flux_rs::sig(fn(budget: usize, held: usize) -> usize{v: budget <= v && held <= v && (v == budget || v == held)})]
pub fn limit(budget: usize, held: usize) -> usize {
    if held > budget { held } else { budget }
}

/// Where the ratchet moves a hold: to the measure `now` when it shrank,
/// otherwise where it was; never past either.
#[flux_rs::sig(fn(held: usize, now: usize) -> usize{v: v <= held && v <= now && (v == held || v == now)})]
pub fn tighten(held: usize, now: usize) -> usize {
    if now < held { now } else { held }
}

/// What the baseline keeps of a measure at `at`: held while over its
/// `budget`, dropped once back within it.
#[flux_rs::sig(fn(at: usize, budget: usize) -> Option<usize{v: budget < v && v == at}>)]
pub fn kept(at: usize, budget: usize) -> Option<usize> {
    if at > budget { Some(at) } else { None }
}

#[cfg(test)]
mod tests {
    use super::{kept, limit, tighten};

    #[test]
    fn the_limit_is_the_budget_or_the_hold_past_it() {
        assert_eq!(limit(10, 0), 10);
        assert_eq!(limit(10, 10), 10);
        assert_eq!(limit(10, 11), 11);
    }

    #[test]
    fn a_hold_only_tightens() {
        assert_eq!(tighten(10, 9), 9);
        assert_eq!(tighten(10, 10), 10);
        assert_eq!(tighten(10, 11), 10);
    }

    #[test]
    fn a_measure_is_kept_only_past_its_budget() {
        assert_eq!(kept(11, 10), Some(11));
        assert_eq!(kept(10, 10), None);
        assert_eq!(kept(0, 0), None);
    }
}
