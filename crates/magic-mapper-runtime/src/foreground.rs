//! Hold only the conditional key while asking webOS for the active app.
//! Its release and repeats must follow the same decision as its press.
use magic_mapper_webos::{
    Tv,
    core::{Engine, Source},
    input::Event,
};
use std::{
    collections::VecDeque,
    sync::mpsc,
    time::{Duration, Instant},
};

pub struct Query {
    sent: Instant,
    reply: mpsc::Sender<Option<String>>,
    preview: Option<String>,
}

const BUDGET: Duration = Duration::from_millis(200);

pub fn worker(tv: &Tv, preview: bool, rx: mpsc::Receiver<Query>) {
    for query in rx {
        if tv.cancelled() {
            break;
        }
        if query.sent.elapsed() >= BUDGET {
            continue;
        }
        let app = if preview {
            query.preview
        } else {
            tv.foreground().ok()
        };
        let _ = query.reply.send(app);
    }
}

struct Pending {
    sent: Instant,
    reply: mpsc::Receiver<Option<String>>,
    events: VecDeque<(Event, u64)>,
}

#[derive(Default)]
pub struct Filter {
    waiting: VecDeque<Pending>,
    ready: VecDeque<(Event, u64, Option<String>)>,
}

impl Filter {
    pub fn detach(&mut self, source: Source) {
        self.waiting.retain(|p| p.events[0].0.source != source);
        self.ready.retain(|(e, _, _)| e.source != source);
    }
    pub fn waiting(&self) -> bool {
        !self.waiting.is_empty() || !self.ready.is_empty()
    }
    // A buffered second press can still cancel a single tap, even if the
    // foreground service takes longer than the remaining double-press window.
    pub fn timer_limit(&self, now: u64) -> u64 {
        self.waiting
            .front()
            .map(|p| p.events[0].1)
            .into_iter()
            .chain(self.ready.front().map(|event| event.1))
            .fold(now, u64::min)
    }
    pub fn defer(
        &mut self,
        event: Event,
        time: u64,
        engine: &Engine,
        tx: &mpsc::SyncSender<Query>,
        preview: Option<&str>,
    ) -> bool {
        let Some(key) = event.key() else { return false };
        if let Some(previous) = self
            .waiting
            .iter_mut()
            .rev()
            .find(|p| p.events[0].0.key() == Some(key))
            && previous.events.back().unwrap().0.value() != 0
        {
            if event.value() == 0 || previous.events.len() < 16 {
                previous.events.push_back((event, time));
            }
            return true;
        }
        if !engine.requires_app_at(key, event.value(), time) {
            return false;
        }
        let (reply, rx) = mpsc::channel();
        let sent = Instant::now();
        // Full or disconnected queues drop the sender. The reader then
        // applies only unconditional rules, just as on a failed lookup.
        let _ = tx.try_send(Query {
            reply,
            sent,
            preview: preview.map(str::to_owned),
        });
        self.waiting.push_back(Pending {
            reply: rx,
            sent,
            events: VecDeque::from([(event, time)]),
        });
        true
    }
    pub fn poll(&mut self) -> Option<(Event, u64, Option<String>)> {
        if let Some(ready) = self.ready.pop_front() {
            return Some(ready);
        }
        let first = self.waiting.front()?;
        let app = match first.reply.try_recv() {
            Ok(app) => app,
            Err(mpsc::TryRecvError::Empty)
                if first.sent.elapsed() < BUDGET && self.waiting.len() < 16 =>
            {
                return None;
            }
            Err(_) => None,
        };
        let batch = self.waiting.pop_front().unwrap();
        self.ready.extend(
            batch
                .events
                .into_iter()
                .map(|(event, time)| (event, time, app.clone())),
        );
        self.ready.pop_front()
    }
}

#[test]
fn hung_lookup_keeps_other_keys_live_and_preserves_conditional_release() {
    use magic_mapper_webos::{
        core::{Config, Effect, Settings},
        input::key_event,
    };
    let mut engine = Engine::new(
        Config::parse(&serde_json::json!({"red":{"function":"screen_off","appId":"a"}})).unwrap(),
        Settings::default(),
    );
    let mut filter = Filter::default();
    let (tx, rx) = mpsc::sync_channel(1);
    let key = |code, value| Event {
        source: Source::Bluetooth,
        bytes: key_event(code, value),
    };
    assert!(filter.defer(key(398, 1), 10, &engine, &tx, None));
    let query = rx.recv().unwrap();
    assert!(filter.poll().is_none());
    assert!(!filter.defer(key(115, 1), 11, &engine, &tx, None));
    assert!(filter.defer(key(398, 0), 12, &engine, &tx, None));
    query.reply.send(Some("a".into())).unwrap();
    for value in [1, 0] {
        let (event, time, app) = filter.poll().unwrap();
        assert_eq!(event.value(), value);
        let effect = engine.key(event.key().unwrap(), value, time, app.as_deref());
        assert_eq!(matches!(effect, Effect::Launch(_)), value == 0);
    }
    assert!(filter.defer(key(398, 1), 20, &engine, &tx, None));
    let _hung = rx.recv().unwrap();
    filter.waiting[0].sent -= BUDGET;
    assert_eq!(filter.poll().unwrap().2, None);
    assert!(filter.defer(key(398, 1), 21, &engine, &tx, None));
    filter.detach(Source::Bluetooth);
    assert!(!filter.waiting());
}
