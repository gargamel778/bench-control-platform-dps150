//! A sequence of a supply: a list of steps or a sweep of the voltage or the current, which the
//! supply's worker (`worker.rs`) runs on its thread. Each step writes the current and the voltage
//! setpoints, never the output. Pure: the program, its limits and the run's clock are values here;
//! the worker passes the time in, so that the tests run a sequence on a made-up clock.

use std::time::{Duration, Instant};

use super::Limits;

/// The most steps a list holds.
pub const MAX_STEPS: usize = 50;
/// The most cycles of a list.
pub const MAX_CYCLES: u32 = 9999;
/// The shortest dwell of a step, in seconds.
pub const MIN_DWELL_S: f64 = 0.1;
/// The longest dwell of a step, in seconds: a day.
pub const MAX_DWELL_S: f64 = 86_400.0;
/// The most steps a sweep makes.
pub const MAX_SWEEP_STEPS: usize = 100_000;

/// One step: the setpoints it writes and how long they hold before the next step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Step {
    pub voltage: f64,
    pub current: f64,
    pub dwell_s: f64,
}

impl Step {
    /// The voltage and the current kept in 0 to the limits; a value that is not finite is 0.
    pub fn setpoints(&self, limits: Limits) -> (f64, f64) {
        (
            kept(self.voltage, limits.voltage),
            kept(self.current, limits.current),
        )
    }

    /// How long the step holds: its dwell kept in `MIN_DWELL_S` to `MAX_DWELL_S`.
    pub fn dwell(&self) -> Duration {
        Duration::from_secs_f64(dwell_kept(self.dwell_s))
    }
}

/// `value` in 0 to `max`; 0 for a value that is not finite or a `max` below 0. A zero is `+0.0`.
fn kept(value: f64, max: f64) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    let kept = value.min(max).max(0.0);
    if kept == 0.0 { 0.0 } else { kept }
}

/// `dwell_s` in `MIN_DWELL_S` to `MAX_DWELL_S`; the shortest for one that is not finite.
pub fn dwell_kept(dwell_s: f64) -> f64 {
    if dwell_s.is_finite() {
        dwell_s.clamp(MIN_DWELL_S, MAX_DWELL_S)
    } else {
        MIN_DWELL_S
    }
}

/// A list of steps, run from step `first` to step `last` (counted from 1), `cycles` times.
#[derive(Debug, Clone, PartialEq)]
pub struct List {
    pub steps: Vec<Step>,
    pub cycles: u32,
    pub first: usize,
    pub last: usize,
    /// Each step holds until Next instead of its dwell.
    pub manual: bool,
}

/// The setpoint a sweep steps; the other one stays at the sweep's fixed value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Swept {
    Voltage,
    Current,
}

/// A sweep from `start` to `stop` by `step`, each step held for `dwell_s`; once.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sweep {
    pub swept: Swept,
    /// The setpoint that stays: the current of a voltage sweep, the voltage of a current sweep.
    pub fixed: f64,
    pub start: f64,
    pub stop: f64,
    /// The amount between two steps, above 0; the direction comes from `start` and `stop`.
    pub step: f64,
    pub dwell_s: f64,
}

impl Sweep {
    /// The number of steps: `start`, a step further each time, and `stop` as the last, which
    /// may be closer to the one before it than `step`. One for a sweep that does not move.
    pub fn steps(&self) -> usize {
        let span = (self.stop - self.start).abs();
        if !(span > 0.0 && self.step > 0.0) {
            return 1;
        }
        // The small amount keeps 0 to 10 by 2 at six steps despite the float division.
        let moves = (span / self.step - 1e-9).ceil();
        if moves >= MAX_SWEEP_STEPS as f64 {
            MAX_SWEEP_STEPS + 1
        } else {
            moves as usize + 1
        }
    }

    /// The swept value of step `index` (from 0); `stop` from the last step on.
    pub fn value(&self, index: usize) -> f64 {
        if index + 1 >= self.steps() {
            return self.stop;
        }
        let direction = if self.stop >= self.start { 1.0 } else { -1.0 };
        self.start + direction * index as f64 * self.step
    }
}

/// What a sequence runs.
#[derive(Debug, Clone, PartialEq)]
pub enum Program {
    List(List),
    Sweep(Sweep),
}

impl Program {
    /// The steps of one cycle: those from `first` to `last` of a list, every step of a sweep.
    pub fn len(&self) -> usize {
        match self {
            Self::List(list) => list.last + 1 - list.first,
            Self::Sweep(sweep) => sweep.steps(),
        }
    }

    /// Step `index` of a cycle, from 0.
    pub fn step(&self, index: usize) -> Step {
        match self {
            Self::List(list) => list.steps[list.first - 1 + index],
            Self::Sweep(sweep) => {
                let value = sweep.value(index);
                let (voltage, current) = match sweep.swept {
                    Swept::Voltage => (value, sweep.fixed),
                    Swept::Current => (sweep.fixed, value),
                };
                Step {
                    voltage,
                    current,
                    dwell_s: sweep.dwell_s,
                }
            }
        }
    }

    /// The number of the step `index` of a cycle as the page counts it: its row of a list, from 1.
    pub fn number(&self, index: usize) -> usize {
        match self {
            Self::List(list) => list.first + index,
            Self::Sweep(_) => index + 1,
        }
    }

    pub fn cycles(&self) -> u32 {
        match self {
            Self::List(list) => list.cycles,
            Self::Sweep(_) => 1,
        }
    }

    pub fn manual(&self) -> bool {
        matches!(self, Self::List(list) if list.manual)
    }

    /// Why the program cannot run, for the person at the bench; `None` if it can.
    pub fn problem(&self) -> Option<String> {
        match self {
            Self::List(list) => {
                let count = list.steps.len();
                if count == 0 {
                    Some("the list has no step".to_string())
                } else if count > MAX_STEPS {
                    Some(format!("the list has {count} steps, at most {MAX_STEPS}"))
                } else if list.first < 1 || list.first > list.last || list.last > count {
                    let (first, last) = (list.first, list.last);
                    Some(format!(
                        "steps {first} to {last} are not steps of the list of {count}"
                    ))
                } else if list.cycles < 1 || list.cycles > MAX_CYCLES {
                    let cycles = list.cycles;
                    Some(format!("{cycles} cycles: from 1 to {MAX_CYCLES}"))
                } else {
                    None
                }
            }
            Self::Sweep(sweep) => {
                let values = [sweep.fixed, sweep.start, sweep.stop, sweep.step];
                if values.iter().any(|value| !value.is_finite()) {
                    Some("the sweep has a value that is no number".to_string())
                } else if sweep.step <= 0.0 && sweep.start != sweep.stop {
                    Some("the sweep's step is not above 0".to_string())
                } else if sweep.steps() > MAX_SWEEP_STEPS {
                    Some(format!(
                        "the sweep has more than {MAX_SWEEP_STEPS} steps: take a larger step"
                    ))
                } else {
                    None
                }
            }
        }
    }

    /// The program with every setpoint kept in 0 to `limits`, every dwell in `MIN_DWELL_S` to
    /// `MAX_DWELL_S` and the cycles in 1 to `MAX_CYCLES`.
    pub fn clamped(&self, limits: Limits) -> Program {
        match self {
            Self::List(list) => {
                let steps = list.steps.iter().map(|step| {
                    let (voltage, current) = step.setpoints(limits);
                    Step {
                        voltage,
                        current,
                        dwell_s: dwell_kept(step.dwell_s),
                    }
                });
                Self::List(List {
                    steps: steps.collect(),
                    cycles: list.cycles.clamp(1, MAX_CYCLES),
                    ..list.clone()
                })
            }
            Self::Sweep(sweep) => {
                let (swept_max, fixed_max) = match sweep.swept {
                    Swept::Voltage => (limits.voltage, limits.current),
                    Swept::Current => (limits.current, limits.voltage),
                };
                Self::Sweep(Sweep {
                    fixed: kept(sweep.fixed, fixed_max),
                    start: kept(sweep.start, swept_max),
                    stop: kept(sweep.stop, swept_max),
                    dwell_s: dwell_kept(sweep.dwell_s),
                    ..*sweep
                })
            }
        }
    }
}

/// Why a sequence ended.
#[derive(Debug, Clone, PartialEq)]
pub enum RunEnd {
    /// The last step of the last cycle held its dwell, or Next came on it in a manual run.
    Finished,
    /// Stop.
    Stopped,
    /// Disconnect or a new Connect.
    Disconnected,
    /// The connection ended with an error.
    ConnectionLost,
    /// The supply reported a protection trip: its labels.
    Tripped(String),
    /// A write switched the output off: the page's switch or "All outputs off".
    OutputSwitchedOff,
    /// The supply reported its output off after it reported it on during the run.
    OutputWentOff,
    /// A write of a step failed: what the supply holds and the error.
    Failed(String),
}

impl RunEnd {
    /// Why something else than Stop ended a sequence that did not finish; `None` for Finished
    /// and Stop.
    pub fn reason(&self) -> Option<String> {
        match self {
            Self::Finished | Self::Stopped => None,
            Self::Disconnected => Some("disconnected".to_string()),
            Self::ConnectionLost => Some("the connection ended".to_string()),
            Self::Tripped(trips) => Some(format!("protection trip {trips}")),
            Self::OutputSwitchedOff => Some("the output was switched off".to_string()),
            Self::OutputWentOff => Some("the supply reported its output off".to_string()),
            Self::Failed(error) => Some(error.clone()),
        }
    }

    /// The line of the Logs page.
    pub fn text(&self) -> String {
        match (self, self.reason()) {
            (Self::Finished, _) => "Sequence finished".to_string(),
            (_, Some(reason)) => format!("Sequence stopped: {reason}"),
            (_, None) => "Sequence stopped".to_string(),
        }
    }
}

/// Where a sequence stands.
#[derive(Debug, Clone, PartialEq)]
pub enum RunState {
    /// The step holds for its dwell.
    Running,
    /// Paused: what is left of the step's dwell waits for Resume.
    Paused,
    /// A manual run: the step holds until Next.
    Waiting,
    Ended(RunEnd),
}

impl RunState {
    /// Running, paused or waiting for Next: the run holds the voltage and current setpoints.
    pub fn is_active(&self) -> bool {
        !matches!(self, Self::Ended(_))
    }
}

/// What the worker reports of a sequence: at its start, at each step, at Pause and Resume and at
/// its end.
#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    pub state: RunState,
    /// The step that holds: its row of a list or its number in a sweep, from 1.
    pub step: usize,
    /// The first and the last step a cycle runs, as `step` counts them.
    pub first: usize,
    pub last: usize,
    /// The cycle, from 1.
    pub cycle: u32,
    pub cycles: u32,
    /// The setpoints the step wrote, after the limits kept them.
    pub voltage: f64,
    pub current: f64,
    /// What is left of the step's dwell; none while waiting for Next and after the end.
    pub left: Option<Duration>,
    /// A sweep: the setpoint it steps.
    pub swept: Option<Swept>,
}

/// What a run asks of the worker after a tick or a Next.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Advance {
    /// Write this step now.
    Step(Step),
    /// The last step of the last cycle is over.
    Done,
}

/// The clock of a step.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    /// The step holds until `due`.
    Running { due: Instant },
    /// `left` of the step's dwell waits for Resume.
    Paused { left: Duration },
    /// A manual run: the step holds until Next.
    Waiting,
}

/// A sequence on its way: the program, the step and cycle it is at and the clock of the step.
/// Each step holds for its dwell from the moment the run takes it: the time its writes take adds
/// nothing to the next step's due time, and a late worker does not catch up by a burst of steps.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    program: Program,
    /// The step of the cycle that holds, from 0.
    index: usize,
    /// From 1.
    cycle: u32,
    phase: Phase,
    /// What the step that holds wrote.
    written: (f64, f64),
}

impl Run {
    /// The run of `program` from its first step at `now`, and that step, which the caller writes.
    /// `program` has no `problem`.
    pub fn start(program: Program, now: Instant) -> (Self, Step) {
        let step = program.step(0);
        let phase = phase_of(&program, step, now);
        let run = Self {
            program,
            index: 0,
            cycle: 1,
            phase,
            written: (step.voltage, step.current),
        };
        (run, step)
    }

    /// When the next step is due; `None` while paused or waiting for Next.
    pub fn due(&self) -> Option<Instant> {
        match self.phase {
            Phase::Running { due } => Some(due),
            Phase::Paused { .. } | Phase::Waiting => None,
        }
    }

    /// The next step once the one that holds is due at `now`; `None` before, while paused and
    /// while waiting for Next.
    pub fn tick(&mut self, now: Instant) -> Option<Advance> {
        match self.phase {
            Phase::Running { due } if now >= due => Some(self.advance(now)),
            _ => None,
        }
    }

    /// Next of a manual run that waits: the next step; `None` for any other run.
    pub fn next(&mut self, now: Instant) -> Option<Advance> {
        (self.phase == Phase::Waiting).then(|| self.advance(now))
    }

    /// Pauses a running step; false for a run that is not running.
    pub fn pause(&mut self, now: Instant) -> bool {
        let Phase::Running { due } = self.phase else {
            return false;
        };
        self.phase = Phase::Paused {
            left: due.saturating_duration_since(now),
        };
        true
    }

    /// Resumes a paused step with what was left of its dwell; false for a run that is not
    /// paused.
    pub fn resume(&mut self, now: Instant) -> bool {
        let Phase::Paused { left } = self.phase else {
            return false;
        };
        self.phase = Phase::Running { due: now + left };
        true
    }

    /// Notes the setpoints the step that holds wrote.
    pub fn wrote(&mut self, voltage: f64, current: f64) {
        self.written = (voltage, current);
    }

    /// The run at `now`; ended with `end`.
    pub fn progress(&self, now: Instant, end: Option<RunEnd>) -> Progress {
        let (state, left) = match (end, self.phase) {
            (Some(end), _) => (RunState::Ended(end), None),
            (None, Phase::Running { due }) => {
                (RunState::Running, Some(due.saturating_duration_since(now)))
            }
            (None, Phase::Paused { left }) => (RunState::Paused, Some(left)),
            (None, Phase::Waiting) => (RunState::Waiting, None),
        };
        let program = &self.program;
        let swept = match program {
            Program::List(_) => None,
            Program::Sweep(sweep) => Some(sweep.swept),
        };
        Progress {
            state,
            step: program.number(self.index),
            first: program.number(0),
            last: program.number(program.len() - 1),
            cycle: self.cycle,
            cycles: program.cycles(),
            voltage: self.written.0,
            current: self.written.1,
            left,
            swept,
        }
    }

    /// The step after the one that holds, from `now`; `Done` after the last of the last cycle,
    /// which leaves the run where it was.
    fn advance(&mut self, now: Instant) -> Advance {
        let (mut index, mut cycle) = (self.index + 1, self.cycle);
        if index == self.program.len() {
            index = 0;
            cycle += 1;
        }
        if cycle > self.program.cycles() {
            return Advance::Done;
        }
        let step = self.program.step(index);
        self.index = index;
        self.cycle = cycle;
        self.phase = phase_of(&self.program, step, now);
        self.written = (step.voltage, step.current);
        Advance::Step(step)
    }
}

/// The clock of `step` taken at `now`: its dwell, or the wait for Next in a manual run.
fn phase_of(program: &Program, step: Step, now: Instant) -> Phase {
    if program.manual() {
        Phase::Waiting
    } else {
        Phase::Running {
            due: now + step.dwell(),
        }
    }
}

/// What the app asks of a sequence through the worker.
#[derive(Debug, Clone, PartialEq)]
pub enum RunCommand {
    Start(Program),
    Pause,
    Resume,
    Stop,
    /// The next step of a manual run.
    Next,
}

/// What the page asks of a sequence; its instrument starts the program of its page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunAction {
    Start,
    Pause,
    Resume,
    Stop,
    Next,
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    const LIMITS: Limits = Limits {
        voltage: 30.0,
        current: 5.0,
        power: 150.0,
        ovp: None,
    };

    fn step(voltage: f64, current: f64, dwell_s: f64) -> Step {
        Step {
            voltage,
            current,
            dwell_s,
        }
    }

    fn list(steps: &[Step], cycles: u32, first: usize, last: usize, manual: bool) -> Program {
        Program::List(List {
            steps: steps.to_vec(),
            cycles,
            first,
            last,
            manual,
        })
    }

    fn sweep(swept: Swept, fixed: f64, start: f64, stop: f64, by: f64) -> Program {
        Program::Sweep(Sweep {
            swept,
            fixed,
            start,
            stop,
            step: by,
            dwell_s: 0.5,
        })
    }

    fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    /// The setpoints of each step a run of `program` writes, on a clock that jumps to each due
    /// time, until it is done.
    fn written(program: Program) -> Vec<(f64, f64)> {
        let t0 = Instant::now();
        let (mut run, first) = Run::start(program, t0);
        let mut steps = vec![(first.voltage, first.current)];
        let mut now = t0;
        loop {
            now = run.due().unwrap_or(now);
            match run.tick(now).or_else(|| run.next(now)) {
                Some(Advance::Step(step)) => steps.push((step.voltage, step.current)),
                Some(Advance::Done) => return steps,
                None => panic!("the run neither stepped nor ended"),
            }
        }
    }

    #[test]
    fn a_list_runs_its_steps_from_first_to_last_each_cycle() {
        let steps = [
            step(1.0, 0.1, 0.5),
            step(2.0, 0.2, 0.5),
            step(3.0, 0.3, 0.5),
            step(4.0, 0.4, 0.5),
        ];
        assert_eq!(
            written(list(&steps, 2, 2, 3, false)),
            [(2.0, 0.2), (3.0, 0.3), (2.0, 0.2), (3.0, 0.3)]
        );
        assert_eq!(written(list(&steps, 1, 4, 4, false)), [(4.0, 0.4)]);
        // A manual run writes the same steps, one per Next.
        assert_eq!(written(list(&steps, 1, 1, 4, true)).len(), 4);
    }

    #[test]
    fn each_step_holds_its_dwell_from_when_the_run_takes_it() {
        let steps = [step(1.0, 0.1, 0.1), step(2.0, 0.2, 2.5)];
        let t0 = Instant::now();
        let (mut run, first) = Run::start(list(&steps, 1, 1, 2, false), t0);
        assert_eq!(first, steps[0]);
        assert_eq!(run.due(), Some(t0 + ms(100)));
        assert_eq!(run.tick(t0 + ms(99)), None);
        // A late tick: the second step holds 2.5 s from then, not from its due time.
        let late = t0 + ms(400);
        assert_eq!(run.tick(late), Some(Advance::Step(steps[1])));
        assert_eq!(run.due(), Some(late + ms(2500)));
        let progress = run.progress(late + ms(500), None);
        assert_eq!(progress.state, RunState::Running);
        assert_eq!(progress.left, Some(ms(2000)));
        assert_eq!((progress.step, progress.first, progress.last), (2, 1, 2));
        assert_eq!(run.tick(late + ms(2500)), Some(Advance::Done));
        // Done leaves the run at its last step.
        let ended = run.progress(late + ms(2500), Some(RunEnd::Finished));
        assert_eq!(ended.state, RunState::Ended(RunEnd::Finished));
        assert_eq!((ended.step, ended.cycle, ended.left), (2, 1, None));
    }

    #[test]
    fn pause_keeps_what_is_left_of_the_dwell_and_resume_continues_with_it() {
        let steps = [step(1.0, 0.1, 10.0), step(2.0, 0.2, 10.0)];
        let t0 = Instant::now();
        let (mut run, _) = Run::start(list(&steps, 1, 1, 2, false), t0);
        assert!(run.pause(t0 + ms(4000)));
        assert!(!run.pause(t0 + ms(4500)), "a paused run pauses again");
        assert_eq!(run.due(), None);
        // However long it stays paused, no step comes.
        assert_eq!(run.tick(t0 + ms(60_000)), None);
        let paused = run.progress(t0 + ms(60_000), None);
        assert_eq!(
            (paused.state, paused.left),
            (RunState::Paused, Some(ms(6000)))
        );
        let resumed = t0 + ms(100_000);
        assert!(run.resume(resumed));
        assert!(!run.resume(resumed), "a running run resumes again");
        assert_eq!(run.due(), Some(resumed + ms(6000)));
        assert_eq!(run.tick(resumed + ms(5999)), None);
        assert_eq!(run.tick(resumed + ms(6000)), Some(Advance::Step(steps[1])));
    }

    #[test]
    fn a_manual_run_waits_for_next_and_ignores_the_clock() {
        let steps = [step(1.0, 0.1, 0.1), step(2.0, 0.2, 0.1)];
        let t0 = Instant::now();
        let (mut run, _) = Run::start(list(&steps, 2, 1, 2, true), t0);
        assert_eq!(run.due(), None);
        assert_eq!(run.tick(t0 + ms(3_600_000)), None);
        assert!(!run.pause(t0), "a manual run pauses");
        let waiting = run.progress(t0, None);
        assert_eq!((waiting.state, waiting.left), (RunState::Waiting, None));
        assert_eq!(run.next(t0), Some(Advance::Step(steps[1])));
        assert_eq!(run.next(t0), Some(Advance::Step(steps[0])));
        assert_eq!(run.progress(t0, None).cycle, 2);
        assert_eq!(run.next(t0), Some(Advance::Step(steps[1])));
        assert_eq!(run.next(t0), Some(Advance::Done));

        // Next does nothing to a run on the clock.
        let (mut timed, _) = Run::start(list(&steps, 1, 1, 2, false), t0);
        assert_eq!(timed.next(t0), None);
    }

    #[test]
    fn a_sweep_steps_from_start_to_stop_and_ends_at_stop() {
        let up = written(sweep(Swept::Voltage, 1.0, 0.0, 10.0, 3.0));
        assert_eq!(
            up,
            [(0.0, 1.0), (3.0, 1.0), (6.0, 1.0), (9.0, 1.0), (10.0, 1.0)]
        );
        let down = written(sweep(Swept::Current, 12.0, 1.0, 0.0, 0.25));
        assert_eq!(
            down,
            [
                (12.0, 1.0),
                (12.0, 0.75),
                (12.0, 0.5),
                (12.0, 0.25),
                (12.0, 0.0)
            ]
        );
        // The float division does not add a step: 0 to 10 by 2 is six steps.
        let even = sweep(Swept::Voltage, 1.0, 0.0, 10.0, 2.0);
        assert_eq!(even.len(), 6);
        assert_eq!(sweep(Swept::Voltage, 1.0, 5.0, 5.0, 0.0).len(), 1);
        let Program::Sweep(fine) = sweep(Swept::Voltage, 0.5, 0.0, 30.0, 0.01) else {
            unreachable!()
        };
        assert_eq!(fine.steps(), 3001);
        assert_eq!(fine.value(3000), 30.0);
    }

    #[test]
    fn a_program_is_clamped_to_the_limits() {
        let steps = [step(45.0, 7.0, 0.01), step(-1.0, f64::NAN, 1e9)];
        let clamped = list(&steps, 0, 1, 2, false).clamped(LIMITS);
        let Program::List(clamped) = clamped else {
            unreachable!()
        };
        assert_eq!(
            clamped.steps,
            [step(30.0, 5.0, MIN_DWELL_S), step(0.0, 0.0, MAX_DWELL_S)]
        );
        assert_eq!(clamped.cycles, 1);
        assert!(clamped.steps[1].voltage.is_sign_positive());

        let clamped = sweep(Swept::Current, 40.0, 0.0, 9.0, 1.0).clamped(LIMITS);
        let Program::Sweep(clamped) = clamped else {
            unreachable!()
        };
        assert_eq!(
            (clamped.fixed, clamped.start, clamped.stop),
            (30.0, 0.0, 5.0)
        );
        // A step's setpoints against limits that came down since.
        let low = Limits {
            voltage: 19.96,
            ..LIMITS
        };
        assert_eq!(step(24.0, 1.0, 1.0).setpoints(low), (19.96, 1.0));
    }

    #[test]
    fn a_program_that_cannot_run_says_why() {
        let one = [step(1.0, 0.1, 1.0)];
        let too_many = vec![one[0]; MAX_STEPS + 1];
        for (program, problem) in [
            (list(&[], 1, 1, 1, false), "the list has no step"),
            (
                list(&too_many, 1, 1, 1, false),
                "the list has 51 steps, at most 50",
            ),
            (
                list(&one, 1, 1, 2, false),
                "steps 1 to 2 are not steps of the list of 1",
            ),
            (list(&one, 0, 1, 1, false), "0 cycles: from 1 to 9999"),
            (
                sweep(Swept::Voltage, 1.0, 0.0, 5.0, 0.0),
                "the sweep's step is not above 0",
            ),
            (
                sweep(Swept::Voltage, 1.0, 0.0, 5.0, f64::NAN),
                "the sweep has a value that is no number",
            ),
            (
                sweep(Swept::Voltage, 1.0, 0.0, 30.0, 1e-6),
                "the sweep has more than 100000 steps: take a larger step",
            ),
        ] {
            assert_eq!(program.problem().as_deref(), Some(problem));
        }
        assert_eq!(list(&one, 9999, 1, 1, true).problem(), None);
        assert_eq!(sweep(Swept::Current, 5.0, 0.0, 1.0, 0.1).problem(), None);
    }
}
