use rspigot_blocks::Face;
use rspigot_domain::BlockPos;

use super::{UPDATE_ORDER, step};

pub(crate) const DEFAULT_MAX_CHAINED: i64 = 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Job {
    Neighbor { target: BlockPos, source: BlockPos },
    Shape { target: BlockPos, direction: Face },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shape {
    Direction {
        target: BlockPos,
        direction: Face,
    },
    One {
        target: BlockPos,
        source: BlockPos,
    },
    Around {
        source: BlockPos,
        skip: Option<Face>,
        next: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Update {
    shape: Shape,
    pub(crate) quiet: bool,
    pub(crate) unsent: bool,
}

impl Update {
    pub(crate) fn one(target: BlockPos, source: BlockPos, quiet: bool, unsent: bool) -> Self {
        Self {
            shape: Shape::One { target, source },
            quiet,
            unsent,
        }
    }

    pub(crate) fn shape(target: BlockPos, direction: Face, quiet: bool, unsent: bool) -> Self {
        Self {
            shape: Shape::Direction { target, direction },
            quiet,
            unsent,
        }
    }

    pub(crate) fn around(source: BlockPos, skip: Option<Face>, quiet: bool, unsent: bool) -> Self {
        let next = usize::from(skip == Some(UPDATE_ORDER[0]));
        Self {
            shape: Shape::Around { source, skip, next },
            quiet,
            unsent,
        }
    }

    fn advance(&mut self) -> (Job, bool) {
        match &mut self.shape {
            Shape::Direction { target, direction } => (
                Job::Shape {
                    target: *target,
                    direction: *direction,
                },
                false,
            ),
            Shape::One { target, source } => (
                Job::Neighbor {
                    target: *target,
                    source: *source,
                },
                false,
            ),
            Shape::Around { source, skip, next } => {
                let target = step(*source, UPDATE_ORDER[*next]);
                *next += 1;
                if *next < UPDATE_ORDER.len() && Some(UPDATE_ORDER[*next]) == *skip {
                    *next += 1;
                }
                (
                    Job::Neighbor {
                        target,
                        source: *source,
                    },
                    *next < UPDATE_ORDER.len(),
                )
            }
        }
    }
}

#[derive(Debug)]
pub(crate) struct Chain {
    stack: Vec<Update>,
    added: Vec<Update>,
    count: i64,
    limit: i64,
}

impl Default for Chain {
    fn default() -> Self {
        Self {
            stack: Vec::new(),
            added: Vec::new(),
            count: 0,
            limit: DEFAULT_MAX_CHAINED,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Admission {
    pub(crate) running: bool,
    pub(crate) first_skipped: bool,
}

impl Chain {
    pub(crate) fn set_limit(&mut self, limit: i64) {
        self.limit = limit;
    }

    pub(crate) fn admit(&mut self, update: Update) -> Admission {
        let running = self.count > 0;
        let overflow = self.limit >= 0 && self.count >= self.limit;
        self.count += 1;
        if !overflow {
            if running {
                self.added.push(update);
            } else {
                self.stack.push(update);
            }
        }
        Admission {
            running,
            first_skipped: overflow && self.count - 1 == self.limit,
        }
    }

    pub(crate) fn next(&mut self) -> Option<(Job, bool, bool)> {
        while let Some(update) = self.added.pop() {
            self.stack.push(update);
        }
        let top = self.stack.last_mut()?;
        let (job, more) = top.advance();
        let (quiet, unsent) = (top.quiet, top.unsent);
        if !more {
            self.stack.pop();
        }
        Some((job, quiet, unsent))
    }

    pub(crate) fn reset(&mut self) {
        self.stack.clear();
        self.added.clear();
        self.count = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGIN: BlockPos = BlockPos::new(0, 64, 0);

    fn around(source: BlockPos, skip: Option<Face>) -> Update {
        Update::around(source, skip, false, false)
    }

    fn drain(
        chain: &mut Chain,
        mut on_update: impl FnMut(&mut Chain, BlockPos, BlockPos),
    ) -> Vec<BlockPos> {
        let mut seen = Vec::new();
        while let Some((job, _, _)) = chain.next() {
            let (target, source) = match job {
                Job::Neighbor { target, source } => (target, source),
                Job::Shape { target, .. } => (target, target),
            };
            seen.push(target);
            on_update(chain, target, source);
        }
        chain.reset();
        seen
    }

    #[test]
    fn a_multi_update_visits_the_six_neighbours_in_the_vanilla_order() {
        let mut chain = Chain::default();
        assert!(!chain.admit(around(ORIGIN, None)).running);
        let seen = drain(&mut chain, |_, _, _| {});
        let expected: Vec<BlockPos> = UPDATE_ORDER
            .iter()
            .map(|face| step(ORIGIN, *face))
            .collect();
        assert_eq!(seen, expected);
    }

    #[test]
    fn the_skipped_face_is_left_out_wherever_it_falls() {
        for skip in UPDATE_ORDER {
            let mut chain = Chain::default();
            chain.admit(around(ORIGIN, Some(skip)));
            let seen = drain(&mut chain, |_, _, _| {});
            let expected: Vec<BlockPos> = UPDATE_ORDER
                .iter()
                .filter(|face| **face != skip)
                .map(|face| step(ORIGIN, *face))
                .collect();
            assert_eq!(seen, expected, "{skip:?}");
        }
    }

    #[test]
    fn updates_added_while_running_run_before_the_next_sibling_in_the_order_added() {
        let far = BlockPos::new(100, 64, 0);
        let mut chain = Chain::default();
        chain.admit(around(ORIGIN, None));
        let mut fired = false;
        let seen = drain(&mut chain, |chain, target, _| {
            if target == step(ORIGIN, Face::West) && !fired {
                fired = true;
                assert!(chain.admit(Update::one(far, ORIGIN, false, false)).running);
                assert!(chain.admit(around(far, Some(Face::Up))).running);
            }
        });
        let mut expected = vec![step(ORIGIN, Face::West), far];
        expected.extend(
            UPDATE_ORDER
                .iter()
                .filter(|face| **face != Face::Up)
                .map(|face| step(far, *face)),
        );
        expected.extend(UPDATE_ORDER[1..].iter().map(|face| step(ORIGIN, *face)));
        assert_eq!(seen, expected);
    }

    #[test]
    fn a_chain_of_a_hundred_thousand_updates_runs_without_recursing() {
        let mut chain = Chain::default();
        chain.admit(Update::one(ORIGIN, ORIGIN, false, false));
        let mut ran = 0;
        let seen = drain(&mut chain, |chain, target, _| {
            ran += 1;
            if ran < 100_000 {
                chain.admit(Update::one(target.offset(1, 0, 0), target, false, false));
            }
        });
        assert_eq!(seen.len(), 100_000);
    }

    #[test]
    fn the_limit_skips_the_updates_past_it_and_reports_the_first_one_once() {
        let mut chain = Chain::default();
        chain.set_limit(3);
        let mut first = 0;
        let mut ran = 0;
        let started = chain.admit(Update::one(ORIGIN, ORIGIN, false, false));
        assert!(!started.running && !started.first_skipped);
        drain(&mut chain, |chain, target, _| {
            ran += 1;
            for _ in 0..4 {
                if chain
                    .admit(Update::one(target.offset(1, 0, 0), target, false, false))
                    .first_skipped
                {
                    first += 1;
                }
            }
        });
        assert_eq!(ran, 3);
        assert_eq!(first, 1);
    }

    #[test]
    fn a_limit_of_zero_runs_nothing_and_a_negative_limit_is_unbounded() {
        let mut chain = Chain::default();
        chain.set_limit(0);
        chain.admit(Update::one(ORIGIN, ORIGIN, false, false));
        assert!(drain(&mut chain, |_, _, _| {}).is_empty());
        chain.set_limit(-1);
        let mut ran = 0;
        chain.admit(Update::one(ORIGIN, ORIGIN, false, false));
        drain(&mut chain, |chain, target, _| {
            ran += 1;
            if ran < 50 {
                chain.admit(Update::one(target, target, false, false));
            }
        });
        assert_eq!(ran, 50);
    }

    #[test]
    fn the_flags_of_the_moment_travel_with_the_update() {
        let mut chain = Chain::default();
        chain.admit(Update::one(ORIGIN, ORIGIN, true, false));
        assert_eq!(
            chain.next(),
            Some((
                Job::Neighbor {
                    target: ORIGIN,
                    source: ORIGIN
                },
                true,
                false
            ))
        );
    }

    #[test]
    fn shape_updates_queue_with_the_neighbour_updates_in_the_order_added() {
        let mut chain = Chain::default();
        chain.admit(Update::one(ORIGIN, ORIGIN, false, false));
        let first = chain.next();
        assert!(matches!(first, Some((Job::Neighbor { .. }, _, _))));
        let shaped = BlockPos::new(1, 64, 0);
        chain.admit(Update::shape(shaped, Face::West, false, false));
        chain.admit(Update::one(ORIGIN, ORIGIN, false, false));
        assert_eq!(
            chain.next().map(|(job, _, _)| job),
            Some(Job::Shape {
                target: shaped,
                direction: Face::West
            })
        );
        assert!(matches!(chain.next(), Some((Job::Neighbor { .. }, _, _))));
        assert!(chain.next().is_none());
    }
}
