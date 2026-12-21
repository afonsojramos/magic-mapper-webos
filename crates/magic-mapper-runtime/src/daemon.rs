use crate::{Result, Value, foreground, json, store::*};
use magic_mapper_webos::{
    Services, Tv,
    core::{Config, Discovery, Effect, Engine, Key, Phase, Source, name},
    execute,
    input::{Devices, Event, Inputs, Mode, Readout},
    toast,
};
use std::{
    fs,
    io::{self, Write},
    os::unix::net::UnixDatagram,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, TrySendError},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

static STOP: AtomicBool = AtomicBool::new(false);
extern "C" fn stop(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn log(store: &Store, message: &str) {
    let path = store.path(LOG);
    if fs::metadata(&path).is_ok_and(|m| m.len() >= 65536) {
        let _ = remove(&path);
    }
    if let Ok(mut file) = fs::OpenOptions::new().append(true).create(true).open(path) {
        let _ = writeln!(file, "{} {}", now(), message);
    }
}

// Keep a single plain Luma request outstanding, including the time spent
// waiting for SAM. Dropping a stale or unsent job also frees its slot.
struct LaunchTicket<'a>(&'a AtomicBool);

impl Drop for LaunchTicket<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

impl<'a> LaunchTicket<'a> {
    fn acquire(pending: &'a AtomicBool) -> Option<Self> {
        (!pending.swap(true, Ordering::Relaxed)).then(|| Self(pending))
    }
}

type Job<'a> = (Instant, Effect, Option<LaunchTicket<'a>>);

#[derive(Debug, PartialEq)]
enum Worker {
    Ordinary,
    Replay,
    Network,
    Luma,
}

fn worker(major: u32, effect: &Effect) -> Worker {
    let Effect::Launch(list) = effect else {
        return Worker::Ordinary;
    };
    // A long-only mapping replays short taps. Slow Luna requests must
    // never consume the queue or time budget of ordinary navigation.
    if list.len() == 1 && list[0].function() == "press_button" {
        return Worker::Replay;
    }
    if major == 10
        && list.len() == 1
        && list[0].function() == "launch_app"
        && list[0].inputs()["app_id"] == "com.ecklf.luma"
        && list[0].inputs()["params"]
            .as_object()
            .is_none_or(|p| p.is_empty())
    {
        Worker::Luma
    } else if list
        .iter()
        .any(|a| matches!(a.function(), "curl" | "send_tcp_command"))
    {
        Worker::Network
    } else {
        Worker::Ordinary
    }
}
#[derive(Default)]
struct Updates {
    state: Mutex<[Option<Value>; 2]>,
    skipped: AtomicUsize,
    button: Mutex<Option<(Source, u16, bool)>>,
    action: Mutex<Option<String>>,
    debug_until: Mutex<Option<Instant>>,
}

impl Updates {
    fn publish(&self, index: usize, value: Value) {
        self.state.lock().unwrap()[index] = Some(value);
    }

    fn flush(&self, store: &Store) -> bool {
        // Take the snapshots before touching storage. Slow writes may skip
        // intermediate phases, but never block the input reader.
        let batch = std::mem::take(&mut *self.state.lock().unwrap());
        let mut ok = true;
        for (i, value) in batch.into_iter().enumerate() {
            if let Some(value) = value
                && store.save([STATUS, RESULT][i], &value).is_err()
            {
                self.state.lock().unwrap()[i].get_or_insert(value);
                ok = false;
            }
        }
        ok
    }
    fn debug_session(&self, now: Instant) -> Option<Instant> {
        self.debug_until.lock().unwrap().filter(|end| now < *end)
    }

    fn run_action(
        &self,
        tv: &Tv,
        run: impl FnOnce(&Tv) -> magic_mapper_webos::Result<()>,
    ) -> std::result::Result<(), String> {
        let Some(session) = self.debug_session(Instant::now()) else {
            return run(tv).map_err(|e| e.to_string());
        };
        // A slow call can outlive the session. Never replay a TV action to
        // get a different error format.
        let mut failure = None;
        tv.diagnose(|tv| run(tv).inspect_err(|e| failure = Some(*e)))
            .map_err(|detail| {
                if self.debug_session(Instant::now()) == Some(session) {
                    detail
                } else {
                    failure.unwrap().to_string()
                }
            })
    }

    // Keep a failure visible even when the next action in a sequence succeeds.
    // Only the persistence thread touches the log, at most four times a second.
    fn completed(&self, function: &'static str, result: std::result::Result<(), String>) {
        let mut slot = self.action.lock().unwrap();
        match result {
            Err(reason) => *slot = Some(format!("Action {function} failed. {reason}")),
            Ok(()) if slot.is_none() => *slot = Some(format!("Action {function} completed")),
            Ok(()) => (),
        }
    }

    fn persist(&self, store: &Store, tv: &Tv) {
        let mut failed = false;
        let mut previous = 0;
        let installed = std::env::current_exe().ok();
        let mut check_install = Instant::now();
        let mut next_log = Instant::now();
        while !tv.cancelled() {
            if Instant::now() >= check_install {
                if installed
                    .as_ref()
                    .is_some_and(|p| matches!(p.try_exists(), Ok(false)))
                {
                    STOP.store(true, Ordering::Relaxed);
                    break;
                }
                check_install = Instant::now() + Duration::from_secs(2);
            }
            if Instant::now() >= next_log {
                let latest = self.button.lock().unwrap().take();
                let completed = self.action.lock().unwrap().take();
                if let Some((source, code, pass)) = latest {
                    let key = name(code)
                        .map(str::to_owned)
                        .unwrap_or_else(|| code.to_string());
                    let mode = if pass { "unchanged" } else { "captured" };
                    log(store, &format!("{source:?} {code} {key} {mode}"));
                }
                if let Some(message) = &completed {
                    log(store, message);
                }
                if latest.is_some() || completed.is_some() {
                    next_log = Instant::now() + Duration::from_millis(250);
                }
            }
            let error = !self.flush(store);
            if error && !failed {
                log(store, "Cannot save mapper status. Retrying.");
            }
            failed = error;
            let count = self.skipped.load(Ordering::Relaxed);
            if count != previous {
                log(store, "Skipped delayed actions while busy. Try again.");
                previous = count;
                thread::sleep(Duration::from_millis(500));
            }
            thread::sleep(Duration::from_millis(if error { 500 } else { 30 }));
        }
    }
}

fn actions(tv: &Tv, store: &Store, rx: mpsc::Receiver<Job>, updates: &Updates) {
    while let Ok((queued, effect, _ticket)) = rx.recv() {
        if tv.cancelled() {
            break;
        }
        if queued.elapsed() > Duration::from_secs(1) {
            updates.skipped.fetch_add(1, Ordering::Relaxed);
            continue;
        }
        if store.preview {
            if let Effect::Launch(actions) = effect {
                for action in actions {
                    log(store, &format!("Preview: {}", action.function()));
                }
            }
            continue;
        }
        match effect {
            Effect::Launch(actions) => {
                for action in actions {
                    if tv.cancelled() {
                        return;
                    }
                    let result = updates.run_action(tv, |tv| execute(tv, &action));
                    updates.completed(action.function(), result);
                }
            }
            Effect::LongPress(key) => {
                let message = format!(
                    "Long press disabled for {}",
                    name(key).unwrap_or("this button")
                );
                if let Err(reason) = updates.run_action(tv, |tv| toast(tv, &message)) {
                    updates.completed("toast", Err(reason));
                }
            }
            _ => (),
        }
    }
}

// Pair downs one-to-one, even if the first reader has already reported
// its release. Never delay the leading press or combine same-reader taps.
#[derive(Default)]
struct Mirrors {
    recent: std::collections::VecDeque<(Key, u64)>,
    suppressed: std::collections::BTreeSet<Key>,
}

impl Mirrors {
    fn duplicate(&mut self, key: Key, value: i32, now: u64) -> bool {
        if value == 0 {
            return self.suppressed.remove(&key);
        }
        if self.suppressed.contains(&key) {
            return true;
        }
        if value != 1 {
            return false;
        }
        while self
            .recent
            .front()
            .is_some_and(|(_, at)| now.saturating_sub(*at) >= 100)
        {
            self.recent.pop_front();
        }
        if let Some(i) = self
            .recent
            .iter()
            .position(|(other, _)| other.1 == key.1 && other.0 != key.0)
        {
            self.recent.remove(i);
            self.suppressed.insert(key);
            return true;
        }
        self.recent.push_back((key, now));
        false
    }

    fn detach(&mut self, source: Source) {
        self.recent.retain(|(k, _)| k.0 != source);
        self.suppressed.retain(|k| k.0 != source);
    }
}

#[derive(Default)]
struct Capture {
    ir_busy: bool,
    unsupported: bool,
}

impl Capture {
    fn timeout(&self, disconnected: bool) -> &'static str {
        if disconnected {
            "remote_missing"
        } else if self.unsupported {
            "unsupported"
        } else if self.ir_busy {
            "ir_busy"
        } else {
            "timeout"
        }
    }

    fn route(
        &mut self,
        engine: &mut Engine,
        key: Key,
        value: i32,
        now: u64,
        app: Option<&str>,
    ) -> Effect {
        let armed = engine.phase() == Phase::Armed;
        let effect = engine.key(key, value, now, app);
        if armed && value == 1 && engine.phase() == Phase::Armed {
            self.unsupported = true;
        }
        effect
    }
}

fn discovery_result(result: Discovery, id: &str, timeout: &str) -> Value {
    let mut v = match result {
        Discovery::Found(key) => {
            let source = match key.0 {
                Source::Bluetooth => "bluetooth",
                Source::Infrared => "ir",
            };
            let button = name(key.1)
                .map(str::to_owned)
                .unwrap_or_else(|| format!("code_{}", key.1));
            json!({"ok":true, "code":key.1, "source":source, "button":button})
        }
        Discovery::Cancelled => json!({"ok":false,"error":"cancelled"}),
        Discovery::Timeout => json!({"ok":false,"error":timeout}),
    };
    v["requestId"] = json!(id);
    v["completedAt"] = json!(now());
    v
}

#[test]
fn discovery_distinguishes_busy_missing_and_unsupported_buttons() {
    let mut engine = Engine::new(Config::default(), Default::default());
    let mut capture = Capture::default();
    assert_eq!(capture.timeout(false), "timeout");
    capture.ir_busy = true;
    assert_eq!(capture.timeout(false), "ir_busy");
    assert_eq!(capture.timeout(true), "remote_missing");
    engine.discover(0, 12000);
    engine.tick(250);
    for value in [1, 0] {
        assert_eq!(
            capture.route(&mut engine, Key(Source::Bluetooth, 116), value, 300, None),
            Effect::Pass
        );
    }
    engine.tick(12000);
    let reply = discovery_result(engine.take_result().unwrap(), "id", capture.timeout(false));
    assert_eq!(reply["error"], "unsupported");
}

#[test]
fn mirrored_holds_repeats_and_double_taps_have_one_owner() {
    let ir = Key(Source::Infrared, 398);
    let bt = Key(Source::Bluetooth, 398);
    for (leader, mirror) in [(ir, bt), (bt, ir)] {
        let mut m = Mirrors::default();
        for (i, (a, b)) in [(leader, mirror), (mirror, leader)].into_iter().enumerate() {
            let at = i as u64 * 70;
            assert!(!m.duplicate(a, 1, at));
            assert!(m.duplicate(b, 1, at + 10));
            assert!(!m.duplicate(a, 0, at + 40));
            assert!(m.duplicate(b, 0, at + 50));
        }
        assert!(!m.duplicate(leader, 1, 200));
        assert!(m.duplicate(mirror, 1, 210));
        assert!(!m.duplicate(Key(mirror.0, 399), 1, 220));
        assert!(m.duplicate(mirror, 2, 1300));
        assert!(!m.duplicate(leader, 2, 1301));
        assert!(m.duplicate(mirror, 0, 1302));
        assert!(!m.duplicate(leader, 0, 1303));
    }
}

#[test]
fn delayed_mirrors_pair_once_and_expire_on_timeout_or_device_loss() {
    let mut m = Mirrors::default();
    let ir = Key(Source::Infrared, 412);
    let bt = Key(Source::Bluetooth, 412);
    for at in [0, 30] {
        assert!(!m.duplicate(ir, 1, at));
        assert!(!m.duplicate(ir, 0, at + 10));
    }
    for at in [50, 80] {
        assert!(m.duplicate(bt, 1, at));
        assert!(m.duplicate(bt, 0, at + 10));
    }
    assert!(!m.duplicate(ir, 1, 100));
    assert!(!m.duplicate(ir, 0, 120));
    assert!(!m.duplicate(bt, 1, 200));
    m.detach(bt.0);
    assert!(!m.duplicate(ir, 1, 210));
    assert!(m.duplicate(bt, 1, 220));
    m.detach(bt.0);
    assert!(!m.duplicate(bt, 1, 230));
}

fn control(socket: &UnixDatagram) -> io::Result<Option<String>> {
    let mut buf = [0; 160];
    match socket.recv(&mut buf) {
        Ok(n) => Ok(std::str::from_utf8(&buf[..n]).ok().map(str::to_owned)),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) =>
        {
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

fn input_error(error: magic_mapper_webos::Error) -> Box<dyn std::error::Error> {
    match error {
        magic_mapper_webos::Error::Io(io::ErrorKind::ResourceBusy) => {
            "Remote in use. Stop the other button mapper, then try again.".into()
        }
        other => other.into(),
    }
}

#[test]
fn busy_remote_explains_how_to_release_it() {
    use magic_mapper_webos::Error;
    assert!(
        input_error(Error::Io(io::ErrorKind::ResourceBusy))
            .to_string()
            .contains("Stop the other button mapper")
    );
    let denied = Error::Io(io::ErrorKind::PermissionDenied);
    assert_eq!(input_error(denied).to_string(), denied.to_string());
}

// Homebrew runs hooks serially. Let the controller return once the daemon
// can accept Stop, even if webOS has not registered its input nodes yet.
fn initial_input<T>(
    boot: bool,
    mut connect: impl FnMut() -> magic_mapper_webos::Result<T>,
    mut wait: impl FnMut(u32) -> Result<()>,
) -> Result<T> {
    use magic_mapper_webos::Error;
    for attempt in 0..=60 {
        match connect() {
            Ok(devices) => return Ok(devices),
            Err(Error::Missing | Error::Io(io::ErrorKind::NotFound)) if boot => {
                if attempt == 60 {
                    return Err(
                        "Remote unavailable after 60 seconds. Choose Start mapper to retry.".into(),
                    );
                }
                wait(attempt)?;
            }
            Err(error) => return Err(input_error(error)),
        }
    }
    unreachable!()
}

fn serve(store: &Store, socket: &UnixDatagram, tv: &Tv, boot: bool) -> Result<()> {
    let value = store.config()?;
    let settings = store.next_settings()?;
    let mut engine = Engine::new(Config::parse(&value)?, settings);
    let inputs = Inputs::from(settings);
    let mut foreground = None;
    let updates = Updates::default();
    let (tx, rx) = mpsc::sync_channel(16);
    let (replay, replay_rx) = mpsc::sync_channel(16);
    let (ask, queries) = mpsc::sync_channel(4);
    let mut filter = foreground::Filter::default();
    let luma_pending = AtomicBool::new(false);
    let (luma, luma_rx) = mpsc::sync_channel(1);
    let (network, network_rx) = mpsc::sync_channel(4);
    // Keep TV controls responsive during webhooks. A sequence always
    // stays on one worker so its actions retain configuration order.
    thread::scope(|scope| {
        scope.spawn(|| updates.persist(store, tv));
        scope.spawn(|| foreground::worker(tv, store.preview, queries));
        scope.spawn(|| actions(tv, store, rx, &updates));
        scope.spawn(|| actions(tv, store, replay_rx, &updates));
        scope.spawn(|| actions(tv, store, network_rx, &updates));
        scope.spawn(|| actions(tv, store, luma_rx, &updates));
        let result = (|| -> Result<()> {
            let enqueue = |effect: Effect| -> Result<()> {
                let (lane, ticket) = match worker(tv.major(), &effect) {
                    Worker::Replay => (&replay, None),
                    Worker::Ordinary => (&tx, None),
                    Worker::Network => (&network, None),
                    Worker::Luma => {
                        let Some(ticket) = LaunchTicket::acquire(&luma_pending) else {
                            return Ok(());
                        };
                        (&luma, Some(ticket))
                    }
                };
                match lane.try_send((Instant::now(), effect, ticket)) {
                    Err(TrySendError::Disconnected(_)) => {
                        return Err("Action worker stopped".into());
                    }
                    Err(TrySendError::Full(_)) => {
                        updates.skipped.fetch_add(1, Ordering::Relaxed);
                    }
                    Ok(()) => (),
                }

                Ok(())
            };
            let mut devices = if store.preview {
                None
            } else {
                Some(initial_input(
                    boot,
                    || Devices::connect(tv.major(), inputs),
                    |attempt| {
                        if attempt == 0 {
                            store.save(STATUS, &json!({"pid":std::process::id(),"active":false,"waitingForRemote":true}))?;
                        }
                        for _ in 0..10 {
                            if STOP.load(Ordering::Relaxed)
                                || control(socket)?.as_deref() == Some("stop")
                            {
                                return Err(magic_mapper_webos::Error::Cancelled.into());
                            }
                            thread::sleep(Duration::from_millis(100));
                        }
                        Ok(())
                    },
                )?)
            };
            let metadata: Value = serde_json::from_str(include_str!("../upstream.json"))?;
            let mut state = json!({"pid":std::process::id(),"active":true,"embedded":store.host_hook.is_some(),"exclusive":true,"version":env!("CARGO_PKG_VERSION"),
        "upstreamVersion":metadata["version"],"upstreamCommit":metadata["commit"],"configDigest":digest(&value),
        "inputDevice":devices.as_ref().and_then(|d|d.path(Source::Bluetooth)),
        "outputDevice":devices.as_ref().and_then(Devices::output_path)});
            let mut request = String::new();
            let mut capture = Capture::default();
            let start = Instant::now();
            let mut refresh = start;
            let mut phase = engine.phase();
            let mut mirrors = Mirrors::default();
            let mut retry = start;

            while !STOP.load(Ordering::Relaxed) {
                let time = start.elapsed().as_millis() as u64;
                let mut pending = None;
                let resolved = filter.poll();
                // Preview keys share the control socket. Leave the next datagram
                // queued while replaying a resolved key, just as evdev does.
                if (!store.preview || resolved.is_none())
                    && let Some(cmd) = control(socket)?
                {
                    if cmd == "stop" {
                        break;
                    }
                    if matches!(cmd.as_str(), "debug actions" | "debug off") {
                        *updates.debug_until.lock().unwrap() = (cmd == "debug actions")
                            .then(|| Instant::now() + Duration::from_secs(60));
                        refresh = Instant::now();
                    }
                    if let Some(id) = cmd.strip_prefix("discover ")
                        && id != request
                    {
                        request = id.to_owned();
                        capture.ir_busy = false;
                        capture.unsupported = false;
                        engine.discover(time, 12000);
                        refresh = Instant::now();
                    }
                    if store.preview {
                        if let Some(args) = cmd.strip_prefix("key ") {
                            let mut parts = args.split_whitespace();
                            if let (Some(key), Some(value)) = (
                                parts.next().and_then(|n| n.parse().ok()),
                                parts.next().and_then(|n| n.parse().ok()),
                            ) {
                                pending = Some(Event {
                                    source: if parts.next() == Some("ir") {
                                        Source::Infrared
                                    } else {
                                        Source::Bluetooth
                                    },
                                    bytes: magic_mapper_webos::input::key_event(key, value),
                                });
                            }
                        }
                        if let Some(id) = cmd.strip_prefix("foreground ") {
                            foreground = Some(id.to_owned());
                        }
                    }
                }
                let disconnected = devices.is_none() && !store.preview;
                if disconnected {
                    engine.expire_discovery();
                }
                engine.tick(time);
                let limit = filter.timer_limit(resolved.as_ref().map_or(time, |event| event.1));
                while let Some(effect) = engine.take_due(limit) {
                    enqueue(effect)?;
                }
                if let Some(result) = engine.take_result() {
                    let timeout = capture.timeout(disconnected);
                    updates.publish(1, discovery_result(result, &request, timeout));
                }
                if Instant::now() >= refresh || phase != engine.phase() {
                    if let Some(d) = devices.as_mut() {
                        capture.ir_busy = matches!(
                            d.reconnect_ir(inputs.infrared),
                            Err(magic_mapper_webos::Error::Io(io::ErrorKind::ResourceBusy))
                        );
                        state["irInputDevice"] = json!(d.path(Source::Infrared));
                        state["outputDevice"] = json!(d.output_path());
                    } else if store.preview && settings.ir_input_enabled {
                        state["irInputDevice"] = json!("preview");
                    } else {
                        for field in ["inputDevice", "outputDevice", "irInputDevice"] {
                            state[field] = Value::Null;
                        }
                    }
                    phase = engine.phase();
                    state["discovery"] = json!({"requestId":request,"phase":phase});
                    state["updatedAt"] = json!(now());
                    state["active"] = json!(store.preview || devices.is_some());
                    state["debugActions"] = json!(updates.debug_session(Instant::now()).is_some());
                    state["skippedActions"] = json!(updates.skipped.load(Ordering::Relaxed));
                    updates.publish(0, state.clone());
                    refresh = Instant::now() + Duration::from_secs(2);
                }
                let event = if let Some((event, _, _)) = &resolved {
                    *event
                } else if let Some(d) = devices.as_mut() {
                    let wait = if filter.waiting() { 5 } else { 40 };
                    match d.read(Duration::from_millis(wait)) {
                        Err(_) => {
                            for source in [Source::Bluetooth, Source::Infrared] {
                                filter.detach(source);
                                mirrors.detach(source);
                                engine.detach(source, time);
                            }
                            devices = None;
                            retry = Instant::now() + Duration::from_secs(1);
                            refresh = Instant::now();
                            continue;
                        }
                        Ok(Readout::Event(event)) => event,
                        Ok(Readout::Idle) => continue,
                        Ok(Readout::Detached(source)) => {
                            filter.detach(source);
                            mirrors.detach(source);
                            engine.detach(source, time);
                            refresh = Instant::now();
                            continue;
                        }
                    }
                } else if !store.preview {
                    if Instant::now() >= retry {
                        devices = Devices::connect(tv.major(), inputs).ok();
                        retry = Instant::now() + Duration::from_secs(1);
                        if let Some(d) = devices.as_ref() {
                            state["inputDevice"] = json!(d.path(Source::Bluetooth));
                            state["outputDevice"] = json!(d.output_path());
                            refresh = Instant::now();
                        }
                    }
                    thread::sleep(Duration::from_millis(40));
                    continue;
                } else if let Some(event) = pending.take() {
                    if event.source == Source::Infrared && inputs.infrared == Mode::Off {
                        continue;
                    }
                    event
                } else {
                    thread::sleep(Duration::from_millis(5));
                    continue;
                };
                if event.kind() == 0 && event.code() == 3 {
                    filter.detach(event.source);
                    mirrors.detach(event.source);
                    engine.detach(event.source, time);
                    continue;
                }
                let delayed = resolved.is_some();
                let effect = if let Some(key) = event.key() {
                    let pressed_at = start.elapsed().as_millis() as u64;
                    // A resolved app lookup is the same event a second time.
                    if !delayed
                        && inputs.infrared != Mode::Off
                        && mirrors.duplicate(key, event.value(), pressed_at)
                    {
                        continue;
                    }
                    // poll() can cross both the arming and timeout boundaries.
                    engine.tick(pressed_at);
                    if let Some((_, time, app)) = resolved {
                        // Only pre-arm downs need an app lookup. They cannot
                        // count as unsupported attempts in the new prompt.
                        engine.key(key, event.value(), time, app.as_deref())
                    } else if filter.defer(event, pressed_at, &engine, &ask, foreground.as_deref())
                    {
                        continue;
                    } else {
                        capture.route(&mut engine, key, event.value(), pressed_at, None)
                    }
                } else {
                    Effect::Pass
                };
                if event.kind() == 1 && event.value() == 1 {
                    *updates.button.lock().unwrap() =
                        Some((event.source, event.code(), matches!(effect, Effect::Pass)));
                }
                match effect {
                    Effect::Pass => {
                        if let Some(d) = devices.as_mut()
                            && (d.forward(event).is_err() ||
                            // Its original report was already forwarded while Luna was busy.
                            (delayed && d.forward(Event{source:event.source,bytes:[0;16]}).is_err()))
                        {
                            for source in [Source::Bluetooth, Source::Infrared] {
                                filter.detach(source);
                                mirrors.detach(source);
                                engine.detach(source, time);
                            }
                            devices = None;
                            retry = Instant::now() + Duration::from_secs(1);
                            refresh = Instant::now();
                        }
                    }
                    Effect::Suppress => {}
                    other => enqueue(other)?,
                }
            }
            Ok(())
        })();
        tv.stop();
        drop((tx, replay, network, luma, ask));
        result
    })
}

pub fn run(store: &Store, boot: bool) -> Result<Value> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut lock = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(store.path("daemon.lock"))?;
    if !lock.metadata()?.is_file() {
        return Err("Invalid daemon lock".into());
    }
    lock.try_lock().map_err(|_| "Mapper is already running")?;
    // Older standalone daemons leave the file empty. Never truncate another
    // owner's lock on open.
    if let Some(owner) = store.last_host()?
        && store.host_hook.as_ref() != Some(&owner)
        && store.hooks.join(owner).is_file()
    {
        return Err("Another launcher owns the mapper".into());
    }
    store.check_host()?;
    lock.set_len(0)?;
    if let Some(hook) = &store.host_hook {
        lock.write_all(hook.as_bytes())?;
    }
    // SAFETY: this handler only stores to a lock-free atomic flag.
    unsafe {
        libc::signal(libc::SIGTERM, stop as *const () as libc::sighandler_t);
        libc::signal(libc::SIGINT, stop as *const () as libc::sighandler_t);
    }
    // Request IDs belong to one daemon session. Discard its predecessor's
    // last reply before accepting a new discovery using the same ID.
    remove(&store.path(RESULT))?;
    let path = store.path(SOCKET);
    remove(&path)?;
    let socket = UnixDatagram::bind(&path)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    socket.set_nonblocking(true)?;
    let tv = if store.preview {
        Tv::new(10, Default::default())
    } else {
        Tv::detect(Default::default())?
    };
    log(
        store,
        &format!("Starting Magic Mapper on webOS {}", tv.major()),
    );
    let result = serve(store, &socket, &tv, boot);
    let error = result.err().map(|e| e.to_string());
    log(store, error.as_deref().unwrap_or("Stopped Magic Mapper"));
    let status = json!({"active":false,"pid":null,"error":error,"updatedAt":now()});
    store.save(STATUS, &status)?;
    remove(&path)?;
    if let Some(error) = error {
        return Err(error.into());
    }
    Ok(status)
}

#[test]
fn rapid_luma_launch_isolated_and_coalesced_until_completion() {
    use magic_mapper_webos::core::Action;
    let launch =
        |inputs: Value| Action::parse(&json!({"function":"launch_app","inputs":inputs})).unwrap();
    let plain = launch(json!({"app_id":"com.ecklf.luma"}));
    let regular = launch(json!({"app_id":"other"}));
    let deep = launch(json!({"app_id":"com.ecklf.luma","params":{"key":"value"}}));
    let pending = AtomicBool::new(false);
    let ticket = LaunchTicket::acquire(&pending).unwrap();
    let effect = Effect::Launch(vec![plain.clone()]);
    assert_eq!(worker(10, &effect), Worker::Luma);
    assert_eq!(worker(11, &effect), Worker::Ordinary);
    assert!(LaunchTicket::acquire(&pending).is_none());
    for list in [vec![deep], vec![regular.clone()], vec![plain, regular]] {
        assert_eq!(worker(10, &Effect::Launch(list)), Worker::Ordinary);
    }
    drop(ticket);
    assert!(LaunchTicket::acquire(&pending).is_some());
}

#[test]
fn default_taps_do_not_wait_for_ordinary_actions() {
    use magic_mapper_webos::core::{Key, Settings};
    let config =
        Config::parse(&json!({"ok":{"long":"disabled"},"red":{"function":"show_display_info"}}))
            .unwrap();
    let mut engine = Engine::new(config, Settings::default());
    let mut tap = |code| {
        let key = Key(Source::Bluetooth, code);
        assert_eq!(engine.key(key, 1, 1, None), Effect::Suppress);
        engine.key(key, 0, 20, None)
    };
    let display = tap(398);
    let replay = tap(28);
    assert_ne!(worker(10, &display), worker(10, &replay));
}

#[test]
fn boot_waits_only_for_missing_input_and_can_be_stopped() {
    use magic_mapper_webos::Error;
    let mut attempts = 0;
    let connected = initial_input(
        true,
        || {
            attempts += 1;
            match attempts {
                1..=10 => Err(Error::Missing),
                11 => Err(Error::Io(io::ErrorKind::NotFound)),
                _ => Ok("connected"),
            }
        },
        |_| Ok(()),
    )
    .unwrap();
    assert_eq!((attempts, connected), (12, "connected"));

    for (boot, error) in [
        (false, Error::Missing),
        (true, Error::Io(io::ErrorKind::ResourceBusy)),
        (true, Error::Io(io::ErrorKind::PermissionDenied)),
    ] {
        let result = initial_input::<()>(boot, || Err(error), |_| panic!("unexpected retry"));
        assert_eq!(
            result.unwrap_err().to_string(),
            input_error(error).to_string()
        );
    }
    let mut waits = 0;
    let timeout = initial_input::<()>(
        true,
        || Err(Error::Missing),
        |_| {
            waits += 1;
            Ok(())
        },
    );
    assert!(timeout.unwrap_err().to_string().contains("60 seconds"));
    assert_eq!(waits, 60);
    let cancel = initial_input::<()>(
        true,
        || Err(Error::Missing),
        |_| Err(Error::Cancelled.into()),
    );
    assert_eq!(
        cancel.unwrap_err().to_string(),
        Error::Cancelled.to_string()
    );
}

#[test]
fn action_logs_coalesce_while_storage_is_busy() {
    let updates = Updates::default();
    for _ in 0..1000 {
        updates.completed("screen_off", Err("Operation timed out".into()));
        updates.completed("disabled", Ok(()));
    }
    assert_eq!(
        updates.action.lock().unwrap().take().as_deref(),
        Some("Action screen_off failed. Operation timed out")
    );
    updates.completed("screen_off", Ok(()));
    assert_eq!(
        updates.action.lock().unwrap().take().as_deref(),
        Some("Action screen_off completed")
    );
}

#[test]
fn action_details_expire_and_do_not_replay() {
    let updates = Updates::default();
    let tv = Tv::new(4, Default::default());
    let now = Instant::now();
    assert_eq!(updates.debug_session(now), None);
    let end = now + Duration::from_secs(60);
    *updates.debug_until.lock().unwrap() = Some(end);
    assert_eq!(updates.debug_session(now), Some(end));
    assert_eq!(updates.debug_session(end), None);
    let mut calls = 0;
    let result = updates.run_action(&tv, |_| {
        calls += 1;
        *updates.debug_until.lock().unwrap() = None;
        Err(magic_mapper_webos::Error::Deadline)
    });
    assert_eq!(calls, 1);
    assert_eq!(result.unwrap_err(), "Operation timed out");
}

#[test]
#[cfg(not(target_arch = "arm"))]
fn only_an_active_session_includes_luna_details() {
    // Desktop CI has no Luna client. Exercise a real failed spawn without
    // changing the production executable path or sending a TV command.
    if std::path::Path::new("/usr/bin/luna-send").exists() {
        return;
    }
    let tv = Tv::new(4, Default::default());
    let updates = Updates::default();
    let fail = |tv: &Tv| tv.luna("service/method", json!({})).map(|_| ());
    let plain = updates.run_action(&tv, fail).unwrap_err();
    assert!(!plain.contains("service/method"));
    *updates.debug_until.lock().unwrap() = Some(Instant::now() + Duration::from_secs(60));
    let detail = updates.run_action(&tv, fail).unwrap_err();
    assert!(detail.contains("webOS 4, -n 1, service/method"));
    let stopped = updates.run_action(&tv, |tv| {
        let reply = fail(tv);
        *updates.debug_until.lock().unwrap() = None;
        reply
    });
    assert_eq!(stopped.unwrap_err(), plain);
}
