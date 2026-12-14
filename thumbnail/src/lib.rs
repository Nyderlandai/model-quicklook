mod raster;
mod scene;

#[cfg(windows)]
mod shell;

use anyhow::{Result, ensure};

pub const MAX_FILE_BYTES: usize = 24 * 1024 * 1024;

pub struct Thumbnail {
    pub edge: u32,
    pub bgra: Vec<u8>,
}

pub fn render(bytes: &[u8], edge: u32) -> Result<Thumbnail> {
    ensure!(
        (1..=MAX_FILE_BYTES).contains(&bytes.len()),
        "模型文件大小超限"
    );
    ensure!(edge != 0, "缩略图尺寸无效");
    let triangles = scene::load(bytes)?;
    raster::render(&triangles, edge.min(256))
}
