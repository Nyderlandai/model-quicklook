//! Keep directory I/O and save detection off the render thread.
use eframe::egui::Context;
use model_preview::import;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant, SystemTime},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Stamp(u64, SystemTime);

pub(super) fn stamp(path: &Path) -> Option<Stamp> {
    let m = fs::metadata(path).ok()?;
    m.is_file().then_some(Stamp(m.len(), m.modified().ok()?))
}

fn sort_key(path: &Path) -> String {
    // Numeric runs sort by significant length, then digits. No integer overflow.
    let name = super::file_name(path).to_lowercase();
    let mut chars = name.chars().peekable();
    let mut key = String::with_capacity(name.len());
    while let Some(c) = chars.next() {
        key.push(if c.is_ascii_digit() { '0' } else { c });
        if c.is_ascii_digit() {
            let mut digits = c.to_string();
            while chars.peek().is_some_and(char::is_ascii_digit) {
                digits.push(chars.next().unwrap());
            }
            let significant = digits.trim_start_matches('0');
            key.push(char::from_u32(significant.len() as u32).unwrap_or(char::MAX));
            key.push_str(significant);
        }
    }
    key
}

fn list(path: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    if let Some(dir) = path.parent()
        && let Ok(entries) = fs::read_dir(dir)
    {
        for entry in entries.flatten() {
            let file = entry.path();
            if import::is_model(&file) && entry.file_type().is_ok_and(|t| t.is_file()) {
                files.push(file);
            }
        }
    }
    if !files.iter().any(|f| f == path) {
        if let Some(file) = files
            .iter_mut()
            .find(|f| f.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
        {
            *file = path.into();
        } else {
            files.push(path.into());
        }
    }
    files.sort_by_cached_key(|f| sort_key(f));
    files
}

#[derive(Default)]
struct Changes {
    confirmed: Option<Stamp>,
    candidate: Option<Stamp>,
}

impl Changes {
    // Exporters often truncate, write, and rename. Require two stable observations.
    fn update(&mut self, next: Option<Stamp>) -> bool {
        if next == self.confirmed || next.is_none() || next.is_some_and(|s| s.0 == 0) {
            self.candidate = None;
            return false;
        }
        if self.candidate == next {
            self.confirmed = next;
            self.candidate = None;
            return true;
        }
        self.candidate = next;
        false
    }
}

struct Scan {
    serial: u64,
    path: PathBuf,
    list: bool,
    watch: bool,
}
enum Event {
    Files(u64, Vec<PathBuf>),
    Changed(u64),
}

fn worker(input: mpsc::Receiver<Scan>, output: mpsc::Sender<Event>, ctx: Context) {
    let mut next = input.recv();
    while let Ok(mut task) = next {
        for newer in input.try_iter() {
            task = newer;
        }
        let mut changes = Changes {
            confirmed: stamp(&task.path),
            ..Default::default()
        };
        if task.list {
            let files = list(&task.path);
            if output.send(Event::Files(task.serial, files)).is_err() {
                return;
            }
            ctx.request_repaint();
        }
        if !task.watch {
            next = input.recv();
            continue;
        }
        loop {
            match input.recv_timeout(Duration::from_millis(450)) {
                Ok(task) => {
                    next = Ok(task);
                    break;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if changes.update(stamp(&task.path)) {
                        if output.send(Event::Changed(task.serial)).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                }
            }
        }
    }
}

pub(super) struct Browser {
    pub files: Vec<PathBuf>,
    pub index: usize,
    pub companions: Vec<PathBuf>,
    pub watch: bool,
    scanning: bool,
    serial: u64,
    queued_steps: isize,
    pending: Option<(Instant, bool)>,
    last_step: Option<Instant>,
    tx: mpsc::Sender<Scan>,
    rx: mpsc::Receiver<Event>,
}

impl Browser {
    pub fn new(ctx: Context) -> anyhow::Result<Self> {
        let (tx, input) = mpsc::channel();
        let (output, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("model-folder".into())
            .spawn(move || worker(input, output, ctx))?;
        Ok(Self {
            files: Vec::new(),
            index: 0,
            companions: Vec::new(),
            watch: false,
            scanning: false,
            serial: 0,
            queued_steps: 0,
            pending: None,
            last_step: None,
            tx,
            rx,
        })
    }

    pub fn path(&self) -> Option<&Path> {
        self.files.get(self.index).map(PathBuf::as_path)
    }

    pub fn open(&mut self, paths: Vec<PathBuf>, browse: bool) -> bool {
        let (mut files, companions): (Vec<_>, Vec<_>) = paths
            .into_iter()
            .map(|p| std::path::absolute(&p).unwrap_or(p))
            .partition(|p| import::is_model(p));
        if files.is_empty() {
            return false;
        }
        let mut seen = std::collections::HashSet::new();
        files.retain(|file| seen.insert(file.clone()));
        self.files = files;
        self.index = 0;
        self.pending = None;
        self.queued_steps = 0;
        self.last_step = None;
        self.companions = companions;
        self.scan(browse && self.files.len() == 1);
        true
    }

    fn scan(&mut self, list: bool) {
        self.serial = self.serial.wrapping_add(1);
        self.scanning = list;
        if let Some(path) = self.path() {
            let _ = self.tx.send(Scan {
                serial: self.serial,
                path: path.to_owned(),
                list,
                watch: self.watch,
            });
        }
    }

    pub fn set_watch(&mut self, enabled: bool) {
        if self.watch != enabled {
            self.watch = enabled;
            self.scan(self.scanning);
        }
    }

    pub fn neighbors(&self) -> Vec<PathBuf> {
        [self.index + 1, self.index.wrapping_sub(1)]
            .into_iter()
            .filter_map(|i| self.files.get(i).cloned())
            .collect()
    }

    pub fn step(&mut self, delta: isize, keep: bool) {
        if self.scanning {
            self.queued_steps = self.queued_steps.saturating_add(delta);
            self.pending = Some((Instant::now(), keep));
            return;
        }
        let index = self
            .index
            .saturating_add_signed(delta)
            .min(self.files.len().saturating_sub(1));
        self.choose(index, keep);
    }

    pub fn choose(&mut self, index: usize, keep: bool) {
        if index >= self.files.len() || index == self.index {
            return;
        }
        self.index = index;
        self.scan(false);
        // Coalesce keyboard auto-repeat before starting any expensive work.
        let now = Instant::now();
        let repeated = self
            .last_step
            .is_some_and(|t| now.duration_since(t) < Duration::from_millis(155));
        self.last_step = Some(now);
        self.pending = Some((
            if repeated {
                now + Duration::from_millis(64)
            } else {
                now
            },
            keep,
        ));
    }

    pub fn scanning(&self) -> bool {
        self.scanning
    }

    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn poll(&mut self, ctx: &Context) -> Option<(bool, bool)> {
        let mut reload = false;
        while let Ok(message) = self.rx.try_recv() {
            match message {
                Event::Files(id, files) if id == self.serial => {
                    self.scanning = false;
                    self.index = files
                        .iter()
                        .position(|p| Some(p.as_path()) == self.path())
                        .unwrap_or(0);
                    self.files = files;
                    if let Some((_, keep)) = self.pending.take() {
                        let steps = std::mem::take(&mut self.queued_steps);
                        self.step(steps, keep);
                    }
                }
                Event::Changed(id) if id == self.serial && self.watch => reload = true,
                _ => {}
            }
        }
        if let Some((when, keep)) = self.pending {
            if self.scanning {
                return None;
            }
            let delay = when.saturating_duration_since(Instant::now());
            if delay.is_zero() {
                self.pending = None;
                return Some((keep, false));
            }
            ctx.request_repaint_after(delay);
        } else if reload {
            return Some((true, true));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::UNIX_EPOCH;

    #[test]
    fn folder_scan_skips_sidecars_and_replays_keys_during_scan() {
        let root = std::env::temp_dir().join(format!("mq-sort-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        for f in [
            "Box 10.OBJ",
            "box 2.glb",
            "box 1.PLY",
            "box 2.mtl",
            "cover.png",
            "box 1000000000000000000000000.stl",
        ] {
            fs::write(root.join(f), b"test").unwrap();
        }
        fs::create_dir(root.join("box 0.obj")).unwrap();
        let ctx = Context::default();
        let mut b = Browser::new(ctx.clone()).unwrap();
        assert!(b.open(vec![root.join("box 2.glb")], true));
        b.step(1, true);
        let end = Instant::now() + Duration::from_secs(4);
        while b.scanning() {
            let movement = b.poll(&ctx);
            if !b.scanning() {
                assert_eq!(movement, Some((true, false)));
                break;
            }
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(b.files.len(), 4);
        assert_eq!(b.index, 2);
        assert_eq!(b.path(), Some(root.join("Box 10.OBJ").as_path()));
        assert_eq!(
            b.neighbors(),
            [
                root.join("box 1000000000000000000000000.stl"),
                root.join("box 2.glb")
            ]
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn explicit_selection_keeps_its_order_and_coalesces_repeats() {
        let ctx = Context::default();
        let mut b = Browser::new(ctx.clone()).unwrap();
        assert!(
            b.open(
                ["C.obj", "paint.mtl", "A.obj", "B.obj", "C.obj"]
                    .map(PathBuf::from)
                    .to_vec(),
                true
            )
        );
        assert_eq!(b.files.len(), 3);
        assert_eq!(b.companions.len(), 1);
        assert!(!b.scanning());
        b.step(-1, false);
        assert!(!b.pending());
        b.step(1, false);
        assert_eq!(b.poll(&ctx), Some((false, false)));
        b.step(-1, false);
        b.step(20, true);
        assert!(b.path().unwrap().ends_with("B.obj"));
        assert_eq!(b.neighbors().len(), 1);
        assert!(b.poll(&ctx).is_none());
        b.pending.as_mut().unwrap().0 = Instant::now();
        assert_eq!(b.poll(&ctx), Some((true, false)));
        assert!(!b.pending());
        assert!(!b.open(vec!["unused.mtl".into()], true));
        assert!(b.path().unwrap().ends_with("B.obj"));
    }

    #[test]
    fn watch_debounces_intermediate_saves_and_replacements() {
        let mut check = Changes {
            confirmed: Some(Stamp(1, UNIX_EPOCH)),
            ..Default::default()
        };
        for size in [2, 0, 0, 4, 5] {
            assert!(!check.update(Some(Stamp(size, UNIX_EPOCH))));
        }
        assert!(!check.update(None));
        let final_file = Some(Stamp(5, UNIX_EPOCH + Duration::from_secs(1)));
        assert!(!check.update(final_file));
        assert!(check.update(final_file));
        assert!(!check.update(final_file));
        assert!(!check.update(Some(Stamp(5, UNIX_EPOCH))));
        assert!(check.update(Some(Stamp(5, UNIX_EPOCH))));
    }
}
