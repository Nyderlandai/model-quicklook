use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use anyhow::Result;

use crate::model::Texture;

#[derive(Default)]
struct Store {
    entries: VecDeque<Entry>,
    bytes: usize,
    limit: usize,
    generation: u64,
}

struct Entry {
    source: Box<[u8]>,
    texture: Arc<Texture>,
}

impl Store {
    fn trim(&mut self) {
        while self.bytes > self.limit || self.entries.len() > 128 {
            let Some(entry) = self.entries.pop_front() else {
                break;
            };
            self.bytes -= entry.source.len() + entry.texture.rgba.len();
        }
    }
}

/// Bounded per-viewer cache. Compare file bytes so editing a sidecar in place
/// cannot give the next model an outdated image.
#[derive(Default)]
pub struct TextureCache(Mutex<Store>);

impl TextureCache {
    pub fn set_limit(&self, limit: usize) {
        let mut state = self.0.lock().unwrap();
        state.limit = limit;
        state.trim();
    }

    pub fn clear(&self) {
        let mut state = self.0.lock().unwrap();
        state.generation = state.generation.wrapping_add(1);
        state.entries.clear();
        state.bytes = 0;
    }

    pub fn usage(&self) -> (usize, usize) {
        let state = self.0.lock().unwrap();
        (state.entries.len(), state.bytes)
    }

    pub fn load(&self, data: &[u8], name: &str) -> Result<Arc<Texture>> {
        let generation = {
            let mut state = self.0.lock().unwrap();
            if let Some(index) = state
                .entries
                .iter()
                .rposition(|e| e.source.as_ref() == data)
            {
                let hit = state.entries.remove(index).unwrap();
                let texture = Arc::clone(&hit.texture);
                state.entries.push_back(hit);
                return Ok(texture);
            }
            state.generation
        };
        let texture = Arc::new(super::decode_texture(data, name)?);
        let bytes = data.len() + texture.rgba.len();
        let mut state = self.0.lock().unwrap();
        if generation == state.generation && bytes <= state.limit {
            state.bytes += bytes;
            state.entries.push_back(Entry {
                source: data.into(),
                texture: Arc::clone(&texture),
            });
            state.trim();
        }
        Ok(texture)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ColorType, ImageEncoder, codecs::png::PngEncoder};

    #[test]
    fn reuses_exact_images_and_evicts_old_revisions_on_clear_and_resize() {
        let png = |r| {
            let mut bytes = Vec::new();
            PngEncoder::new(&mut bytes)
                .write_image(&[r, 2, 3, 255], 1, 1, ColorType::Rgba8.into())
                .unwrap();
            bytes
        };
        let (a, b) = (png(1), png(221));
        let cache = TextureCache::default();
        cache.set_limit(1024);
        let first = cache.load(&a, "map.png").unwrap();
        assert!(Arc::ptr_eq(&first, &cache.load(&a, "copy.png").unwrap()));
        assert_eq!(cache.load(&b, "map.png").unwrap().rgba[0], 221);
        assert_eq!(cache.usage(), (2, a.len() + b.len() + 8));
        cache.set_limit(b.len() + 4);
        assert_eq!(cache.usage(), (1, b.len() + 4));
        cache.clear();
        assert_eq!(cache.usage(), (0, 0));
        assert_eq!(first.rgba[0], 1);
        cache.set_limit(0);
        cache.load(&a, "map.png").unwrap();
        assert_eq!(cache.usage(), (0, 0));
    }
}
