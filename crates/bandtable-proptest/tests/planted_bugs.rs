//! The bench of planted bugs (plans/property-search.md, G.0): four properties, each with a bug of
//! one class, and a measurement of how many random cases the harness needs to find the bug and how
//! far it shrinks it.
//!
//! The tests that always run hold each planted bug to its description. The measurement is
//! `#[ignore]`d, because it is a table for the plan and checks nothing. Run it with
//! `cargo test -p bandtable-proptest --test planted_bugs -- --ignored --nocapture`.

#[cfg(test)]
mod tests {
    use core::fmt::Debug;
    use core::sync::atomic::{AtomicU32, Ordering};

    use bandtable_proptest::{Config, Property, Scored, Source, run};

    /// Seed offsets measured, each a run of [`CASES`] cases that no other offset shares.
    const SEEDS: u64 = 32;
    /// Cases per seed offset: one round of `cargo xtask soak`.
    const CASES: u32 = 4096;
    /// Cases of an ordinary run.
    const ORDINARY_CASES: u32 = 256;
    /// Seed offsets measured for the search: more than [`SEEDS`], because an ordinary run is cheap
    /// here and a rate near one needs many seeds to be seen.
    const SEARCH_SEEDS: u64 = 256;

    // The corner and the edge: one failing case each in a small grid. The corner is at the top of
    // both ranges. The edge is the shape of plans/archive/synth-polish.md, P.7: the top of one range and an
    // inner value of the other, which a draw that favors the ends of a range reaches less often.

    const COPIES: u64 = 7;
    const SPREADS: u64 = 1001;
    const CORNER: [u64; 2] = [COPIES - 1, SPREADS - 1];
    const EDGE: [u64; 2] = [1, SPREADS - 1];

    fn grid(source: &mut Source) -> [u64; 2] {
        [source.below(COPIES), source.below(SPREADS)]
    }

    // The threshold: a small ball inside a space of 256⁶ points, away from every edge, with a
    // distance that falls steadily toward it. It stands for plans/archive/synth-polish.md, P.6, and is rarer
    // and smoother than that failure, so that only a search that climbs a score finds it.

    const CENTER: [i64; 6] = [40, 200, 90, 130, 220, 60];
    const RADIUS: i64 = 28;
    /// The failing point that is least in the shrinker's order: the lowest first byte in the ball.
    const LEAST_IN_THE_BALL: [u64; 6] = [12, 200, 90, 130, 220, 60];

    fn threshold(source: &mut Source) -> [u8; 6] {
        core::array::from_fn(|_| source.u8())
    }

    fn distance_squared(point: [u8; 6]) -> i64 {
        point
            .iter()
            .zip(CENTER)
            .map(|(byte, center)| i64::from(*byte).saturating_sub(center).pow(2))
            .sum()
    }

    fn threshold_holds(point: [u8; 6]) -> bool {
        distance_squared(point) > RADIUS * RADIUS
    }

    /// The threshold property with a score for the search (G.4): the nearer the center, the higher.
    fn threshold_scored(point: [u8; 6]) -> Scored<bool> {
        Scored {
            score: -f64::from(i32::try_from(distance_squared(point)).unwrap()),
            verdict: threshold_holds(point),
        }
    }

    // The order: three given commands, in order, anywhere in a list (plans/archive/synth-polish.md, P.1).
    // A command is three draws, so no chunk of 8, 4, 2 or 1 draws is one command.

    /// A kind, a key and an amount. The amount never matters to the bug.
    type Command = (u64, u64, u64);

    const KINDS: u64 = 6;
    const KEYS: u64 = 16;
    const AMOUNTS: u64 = 100;
    const MAX_COMMANDS: usize = 30;
    /// The kind and key of the three commands that fail together.
    const TRIGGER: [(u64, u64); 3] = [(1, 3), (4, 3), (2, 3)];
    /// The list's length, then the three commands with an amount of zero.
    const LEAST_ORDER: [u64; 10] = [3, 1, 3, 0, 4, 3, 0, 2, 3, 0];

    fn commands(source: &mut Source) -> Vec<Command> {
        source.vec_of(0, MAX_COMMANDS, |inner| {
            (inner.below(KINDS), inner.below(KEYS), inner.below(AMOUNTS))
        })
    }

    fn order_holds(commands: &[Command]) -> bool {
        let mut matched = 0;
        for &(kind, key, _) in commands {
            if TRIGGER.get(matched) == Some(&(kind, key)) {
                matched = matched.saturating_add(1);
            }
        }
        matched < TRIGGER.len()
    }

    /// Whether replaying `least` draws exactly those values and gives a case that fails.
    fn is_a_failing_case<T>(least: &[u64], generator: impl Fn(&mut Source) -> T, holds: impl Fn(&T) -> bool) -> bool {
        let mut source = Source::replay(least.to_vec());
        let case = generator(&mut source);
        !holds(&case) && source.trace() == least
    }

    #[test]
    fn the_least_sequence_of_each_bug_is_a_failing_case_of_its_generator() {
        assert!(is_a_failing_case(&CORNER, grid, |case| *case != CORNER));
        assert!(is_a_failing_case(&EDGE, grid, |case| *case != EDGE));
        assert!(is_a_failing_case(&LEAST_IN_THE_BALL, threshold, |point| threshold_holds(
            *point
        )));
        assert!(is_a_failing_case(&LEAST_ORDER, commands, |list| order_holds(list)));
    }

    /// `ways[d]` is the number of points of some dimensions at squared distance `d` from the center;
    /// the result is the same for one dimension more.
    fn with_one_more_dimension(ways: &[u64]) -> Vec<u64> {
        let mut next = vec![0_u64; ways.len()];
        for offset in -RADIUS..=RADIUS {
            let square = usize::try_from(offset.pow(2)).unwrap();
            for (total, count) in next.iter_mut().enumerate().skip(square) {
                *count = count.saturating_add(ways[total.saturating_sub(square)]);
            }
        }
        next
    }

    /// The points of the ball, counted exactly: the ways to write each squared distance as a sum of
    /// six squares of offsets. The ball touches no edge of the space, so every offset is a point.
    fn points_in_the_ball() -> u64 {
        let limit = usize::try_from(RADIUS * RADIUS).unwrap();
        let mut ways = vec![0_u64; limit.saturating_add(1)];
        ways[0] = 1;
        for _ in CENTER {
            ways = with_one_more_dimension(&ways);
        }
        ways.iter().sum()
    }

    #[test]
    fn the_threshold_bug_is_one_case_in_112_755() {
        assert!(CENTER.iter().all(|center| (RADIUS..=255 - RADIUS).contains(center)));
        let ball = points_in_the_ball();
        assert_eq!(ball, 2_496_333_325);
        assert_eq!(256_u64.pow(6).div_euclid(ball), 112_755);
        let mut below = LEAST_IN_THE_BALL.map(|byte| u8::try_from(byte).unwrap());
        below[0] = below[0].saturating_sub(1);
        assert!(threshold_holds(below));
    }

    #[test]
    fn the_order_bug_needs_its_three_commands_in_order() {
        let [first, second, third] = TRIGGER.map(|(kind, key)| (kind, key, 0));
        let other = (0, 0, 0);
        assert!(!order_holds(&[other, first, other, other, second, third, other]));
        assert!(order_holds(&[first, third, second]));
        assert!(order_holds(&[first, second]));
        assert!(order_holds(&[]));
    }

    /// How many evaluations a run needed, from the origin of its failure (`random case N` or
    /// `search evaluation N`, counted from zero over both).
    fn cases_to_failure(origin: &str) -> u32 {
        let number = origin
            .strip_prefix("random case ")
            .or_else(|| origin.strip_prefix("search evaluation "))
            .unwrap();
        number.parse::<u32>().unwrap().saturating_add(1)
    }

    #[test]
    fn the_measurement_reads_the_case_number_of_a_failure() {
        let failure = run(&Config::in_memory(1), "always_fails", grid, |_| false).unwrap_err();
        assert_eq!(cases_to_failure(&failure.origin), 1);
        assert_eq!(cases_to_failure("search evaluation 300"), 301);
    }

    /// The target of G.4: 256 random cases and 256 of search find the threshold bug at every seed,
    /// where 4096 random cases find it at none.
    #[test]
    fn the_search_finds_the_threshold_bug_within_512_evaluations_at_every_seed() {
        for seed in 0..SEEDS {
            let config = Config {
                seed_offset: seed.saturating_mul(u64::from(CASES)),
                ..Config::in_memory(ORDINARY_CASES)
            };
            let failure = run(&config, "planted_threshold", threshold, |point| threshold_scored(*point));
            let origin = failure.err().map_or_else(|| "not found".to_owned(), |failure| failure.origin);
            assert!(origin.starts_with("search evaluation"), "seed {seed}: {origin}");
        }
    }

    /// The middle value, and the upper of the two middle values of an even count.
    fn median<N: Copy + Ord>(values: &mut [N]) -> Option<N> {
        values.sort_unstable();
        values.get(values.len().div_euclid(2)).copied()
    }

    /// One row of the bench table: over [`SEEDS`] seed offsets, how often the bug is found, how
    /// often the shrinker reaches `least`, the failing sequence that is least in its order, and how
    /// many replays it spends.
    ///
    /// The cases run on one thread, so that the evaluations can be counted: every case up to the
    /// failure, then the shrinker's replays, then one more for the report.
    fn measure<T: Debug, R: Property>(
        name: &str,
        least: &[u64],
        generator: impl Fn(&mut Source) -> T + Sync,
        property: impl Fn(&T) -> R + Sync,
    ) -> String {
        let evaluations = AtomicU32::new(0);
        let counted = |case: &T| {
            evaluations.fetch_add(1, Ordering::Relaxed);
            property(case)
        };
        let mut found = Vec::new();
        let mut draws = Vec::new();
        let mut replays = Vec::new();
        let mut reached = 0_u32;
        for seed in 0..SEEDS {
            let config = Config {
                seed_offset: seed.saturating_mul(u64::from(CASES)),
                ..Config::in_memory(CASES)
            };
            evaluations.store(0, Ordering::Relaxed);
            let Err(failure) = run(&config, name, &generator, counted) else {
                continue;
            };
            let cases = cases_to_failure(&failure.origin);
            found.push(cases);
            draws.push(failure.choices.len());
            replays.push(evaluations.load(Ordering::Relaxed).saturating_sub(cases.saturating_add(1)));
            reached = reached.saturating_add(u32::from(failure.choices == least));
        }
        let ordinary = found.iter().filter(|cases| **cases <= ORDINARY_CASES).count();
        let most = draws.iter().max().copied();
        format!(
            "| {name} | {ordinary} | {} | {:?} | {reached} | {:?} | {most:?} | {:?} |",
            found.len(),
            median(&mut found),
            median(&mut draws),
            median(&mut replays),
        )
    }

    /// One row for a property with a score, in an ordinary run (256 random cases and 256 of
    /// search): over [`SEARCH_SEEDS`] seed offsets, how often the bug is found, and the median
    /// number of evaluations to the failure.
    fn searched<T: Debug, R: Property>(
        name: &str,
        generator: impl Fn(&mut Source) -> T + Sync,
        property: impl Fn(&T) -> R + Sync,
    ) -> String {
        let mut found: Vec<u32> = (0..SEARCH_SEEDS)
            .filter_map(|seed| {
                let config = Config {
                    seed_offset: seed.saturating_mul(u64::from(CASES)),
                    ..Config::in_memory(ORDINARY_CASES)
                };
                run(&config, name, &generator, &property)
                    .err()
                    .map(|failure| cases_to_failure(&failure.origin))
            })
            .collect();
        format!(
            "| {name}, ordinary run | {} of {SEARCH_SEEDS} in {} evaluations | median {:?} |",
            found.len(),
            ORDINARY_CASES.saturating_mul(2),
            median(&mut found)
        )
    }

    #[test]
    #[ignore = "a measurement for plans/property-search.md, not a check; run with --ignored --nocapture"]
    #[expect(clippy::print_stdout, reason = "the bench prints its table")]
    fn bench() {
        println!(
            "| bug | seeds of {SEEDS} found in {ORDINARY_CASES} | in {CASES} | median cases | shrunk to the least sequence | \
             median draws | most | median replays |"
        );
        println!("{}", measure("planted_corner", &CORNER, grid, |case| *case != CORNER));
        println!("{}", measure("planted_edge", &EDGE, grid, |case| *case != EDGE));
        println!(
            "{}",
            measure("planted_threshold", &LEAST_IN_THE_BALL, threshold, |point| threshold_holds(
                *point
            ))
        );
        println!(
            "{}",
            measure("planted_threshold_scored", &LEAST_IN_THE_BALL, threshold, |point| {
                threshold_scored(*point)
            })
        );
        println!(
            "{}",
            searched("planted_threshold_scored", threshold, |point| threshold_scored(*point))
        );
        println!(
            "{}",
            measure("planted_order", &LEAST_ORDER, commands, |list: &Vec<Command>| order_holds(
                list
            ))
        );
    }
}
