//! Custom: swipe to reply. Two fingers drawn to the right over a message on a
//! trackpad pull it aside, a reply arrow following it; let go past the
//! arrow's lighting up and the message is the one being replied to, as on
//! the phone. A swipe is told from a scroll by the first few points the
//! fingers travel, and once it is one the list holds still until the fingers
//! and the glide after them are done.
//!
//! This is only the gesture: what it is fed and what it answers. The message
//! list finds the row under the pointer and draws the pull.

use egui::Vec2;

/// How far the fingers travel before the gesture is called a swipe or a
/// scroll.
const DECIDE: f32 = 8.0;
/// How far a message must be pulled for letting go to reply.
pub const REPLY_AT: f32 = 56.0;
/// How much farther it gives, ever more stiffly, past that.
const GIVE: f32 = 18.0;
/// Wheel input this far apart belongs to different gestures.
const QUIET: f64 = 0.15;
/// How long a message takes to slip back when let go.
const SLIP_BACK: f64 = 0.16;

/// One wheel event of a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wheel {
    /// How the content should move, in points: right and down are positive.
    pub delta: Vec2,
    /// Whether the fingers left the trackpad with it, or a glide ended.
    pub lifted: bool,
    /// Whether it came from a trackpad, which reports points; a wheel's
    /// notches never swipe.
    pub precise: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Stage {
    /// No gesture under way.
    #[default]
    Idle,
    /// A gesture began over the messages; which kind is not yet known.
    Deciding,
    /// A swipe: the message follows the fingers.
    Swiping,
    /// A scroll, or a gesture that began elsewhere: nothing of ours.
    Scrolling,
    /// A swipe let go: what is left of the gesture, its glide, is ignored.
    Spent,
}

/// A chat's swipe from one frame to the next.
#[derive(Clone, Debug, Default)]
pub struct Swipe {
    stage: Stage,
    /// How far the fingers have travelled while deciding.
    travel: Vec2,
    /// How far the fingers have pulled the message.
    pull: f32,
    /// When wheel input last arrived, in egui's input time.
    last_input: f64,
    /// The message being pulled.
    target: Option<String>,
    /// How far the message was shown pulled when let go, and when.
    let_go: Option<(f32, f64)>,
}

impl Swipe {
    /// Takes a frame's wheel input at `now`. `over` is whether the pointer
    /// is over messages that can be replied to at all. Returns the message
    /// to reply to, in the frame a swipe pulled far enough is let go.
    pub fn feed(&mut self, now: f64, wheels: &[Wheel], over: bool) -> Option<String> {
        let mut reply = None;
        // A message that has slipped back is no target any more.
        if self.stage != Stage::Swiping && self.let_go.is_some_and(|(_, at)| now - at >= SLIP_BACK)
        {
            self.let_go = None;
            self.target = None;
        }
        // Quiet for a while: the gesture is over, whether or not it said so.
        if self.stage != Stage::Idle && now - self.last_input > QUIET {
            if self.stage == Stage::Swiping {
                reply = self.release(now);
            }
            self.stage = Stage::Idle;
        }
        for wheel in wheels {
            self.last_input = now;
            if !wheel.precise {
                if matches!(self.stage, Stage::Idle | Stage::Deciding) {
                    self.stage = Stage::Scrolling;
                }
                continue;
            }
            match self.stage {
                Stage::Idle => {
                    if over {
                        self.stage = Stage::Deciding;
                        self.travel = wheel.delta;
                    } else {
                        self.stage = Stage::Scrolling;
                    }
                }
                Stage::Deciding => self.travel += wheel.delta,
                Stage::Swiping => self.pull = (self.pull + wheel.delta.x).max(0.0),
                Stage::Scrolling | Stage::Spent => {}
            }
            if self.stage == Stage::Deciding && self.travel.length() >= DECIDE {
                // To the right, and clearly more sideways than up or down.
                if self.travel.x > 0.0 && self.travel.x >= 2.0 * self.travel.y.abs() {
                    self.stage = Stage::Swiping;
                    self.pull = self.travel.x;
                    self.target = None;
                    self.let_go = None;
                } else {
                    self.stage = Stage::Scrolling;
                }
            }
            if wheel.lifted {
                match self.stage {
                    Stage::Swiping => reply = self.release(now).or(reply),
                    Stage::Deciding => self.stage = Stage::Idle,
                    // The glide after a lift belongs to its gesture.
                    Stage::Idle | Stage::Scrolling | Stage::Spent => {}
                }
            }
        }
        reply
    }

    /// Lets the message go: it slips back, and is replied to if it was
    /// pulled far enough.
    fn release(&mut self, now: f64) -> Option<String> {
        let reply = (self.pull >= REPLY_AT)
            .then(|| self.target.clone())
            .flatten();
        self.let_go = self.target.is_some().then(|| (shown(self.pull), now));
        self.pull = 0.0;
        self.stage = Stage::Spent;
        reply
    }

    /// Whether the list must hold still this frame: a swipe is under way, or
    /// what is left of one is.
    pub fn holds_scroll(&self) -> bool {
        matches!(self.stage, Stage::Swiping | Stage::Spent)
    }

    /// Whether a swipe has begun and still needs the message under the
    /// pointer.
    pub fn wants_target(&self) -> bool {
        self.stage == Stage::Swiping && self.target.is_none()
    }

    /// Names the message under the pointer as the one being pulled.
    pub fn aim(&mut self, message: &str) {
        self.target = Some(message.to_owned());
    }

    /// There was no message to pull under the pointer: the rest of the
    /// gesture does nothing.
    pub fn miss(&mut self) {
        self.stage = Stage::Spent;
        self.pull = 0.0;
        self.let_go = None;
    }

    /// The message being pulled, or slipping back.
    pub fn target(&self) -> Option<&str> {
        self.target.as_deref()
    }

    /// How far the message is shown pulled aside at `now`, in points.
    pub fn shown(&self, now: f64) -> f32 {
        if self.stage == Stage::Swiping {
            return shown(self.pull);
        }
        match self.let_go {
            Some((from, at)) => {
                let slipped = ((now - at) / SLIP_BACK).clamp(0.0, 1.0) as f32;
                from * (1.0 - slipped).powi(3)
            }
            None => 0.0,
        }
    }

    /// Whether letting go now would reply.
    pub fn armed(&self) -> bool {
        self.stage == Stage::Swiping && self.pull >= REPLY_AT
    }

    /// When the next frame is needed without input, in seconds from `now`:
    /// at once while the message slips back, and once the gesture has gone
    /// quiet while one is under way. `None` when nothing is pending.
    pub fn next_frame(&self, now: f64) -> Option<f64> {
        if self.stage != Stage::Swiping && self.let_go.is_some() {
            return Some(0.0);
        }
        (self.stage != Stage::Idle).then(|| (self.last_input + QUIET - now).max(0.0) + 0.01)
    }
}

/// How far a message pulled by `pull` points is shown aside: with the
/// fingers up to where a reply is armed, then giving less and less.
fn shown(pull: f32) -> f32 {
    if pull <= REPLY_AT {
        pull
    } else {
        REPLY_AT + GIVE * (1.0 - (-(pull - REPLY_AT) / (GIVE * 2.5)).exp())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moved(x: f32, y: f32) -> Wheel {
        Wheel {
            delta: Vec2::new(x, y),
            lifted: false,
            precise: true,
        }
    }

    fn lifted() -> Wheel {
        Wheel {
            delta: Vec2::ZERO,
            lifted: true,
            precise: true,
        }
    }

    /// Pulls a message `far` points in steps and lets go, as a trackpad
    /// reports it, and returns the reply asked for and the swipe.
    fn pulled(far: f32) -> (Option<String>, Swipe) {
        let mut swipe = Swipe::default();
        let mut now = 1.0;
        let mut reply = None;
        let steps = (far / 6.0).ceil() as usize;
        for _ in 0..steps {
            reply = swipe
                .feed(now, &[moved(far / steps as f32, 0.4)], true)
                .or(reply);
            if swipe.wants_target() {
                swipe.aim("hello");
            }
            now += 0.008;
        }
        reply = swipe.feed(now, &[lifted()], true).or(reply);
        (reply, swipe)
    }

    #[test]
    fn a_swipe_far_enough_to_the_right_replies_when_let_go() {
        let (reply, swipe) = pulled(REPLY_AT + 20.0);
        assert_eq!(reply.as_deref(), Some("hello"));
        // The glide that follows is ignored and the list still holds.
        assert!(swipe.holds_scroll());
        let mut swipe = swipe;
        let let_go = swipe.let_go.expect("it was let go").1;
        assert_eq!(swipe.feed(let_go + 0.01, &[moved(30.0, 0.0)], true), None);
        assert!(swipe.holds_scroll());
        assert_eq!(swipe.shown(let_go + 1.0), 0.0);
    }

    #[test]
    fn a_short_swipe_only_slips_back() {
        let (reply, swipe) = pulled(REPLY_AT - 16.0);
        assert_eq!(reply, None);
        assert_eq!(swipe.target(), Some("hello"));
        let let_go = swipe.let_go.expect("it was let go").1;
        assert!(swipe.shown(let_go) > 20.0);
        assert!(swipe.shown(let_go + SLIP_BACK / 2.0) < swipe.shown(let_go));
        assert_eq!(swipe.shown(let_go + SLIP_BACK), 0.0);
    }

    #[test]
    fn scrolling_and_swipes_the_other_way_are_left_alone() {
        for (x, y) in [(0.5, 9.0), (4.0, 6.0), (-12.0, 0.5), (9.0, 8.0)] {
            let mut swipe = Swipe::default();
            let mut now = 1.0;
            for _ in 0..12 {
                assert_eq!(swipe.feed(now, &[moved(x, y)], true), None);
                assert!(!swipe.holds_scroll(), "{x}, {y}");
                assert!(!swipe.wants_target());
                now += 0.008;
            }
            assert_eq!(swipe.shown(now), 0.0);
        }
    }

    #[test]
    fn a_gesture_that_began_elsewhere_or_on_a_wheel_never_swipes() {
        let mut swipe = Swipe::default();
        for step in 0..12 {
            let now = 1.0 + f64::from(step) * 0.008;
            assert_eq!(swipe.feed(now, &[moved(12.0, 0.0)], false), None);
            assert!(!swipe.holds_scroll());
        }
        let mut swipe = Swipe::default();
        let notch = Wheel {
            delta: Vec2::new(40.0, 0.0),
            lifted: false,
            precise: false,
        };
        for step in 0..6 {
            let now = 1.0 + f64::from(step) * 0.008;
            assert_eq!(swipe.feed(now, &[notch], true), None);
            assert!(!swipe.holds_scroll());
        }
    }

    #[test]
    fn a_swipe_with_nothing_under_it_does_nothing_and_ends_quietly() {
        let mut swipe = Swipe::default();
        let mut now = 1.0;
        for _ in 0..4 {
            swipe.feed(now, &[moved(6.0, 0.0)], true);
            now += 0.008;
        }
        assert!(swipe.wants_target());
        swipe.miss();
        assert!(swipe.holds_scroll());
        assert_eq!(swipe.shown(now), 0.0);
        assert_eq!(swipe.feed(now, &[moved(80.0, 0.0), lifted()], true), None);
        // Quiet again: the next gesture starts fresh.
        assert_eq!(swipe.feed(now + 1.0, &[], true), None);
        assert!(!swipe.holds_scroll());
        assert_eq!(swipe.next_frame(now + 1.0), None);
    }

    #[test]
    fn fingers_that_leave_without_a_word_still_let_go() {
        let mut swipe = Swipe::default();
        let mut now = 1.0;
        for _ in 0..14 {
            swipe.feed(now, &[moved(6.0, 0.0)], true);
            if swipe.wants_target() {
                swipe.aim("hello");
            }
            now += 0.008;
        }
        assert!(swipe.armed());
        assert!(swipe.next_frame(now).is_some());
        assert_eq!(swipe.feed(now + 0.3, &[], true).as_deref(), Some("hello"));
    }

    #[test]
    fn the_pull_gives_past_the_point_of_reply() {
        assert_eq!(shown(20.0), 20.0);
        assert_eq!(shown(REPLY_AT), REPLY_AT);
        assert!(shown(REPLY_AT + 30.0) < REPLY_AT + 30.0);
        assert!(shown(1_000.0) <= REPLY_AT + GIVE);
        assert!(shown(REPLY_AT + 40.0) > shown(REPLY_AT + 20.0));
    }
}
