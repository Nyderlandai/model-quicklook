use model_preview::i18n::text;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Instant,
};

use anyhow::{Result, ensure};
use eframe::egui::Context;
use model_preview::{import, model::Model};

use crate::render::{GpuImage, GpuModel, ImageMips, Upload};

pub(super) struct Request {
    pub id: u64,
    pub path: PathBuf,
    pub companions: Vec<PathBuf>,
    pub started: Instant,
}

pub(super) struct OpenModel {
    pub model: Model,
    pub gpu: GpuModel,
    pub triangles: usize,
    pub textures: usize,
    pub parse_ms: u128,
}

pub(super) struct ImageRequest {
    pub model_id: u64,
    pub slot: usize,
    pub path: PathBuf,
    pub mips: ImageMips,
}

enum Job {
    Model(Request),
    Image(ImageRequest),
}

pub(super) enum Report {
    Model(Request, Result<Box<OpenModel>>),
    Image(ImageRequest, Result<GpuImage>),
}

pub(super) struct Loader {
    pub cache: Arc<import::TextureCache>,
    jobs: mpsc::Sender<Job>,
    reports: mpsc::Receiver<Report>,
    latest: Arc<AtomicU64>,
}

impl Loader {
    pub fn start(upload: Upload, ctx: Context) -> Result<Self> {
        let cache = Arc::new(import::TextureCache::default());
        let worker_cache = Arc::clone(&cache);
        let (jobs, input) = mpsc::channel();
        let (output, reports) = mpsc::channel();
        let latest = Arc::new(AtomicU64::new(0));
        let next_id = Arc::clone(&latest);
        std::thread::Builder::new()
            .name("model-loader".into())
            .spawn(move || {
                for job in input {
                    let report = match job {
                        Job::Model(request) => {
                            if request.id != next_id.load(Ordering::Relaxed) {
                                continue;
                            }
                            let result = guarded(|| {
                                let start = Instant::now();
                                let mut model = import::load_with_cache(
                                    &request.path,
                                    &request.companions,
                                    &worker_cache,
                                )?;
                                let parse_ms = start.elapsed().as_millis();
                                ensure!(
                                    request.id == next_id.load(Ordering::Relaxed),
                                    "Model selection changed"
                                );
                                let triangles = model.triangle_count();
                                let textures = model.textures.iter().flatten().count();
                                let gpu = upload.model(&model)?;
                                for mesh in &mut model.meshes {
                                    mesh.vertices = Vec::new();
                                    mesh.indices = Vec::new();
                                }
                                model.textures = Vec::new();
                                Ok(Box::new(OpenModel {
                                    model,
                                    gpu,
                                    triangles,
                                    textures,
                                    parse_ms,
                                }))
                            });
                            Report::Model(request, result)
                        }
                        Job::Image(request) => {
                            let result = guarded(|| {
                                let bytes = std::fs::read(&request.path)?;
                                let image =
                                    worker_cache.load(&bytes, &request.path.to_string_lossy())?;
                                upload.image(&image, request.mips)
                            });
                            Report::Image(request, result)
                        }
                    };
                    if output.send(report).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            })?;
        Ok(Self {
            cache,
            jobs,
            reports,
            latest,
        })
    }

    pub fn open(&self, request: Request) -> bool {
        self.latest.store(request.id, Ordering::Relaxed);
        self.jobs.send(Job::Model(request)).is_ok()
    }

    pub fn image(&self, request: ImageRequest) -> bool {
        self.jobs.send(Job::Image(request)).is_ok()
    }

    pub fn next(&self) -> Option<Report> {
        self.reports.try_recv().ok()
    }
}

fn guarded<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
        .unwrap_or_else(|_| Err(anyhow::anyhow!(text().bad_data)))
}
