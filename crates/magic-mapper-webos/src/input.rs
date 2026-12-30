use crate::{Error, Result};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

pub const MAGIC: &str = "LGE M-RCU - Builtin [0]";
pub const IR: &str = "LGE RCU";
const FIRST: &str = "LGE M-RCU - Builtin [1]";
const SECOND: &str = "LGE M-RCU - Builtin [2]";

fn node(root: &Path, device: &str) -> Result<PathBuf> {
    for entry in fs::read_dir(root.join("sys/class/input"))?.flatten() {
        let name = entry.file_name();
        if let Some(n) = name.to_str().and_then(|s| s.strip_prefix("event"))
            && !n.is_empty()
            && n.bytes().all(|c| c.is_ascii_digit())
            && fs::read_to_string(entry.path().join("device/name"))
                .is_ok_and(|s| s.trim() == device)
        {
            return Ok(root.join("dev/input").join(name));
        }
    }
    Err(Error::Missing)
}

fn open(root: &Path, name: &str, output: bool) -> Result<(fs::File, PathBuf)> {
    let path = node(root, name)?;
    let fd = fs::OpenOptions::new()
        .read(!output)
        .write(output)
        .open(&path)?;
    // Hotplug can reuse the event number between discovery and open.
    if node(root, name)? != path {
        return Err(Error::Missing);
    }
    Ok((fd, path))
}

fn output(root: &Path, major: u32) -> Result<(fs::File, PathBuf)> {
    // Replaying Back via [2] on internal webOS 10+ exits the foreground app.
    if major >= 10 {
        open(root, FIRST, true)
    } else {
        open(root, SECOND, true).or_else(|_| open(root, FIRST, true))
    }
}

pub fn key_event(code: u16, value: i32) -> [u8; 16] {
    let mut event = [0; 16];
    event[8] = 1;
    event[10..12].copy_from_slice(&code.to_le_bytes());
    event[12..].copy_from_slice(&value.to_le_bytes());
    event
}

pub fn press(major: u32, code: u16) -> Result<()> {
    let (mut out, _) = output(Path::new("/"), major)?;
    let events = [key_event(code, 1), [0; 16], key_event(code, 0), [0; 16]];
    out.write_all(&events.concat())?;
    Ok(())
}

use crate::core::{Key, Settings, Source};
use std::{
    collections::BTreeSet,
    io::{self, Read},
    os::fd::AsRawFd,
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Off,
    Observe,
    Replace,
}

#[derive(Clone, Copy, Debug)]
pub struct Inputs {
    pub bluetooth: Mode,
    pub infrared: Mode,
}

impl From<Settings> for Inputs {
    fn from(settings: Settings) -> Self {
        Self {
            bluetooth: Mode::Replace,
            infrared: if !settings.ir_input_enabled {
                Mode::Off
            } else if settings.ir_exclusive_mode {
                Mode::Replace
            } else {
                Mode::Observe
            },
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Event {
    pub source: Source,
    pub bytes: [u8; 16],
}

impl Event {
    // All supported TVs use the Linux ARM32 timeval layout.
    pub fn kind(self) -> u16 {
        u16::from_le_bytes([self.bytes[8], self.bytes[9]])
    }
    pub fn code(self) -> u16 {
        u16::from_le_bytes([self.bytes[10], self.bytes[11]])
    }
    pub fn value(self) -> i32 {
        i32::from_le_bytes(self.bytes[12..].try_into().unwrap())
    }
    pub fn timestamp_us(self) -> i64 {
        let seconds = i32::from_le_bytes(self.bytes[..4].try_into().unwrap());
        let micros = i32::from_le_bytes(self.bytes[4..8].try_into().unwrap());
        i64::from(seconds) * 1_000_000 + i64::from(micros)
    }
    pub fn key(self) -> Option<Key> {
        (self.kind() == 1).then(|| Key(self.source, self.code()))
    }
}

struct Reader {
    source: Source,
    mode: Mode,
    file: fs::File,
    path: PathBuf,
}

struct Replay {
    file: fs::File,
    path: PathBuf,
    pressed: BTreeSet<Key>,
    needs_report: bool,
}

impl Replay {
    fn send(&mut self, event: Event) -> Result<()> {
        // Both readers replay into one logical device. The last owner
        // releases the logical key, even when the two releases interleave.
        if let Some(key) = event.key()
            && matches!(event.value(), 0 | 1)
            && self.pressed.iter().any(|k| k.1 == key.1 && *k != key)
        {
            if event.value() == 1 {
                self.pressed.insert(key);
            } else {
                self.pressed.remove(&key);
            }
            return Ok(());
        }
        self.file.write_all(&event.bytes)?;
        self.needs_report = event.kind() != 0 || event.code() != 0;
        if let Some(key) = event.key() {
            match event.value() {
                1 => {
                    self.pressed.insert(key);
                }
                0 => {
                    self.pressed.remove(&key);
                }
                _ => {}
            }
        }
        Ok(())
    }

    // Evdev retains key state after a writer closes. On loss, release
    // outstanding presses and flush even a last key-up missing SYN_REPORT.
    fn release(&mut self, source: Option<Source>) -> Result<()> {
        let lost: Vec<_> = self
            .pressed
            .iter()
            .copied()
            .filter(|k| source.is_none_or(|s| s == k.0))
            .collect();
        for key in lost {
            if !self.pressed.iter().any(|k| k.1 == key.1 && *k != key) {
                self.file.write_all(&key_event(key.1, 0))?;
                self.needs_report = true;
            }
            self.pressed.remove(&key);
        }
        if self.needs_report {
            self.file.write_all(&[0; 16])?;
            self.needs_report = false;
        }
        Ok(())
    }
}

impl Drop for Replay {
    fn drop(&mut self) {
        let _ = self.release(None);
    }
}

#[cfg(all(target_os = "linux", target_arch = "arm"))]
pub fn grab(file: &fs::File) -> Result<()> {
    // SAFETY: Linux ARM _IOW('E', 0x90, int) with a nonzero argument
    // acquires the opened device. Dropping this file releases the grab.
    if unsafe {
        libc::ioctl(
            file.as_raw_fd(),
            0x40044590 as libc::c_ulong,
            1 as libc::c_int,
        )
    } == -1
    {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}

#[cfg(not(all(target_os = "linux", target_arch = "arm")))]
pub fn grab(_: &fs::File) -> Result<()> {
    Err(Error::Missing)
}

pub struct Devices {
    root: PathBuf,
    major: u32,
    readers: Vec<Reader>,
    replay: Option<Replay>,
    next: usize,
}

#[derive(Debug)]
pub enum Readout {
    Idle,
    Event(Event),
    Detached(Source),
}

fn reader(
    root: &Path,
    source: Source,
    mode: Mode,
    mut acquire: impl FnMut(&fs::File) -> Result<()>,
) -> Result<Reader> {
    let name = match source {
        Source::Bluetooth => MAGIC,
        Source::Infrared => IR,
    };
    let (file, path) = open(root, name, false)?;
    if mode == Mode::Replace {
        acquire(&file)?;
    }
    Ok(Reader {
        file,
        path,
        source,
        mode,
    })
}

impl Devices {
    pub fn connect(major: u32, inputs: Inputs) -> Result<Self> {
        Self::at(Path::new("/"), major, inputs, grab)
    }
    /// Resolve device paths relative to a system root and acquire exclusive readers.
    pub fn at(
        root: &Path,
        major: u32,
        inputs: Inputs,
        mut acquire: impl FnMut(&fs::File) -> Result<()>,
    ) -> Result<Self> {
        // Never take exclusive input until the passthrough device is open.
        let replay = if [inputs.bluetooth, inputs.infrared].contains(&Mode::Replace) {
            let (file, path) = output(root, major)?;
            Some(Replay {
                file,
                path,
                pressed: BTreeSet::new(),
                needs_report: false,
            })
        } else {
            None
        };
        let mut readers = vec![];
        if inputs.bluetooth != Mode::Off {
            readers.push(reader(
                root,
                Source::Bluetooth,
                inputs.bluetooth,
                &mut acquire,
            )?);
        }
        if inputs.infrared != Mode::Off {
            match reader(root, Source::Infrared, inputs.infrared, acquire) {
                Ok(ir) => readers.push(ir),
                Err(e) if readers.is_empty() => return Err(e),
                Err(_) => {} // Optional IR must not bring down Bluetooth.
            }
        }
        if readers.is_empty() {
            return Err(Error::Missing);
        }
        Ok(Self {
            root: root.to_owned(),
            major,
            readers,
            replay,
            next: 0,
        })
    }

    pub fn reconnect_ir(&mut self, mode: Mode) -> Result<()> {
        self.reconnect_ir_with(mode, grab)
    }

    pub fn reconnect_ir_with(
        &mut self,
        mode: Mode,
        acquire: impl FnMut(&fs::File) -> Result<()>,
    ) -> Result<()> {
        if mode == Mode::Off || self.path(Source::Infrared).is_some() {
            return Ok(());
        }
        if mode == Mode::Replace && self.replay.is_none() {
            return Err(Error::Missing);
        }
        self.readers
            .push(reader(&self.root, Source::Infrared, mode, acquire)?);
        Ok(())
    }

    pub fn path(&self, source: Source) -> Option<&Path> {
        self.readers
            .iter()
            .find(|r| r.source == source)
            .map(|r| r.path.as_path())
    }
    pub fn output_path(&self) -> Option<&Path> {
        self.replay.as_ref().map(|r| r.path.as_path())
    }
    pub fn forward(&mut self, event: Event) -> Result<()> {
        if self
            .readers
            .iter()
            .any(|r| r.source == event.source && r.mode == Mode::Replace)
        {
            let out = self.replay.as_mut().ok_or(Error::Missing)?;
            if out.send(event).is_err() {
                // A device can be renumbered while the remote is paired.
                (out.file, out.path) = output(&self.root, self.major)?;
                out.send(event)?;
            }
        }
        Ok(())
    }

    pub fn read(&mut self, wait: Duration) -> Result<Readout> {
        let mut polls = [libc::pollfd {
            fd: -1,
            events: libc::POLLIN,
            revents: 0,
        }; 2];
        for (p, r) in polls.iter_mut().zip(&self.readers) {
            p.fd = r.file.as_raw_fd();
        }
        // SAFETY: the two poll slots are writable and the files live through the call.
        let count = unsafe {
            libc::poll(
                polls.as_mut_ptr(),
                polls.len() as _,
                wait.as_millis().min(i32::MAX as u128) as i32,
            )
        };
        if count < 0 {
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error.into());
            }
        }
        if count <= 0 {
            return Ok(Readout::Idle);
        }
        for offset in 0..self.readers.len() {
            let i = (self.next + offset) % self.readers.len();
            if polls[i].revents == 0 {
                continue;
            }
            self.next = i + 1;
            let source = self.readers[i].source;
            let mut event = Event {
                source,
                bytes: [0; 16],
            };
            // An unbuffered read keeps poll and the kernel's queue in sync.
            let error = if polls[i].revents & libc::POLLIN == 0 {
                Error::Missing
            } else if let Err(e) = self.readers[i].file.read_exact(&mut event.bytes) {
                e.into()
            } else if event.kind() == 0
                && event.code() == 3
                && self.readers[i].mode == Mode::Replace
            {
                Error::Io(io::ErrorKind::Other)
            } else {
                return Ok(Readout::Event(event));
            };
            // Disconnect or SYN_DROPPED. Never continue from unknown key state.
            self.readers.remove(i);
            if let Some(out) = &mut self.replay {
                out.release(Some(source))?;
            }
            if self.readers.is_empty() || source == Source::Bluetooth {
                return Err(error);
            }
            return Ok(Readout::Detached(source));
        }
        Ok(Readout::Idle)
    }
}

#[cfg(test)]
fn test_devices(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("mapper-{name}-{}", std::process::id()));
    fs::create_dir_all(root.join("dev/input")).unwrap();
    for (n, name) in [MAGIC, IR, FIRST, SECOND].iter().enumerate() {
        let dir = root.join(format!("sys/class/input/event{n}/device"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("name"), name).unwrap();
        fs::write(root.join(format!("dev/input/event{n}")), []).unwrap();
    }
    root
}

#[test]
fn unmapped_ir_energy_saving_keeps_both_edges_and_sync_reports() {
    use crate::core::{Config, Effect, Engine};
    let settings = Settings {
        ir_input_enabled: true,
        ..Default::default()
    };
    let mappings = serde_json::json!({
        "back": {"long": {
            "function": "launch_app",
            "inputs": {"app_id": "com.ecklf.luma", "params": {"lumaSwitcher": true}}
        }}
    });
    let mut engine = Engine::new(Config::parse(&mappings).unwrap(), settings);
    let root = test_devices("ir-energy-saving");
    let mut devices = Devices::at(&root, 11, settings.into(), |_| Ok(())).unwrap();
    // The fixture verifies bytes sent to Builtin [1]. Only a TV can tell us
    // whether that device advertises the same key as the infrared receiver.
    let events = [key_event(897, 1), [0; 16], key_event(897, 0), [0; 16]];
    for (i, bytes) in events.iter().copied().enumerate() {
        let event = Event {
            source: Source::Infrared,
            bytes,
        };
        if let Some(key) = event.key() {
            assert_eq!(
                engine.key(key, event.value(), 1000 + i as u64 * 40, None),
                Effect::Pass
            );
        }
        devices.forward(event).unwrap();
    }
    assert_eq!(
        fs::read(root.join("dev/input/event2")).unwrap(),
        events.concat()
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn busy_or_missing_ir_recovers_without_releasing_bluetooth() {
    let root = test_devices("optional-ir");
    let inputs = Inputs {
        bluetooth: Mode::Replace,
        infrared: Mode::Replace,
    };
    let busy = Error::Io(io::ErrorKind::ResourceBusy);
    let mut acquired = false;
    let mut devices = Devices::at(&root, 10, inputs, |_| {
        if std::mem::replace(&mut acquired, true) {
            Err(busy)
        } else {
            Ok(())
        }
    })
    .unwrap();
    assert!(devices.path(Source::Infrared).is_none());
    devices
        .forward(Event {
            source: Source::Bluetooth,
            bytes: key_event(114, 1),
        })
        .unwrap();
    assert_eq!(
        devices.reconnect_ir_with(Mode::Replace, |_| Err(busy)),
        Err(busy)
    );
    let name = root.join("sys/class/input/event1/device/name");
    fs::remove_file(&name).unwrap();
    assert_eq!(
        devices.reconnect_ir_with(Mode::Replace, |_| Ok(())),
        Err(Error::Missing)
    );
    fs::write(name, IR).unwrap();
    devices
        .reconnect_ir_with(Mode::Replace, |_| Ok(()))
        .unwrap();
    devices
        .reconnect_ir_with(Mode::Replace, |_| panic!("already grabbed"))
        .unwrap();
    assert!(devices.path(Source::Infrared).is_some());
    assert!(devices.path(Source::Bluetooth).is_some());
    devices
        .forward(Event {
            source: Source::Bluetooth,
            bytes: key_event(114, 0),
        })
        .unwrap();
    assert_eq!(
        fs::read(root.join("dev/input/event2")).unwrap(),
        [key_event(114, 1), key_event(114, 0)].concat()
    );
    drop(devices);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn shared_key_stays_down_until_last_release_and_reopens_output() {
    let root = test_devices("input");
    let inputs = Inputs {
        bluetooth: Mode::Replace,
        infrared: Mode::Replace,
    };
    let mut devices = Devices::at(&root, 10, inputs, |_| Ok(())).unwrap();
    let path = root.join("dev/input/event2");
    // Make the initial output unwritable without invalidating the replacement.
    devices.replay.as_mut().unwrap().file = fs::File::open(&path).unwrap();
    let key = |source, value| Event {
        source,
        bytes: key_event(115, value),
    };
    devices.forward(key(Source::Bluetooth, 1)).unwrap();
    devices.forward(key(Source::Infrared, 1)).unwrap();
    devices.forward(key(Source::Bluetooth, 0)).unwrap();
    assert_eq!(fs::read(&path).unwrap(), key_event(115, 1));
    drop(devices);
    assert_eq!(
        fs::read(&path).unwrap(),
        [key_event(115, 1), key_event(115, 0), [0; 16]].concat()
    );
    let mut devices = Devices::at(
        &root,
        9,
        Inputs {
            infrared: Mode::Observe,
            ..inputs
        },
        |_| Ok(()),
    )
    .unwrap();
    devices.forward(key(Source::Infrared, 1)).unwrap();
    assert_eq!(
        devices.output_path(),
        Some(root.join("dev/input/event3").as_path())
    );
    drop(devices);
    assert!(fs::read(root.join("dev/input/event3")).unwrap().is_empty());
    fs::remove_dir_all(root).unwrap();
}
