use crate::{Action, Config, Settings, config::Binding};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Source {
    Bluetooth,
    Infrared,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Key(pub Source, pub u16);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Idle,
    WaitingForRelease,
    Settling,
    Armed,
    Capturing,
    Complete,
    TimedOut,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Discovery {
    Found(Key),
    Cancelled,
    Timeout,
}

#[derive(Debug, PartialEq)]
pub enum Effect {
    Pass,
    Suppress,
    Launch(Vec<Action>),
    LongPress(u16),
}

enum Route {
    Pass,
    Suppress,
    Capture,
    Mapped {
        start: u64,
        binding: Binding,
        second: bool,
    },
}

const LONG_MS: u64 = 1000;
const DOUBLE_MS: u64 = 300;

enum Deferred {
    Single(Binding),
    Held(Effect),
}

struct Timer {
    key: Key,
    due: u64,
    deferred: Deferred,
}

fn disabled(actions: &[Action]) -> bool {
    !actions.is_empty() && actions.iter().all(|a| a.function() == "disabled")
}

fn launch(actions: Vec<Action>) -> Effect {
    if disabled(&actions) {
        Effect::Suppress
    } else {
        Effect::Launch(actions)
    }
}

/// Clock values are monotonic milliseconds. Event ownership is fixed on key-down:
/// changing foreground apps must never send a stray key-up to the new app.
pub struct Engine {
    config: Config,
    settings: Settings,
    pressed: BTreeMap<Key, Route>,
    timers: Vec<Timer>,
    phase: Phase,
    deadline: u64,
    arm_at: u64,
    result: Option<Discovery>,
}

impl Engine {
    pub fn new(config: Config, settings: Settings) -> Self {
        Self {
            config,
            settings,
            pressed: BTreeMap::new(),
            timers: Vec::new(),
            phase: Phase::Idle,
            deadline: 0,
            arm_at: 0,
            result: None,
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }
    pub fn take_result(&mut self) -> Option<Discovery> {
        self.result.take()
    }
    pub fn needs_foreground(&self) -> bool {
        self.config.needs_foreground()
    }

    pub fn requires_app(&self, key: Key, value: i32) -> bool {
        value == 1
            && self.phase != Phase::Armed
            && !self.pressed.contains_key(&key)
            && self.config.conditional(key.1)
    }
    /// The second tap uses the first tap's snapshot even when the app has changed.
    pub fn requires_app_at(&self, key: Key, value: i32, now: u64) -> bool {
        self.requires_app(key, value) && self.second_tap(key, now).is_none()
    }

    fn second_tap(&self, key: Key, now: u64) -> Option<usize> {
        // The runtime has already removed mirrored presses. Either receiver
        // can report the next tap first. Observe-only IR still belongs to webOS.
        let shared = self.settings.ir_input_enabled && self.settings.ir_exclusive_mode;
        self.timers.iter().rposition(|t| {
            t.key.1 == key.1
                && (shared || t.key.0 == key.0)
                && now < t.due
                && matches!(t.deferred, Deferred::Single(_))
        })
    }

    /// Drain after processing input and while idle. When input is buffered for
    /// an app lookup, use the oldest unprocessed event time as the upper bound.
    pub fn take_due(&mut self, now: u64) -> Option<Effect> {
        loop {
            let (index, _) = self
                .timers
                .iter()
                .enumerate()
                .filter(|(_, t)| t.due <= now)
                .min_by_key(|(_, t)| t.due)?;
            let timer = self.timers.remove(index);
            let effect = match timer.deferred {
                Deferred::Single(binding) => self.single(timer.key, binding.short),
                Deferred::Held(effect) => effect,
            };
            if effect != Effect::Suppress {
                return Some(effect);
            }
        }
    }

    pub fn discover(&mut self, now: u64, timeout_ms: u64) {
        self.timers.clear();
        // A held tap from before discovery must not schedule an action when
        // released to arm the capture.
        for route in self.pressed.values_mut() {
            if matches!(route, Route::Mapped { binding, .. } if !binding.double.is_empty()) {
                *route = Route::Suppress;
            }
        }
        self.abandon_capture();
        self.phase = Phase::WaitingForRelease;
        self.deadline = now.saturating_add(timeout_ms.clamp(3000, 30000));
        self.result = None;
        self.tick(now);
    }

    fn abandon_capture(&mut self) {
        for route in self.pressed.values_mut() {
            if matches!(route, Route::Capture) {
                *route = Route::Suppress;
            }
        }
    }

    pub fn detach(&mut self, source: Source, now: u64) {
        self.pressed.retain(|key, _| key.0 != source);
        self.timers.retain(|timer| timer.key.0 != source);
        if self.phase == Phase::Capturing
            && !self.pressed.values().any(|r| matches!(r, Route::Capture))
        {
            self.expire_discovery();
        }
        self.tick(now);
    }

    /// End pending discovery when the input source is lost. Reconnecting
    /// must not capture a key after the editor has dismissed its prompt.
    pub fn expire_discovery(&mut self) {
        if !matches!(self.phase, Phase::Idle | Phase::Complete | Phase::TimedOut) {
            self.abandon_capture();
            self.phase = Phase::TimedOut;
            self.result = Some(Discovery::Timeout);
        }
    }

    pub fn tick(&mut self, now: u64) {
        match self.phase {
            Phase::Idle | Phase::Complete | Phase::TimedOut => (),
            _ if now >= self.deadline => self.expire_discovery(),
            Phase::WaitingForRelease if self.pressed.is_empty() => {
                self.arm_at = now.saturating_add(250);
                self.phase = Phase::Settling;
            }
            Phase::Settling if now >= self.arm_at => self.phase = Phase::Armed,
            _ => {}
        }
    }

    fn single(&self, key: Key, actions: Vec<Action>) -> Effect {
        if !actions.is_empty() {
            return launch(actions);
        }
        // An observed IR event has already reached webOS through its real device.
        if key.0 == Source::Infrared
            && self.settings.ir_input_enabled
            && !self.settings.ir_exclusive_mode
        {
            return Effect::Suppress;
        }
        Effect::Launch(vec![Action::replay(key.1)])
    }

    fn release(
        &mut self,
        key: Key,
        now: u64,
        start: u64,
        binding: Binding,
        second: bool,
    ) -> Effect {
        if now.saturating_sub(start) > LONG_MS {
            let held = if !binding.long.is_empty() {
                launch(binding.long)
            } else if disabled(&binding.short) {
                Effect::Suppress
            } else {
                Effect::LongPress(key.1)
            };
            // A tap followed by a hold is two independent gestures. Deliver
            // the tap first and let the next drain dispatch the hold.
            if second && !disabled(&binding.short) {
                if held != Effect::Suppress {
                    self.timers.push(Timer {
                        key,
                        due: now,
                        deferred: Deferred::Held(held),
                    });
                }
                return self.single(key, binding.short);
            }
            return held;
        }
        if second {
            return launch(binding.double);
        }
        if binding.double.is_empty() {
            return self.single(key, binding.short);
        }
        self.timers.push(Timer {
            key,
            due: now.saturating_add(DOUBLE_MS),
            deferred: Deferred::Single(binding),
        });
        Effect::Suppress
    }

    pub fn key(&mut self, key: Key, value: i32, now: u64, foreground: Option<&str>) -> Effect {
        self.tick(now);
        if value == 0 {
            // A buffered tap can arrive after a new capture of the same key.
            // Its earlier release belongs to the tap, not the held capture.
            if now < self.arm_at && matches!(self.pressed.get(&key), Some(Route::Capture)) {
                return Effect::Suppress;
            }
            let effect = match self.pressed.remove(&key) {
                Some(Route::Capture) => {
                    self.result = Some(Discovery::Found(key));
                    self.phase = Phase::Complete;
                    Effect::Suppress
                }
                Some(Route::Mapped {
                    start,
                    binding,
                    second,
                }) => self.release(key, now, start, binding, second),
                Some(Route::Suppress) => Effect::Suppress,
                _ => Effect::Pass,
            };
            self.tick(now);
            return effect;
        }
        if let Some(route) = self.pressed.get(&key) {
            return if matches!(route, Route::Pass) {
                Effect::Pass
            } else {
                Effect::Suppress
            };
        }
        if value != 1 {
            return Effect::Pass;
        }
        // A foreground lookup may deliver an earlier down after tick has
        // armed discovery. Only the original press time decides eligibility.
        let route = if self.phase == Phase::Armed
            && now >= self.arm_at
            && crate::buttons::mappable(key.1)
        {
            if key.1 == 412 {
                self.result = Some(Discovery::Cancelled);
                self.phase = Phase::Complete;
                Route::Suppress
            } else {
                self.phase = Phase::Capturing;
                Route::Capture
            }
        } else if key.1 == 1198 && self.settings.block_mouse {
            Route::Suppress
        } else if let Some(index) = self.second_tap(key, now) {
            let Deferred::Single(binding) = self.timers.remove(index).deferred else {
                unreachable!()
            };
            Route::Mapped {
                start: now,
                binding,
                second: true,
            }
        } else if let Some(binding) = self.config.matching(key.1, foreground) {
            // Foreground lookup may deliver a buffered press after discovery
            // has cleared timers. Do not start a new timer while arming.
            if !binding.double.is_empty()
                && matches!(
                    self.phase,
                    Phase::WaitingForRelease | Phase::Settling | Phase::Armed | Phase::Capturing
                )
            {
                Route::Suppress
            } else {
                Route::Mapped {
                    start: now,
                    binding,
                    second: false,
                }
            }
        } else {
            Route::Pass
        };
        let pass = matches!(route, Route::Pass);
        self.pressed.insert(key, route);
        if pass { Effect::Pass } else { Effect::Suppress }
    }
}
