//! One low-priority reader, at most two neighbours. Never open sidecars speculatively.
use super::browse::{Stamp, stamp};
use model_preview::{import, model::Model};
use std::{
    collections::HashMap,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
};

const MAX_FILE: usize = 24 * 1024 * 1024;
const MAX_ENTRY: usize = 48 * 1024 * 1024;

pub(super) enum Data {
    File(Vec<u8>),
    Mesh(Box<Model>, Vec<import::PendingImage>),
}

#[derive(Default)]
pub(super) struct Store(HashMap<PathBuf, (Stamp, Data)>);

impl Store {
    pub fn take(&mut self, path: &Path, modified: Option<Stamp>) -> Option<Data> {
        self.0
            .remove(path)
            .filter(|(old, _)| Some(*old) == modified)
            .map(|(_, data)| data)
    }
}

pub(super) fn local_file(path: &Path) -> bool {
    // Skip network shares, cloud placeholders and reparse points.
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if path.to_string_lossy().starts_with(r"\\")
            || !std::fs::symlink_metadata(path)
                .is_ok_and(|m| m.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000) == 0)
        {
            return false;
        }
    }
    #[cfg(not(windows))]
    let _ = path;
    true
}

fn cost(model: &Model, images: &Vec<import::PendingImage>) -> usize {
    fn storage<T>(values: &Vec<T>) -> usize {
        values.capacity() * size_of::<T>()
    }
    let mut bytes = size_of::<Model>()
        + storage(images)
        + storage(&model.meshes)
        + storage(&model.materials)
        + storage(&model.nodes)
        + storage(&model.order)
        + storage(&model.textures)
        + storage(&model.clips)
        + storage(&model.warnings)
        + storage(&model.missing_textures);
    for m in &model.meshes {
        bytes += storage(&m.vertices) + storage(&m.indices) + storage(&m.joints);
    }
    for clip in &model.clips {
        bytes += clip.name.capacity() + storage(&clip.tracks);
        for t in &clip.tracks {
            bytes += storage(&t.times) + storage(&t.values);
        }
    }
    for image in images {
        bytes += image.name.capacity() + storage(&image.bytes);
    }
    for missing in &model.missing_textures {
        bytes += missing.name.capacity() + missing.problem.capacity();
    }
    bytes + model.warnings.iter().map(String::capacity).sum::<usize>()
}

fn read(path: &Path) -> Option<(Stamp, Data)> {
    if !local_file(path) {
        return None;
    }
    let stamp0 = stamp(path)?;
    let file = File::open(path).ok()?;
    let size = usize::try_from(file.metadata().ok()?.len()).ok()?;
    if size > MAX_FILE || size == 0 {
        return None;
    }
    let mut data = Vec::with_capacity(size);
    file.take(size as u64).read_to_end(&mut data).ok()?;
    if data.len() != size || stamp(path) != Some(stamp0) {
        return None;
    }
    // Preparse bounded, self-contained meshes. Other scenes retain their encoded
    // bytes so a subsequent open resolves the current textures/MTL/sidecars.
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if (ext == "glb" && size <= 12 * 1024 * 1024)
        || (matches!(ext.as_str(), "ply" | "off") && size <= 2 * 1024 * 1024)
        || (ext == "stl"
            && (84..=7 * 1024 * 1024).contains(&size)
            && u32::from_le_bytes(data[80..84].try_into().ok()?) as usize == (size - 84) / 50
            && (size - 84).is_multiple_of(50))
    {
        let mesh = super::loader::guarded(|| {
            if ext == "glb" {
                import::staged_neighbor_glb(&data)
            } else {
                import::staged(path, &[], &import::TextureCache::default(), &data)
            }
        });
        if let Ok((model, images)) = mesh
            && cost(&model, &images) <= MAX_ENTRY
        {
            return Some((stamp0, Data::Mesh(Box::new(model), images)));
        }
    }
    Some((stamp0, Data::File(data)))
}

pub(super) struct ReadAhead {
    tx: mpsc::Sender<(u64, Vec<PathBuf>)>,
    epoch: Arc<AtomicU64>,
    pub store: Arc<Mutex<Store>>,
}

impl ReadAhead {
    pub fn new() -> anyhow::Result<Self> {
        let (tx, rx) = mpsc::channel::<(u64, Vec<PathBuf>)>();
        let store = Arc::new(Mutex::new(Store::default()));
        let epoch = Arc::new(AtomicU64::new(0));
        let newest = epoch.clone();
        let shared = store.clone();
        std::thread::Builder::new()
            .name("model-read-ahead".into())
            .spawn(move || {
                #[cfg(windows)]
                unsafe {
                    use windows_sys::Win32::System::Threading::*;
                    SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
                }
                while let Ok(mut job) = rx.recv() {
                    for newer in rx.try_iter() {
                        job = newer;
                    }
                    let (id, neighbors) = job;
                    if newest.load(Ordering::Acquire) != id {
                        continue;
                    }
                    shared
                        .lock()
                        .unwrap()
                        .0
                        .retain(|p, _| neighbors.contains(p));
                    for path in neighbors.into_iter().take(2) {
                        if newest.load(Ordering::Acquire) != id {
                            break;
                        }
                        if shared.lock().unwrap().0.contains_key(&path) {
                            continue;
                        }
                        if let Some(item) = read(&path)
                            && newest.load(Ordering::Acquire) == id
                        {
                            shared.lock().unwrap().0.insert(path, item);
                        }
                    }
                }
            })?;
        Ok(Self { tx, epoch, store })
    }

    pub fn warm(&self, neighbors: Vec<PathBuf>) {
        let id = self.epoch.fetch_add(1, Ordering::AcqRel) + 1;
        let _ = self.tx.send((id, neighbors));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_data_is_discarded_on_disk_change() {
        let root = std::env::temp_dir().join(format!("mq-preview-{}.off", std::process::id()));
        std::fs::write(&root, b"OFF\n3 1 0\n0 0 0\n1 0 0\n0 1 0\n3 0 1 2\n").unwrap();
        let mut store = Store::default();
        store.0.insert(root.clone(), read(&root).unwrap());
        assert!(matches!(
            store.take(&root, stamp(&root)),
            Some(Data::Mesh(..))
        ));
        store.0.insert(root.clone(), read(&root).unwrap());
        std::fs::write(&root, b"changed").unwrap();
        assert!(store.take(&root, stamp(&root)).is_none());
        std::fs::remove_file(root).unwrap();
    }
}
