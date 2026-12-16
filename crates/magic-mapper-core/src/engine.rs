use crate::{Action, Config, Settings};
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
    Mapped(u64, Vec<Action>),
}

/// Clock values are monotonic milliseconds. Event ownership is fixed on key-down:
/// changing foreground apps must never send a stray key-up to the new app.
pub struct Engine {
    config: Config,
    settings: Settings,
    pressed: BTreeMap<Key, Route>,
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
    pub fn discover(&mut self, now: u64, timeout_ms: u64) {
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
        if self.phase == Phase::Capturing
            && !self.pressed.values().any(|r| matches!(r, Route::Capture))
        {
            self.phase = Phase::WaitingForRelease;
        }
        self.tick(now);
    }

    pub fn tick(&mut self, now: u64) {
        match self.phase {
            Phase::Idle | Phase::Complete | Phase::TimedOut => (),
            _ if now >= self.deadline => {
                self.abandon_capture();
                self.phase = Phase::TimedOut;
                self.result = Some(Discovery::Timeout);
            }
            Phase::WaitingForRelease if self.pressed.is_empty() => {
                self.arm_at = now.saturating_add(250);
                self.phase = Phase::Settling;
            }
            Phase::Settling if now >= self.arm_at => self.phase = Phase::Armed,
            _ => {}
        }
    }

    pub fn key(&mut self, key: Key, value: i32, now: u64, foreground: Option<&str>) -> Effect {
        self.tick(now);
        if value == 0 {
            let effect = match self.pressed.remove(&key) {
                Some(Route::Capture) => {
                    self.result = Some(Discovery::Found(key));
                    self.phase = Phase::Complete;
                    Effect::Suppress
                }
                Some(Route::Mapped(start, actions)) => {
                    if now.saturating_sub(start) > 1000 {
                        Effect::LongPress(key.1)
                    } else {
                        Effect::Launch(actions)
                    }
                }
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
        let route = if self.phase == Phase::Armed && crate::buttons::mappable(key.1) {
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
        } else {
            let actions = self.config.actions(key.1, foreground);
            if actions.is_empty() {
                Route::Pass
            } else if actions.iter().all(|a| a.function() == "disabled") {
                Route::Suppress
            } else {
                Route::Mapped(now, actions)
            }
        };
        let pass = matches!(route, Route::Pass);
        self.pressed.insert(key, route);
        if pass { Effect::Pass } else { Effect::Suppress }
    }
}
