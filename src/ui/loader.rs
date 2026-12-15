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

use super::read_ahead::{Data, ReadAhead};
use anyhow::{Context as _, Result, ensure};
use eframe::egui::Context;
use model_preview::{import, model::Model};

use crate::render::{GpuImage, GpuModel, ImageMips, Upload};

type Scene = (Model, Vec<import::PendingImage>);
type First = std::thread::JoinHandle<Option<(super::browse::Stamp, Result<Scene>, u128)>>;

pub struct Startup {
    pub(super) paths: Vec<PathBuf>,
    first: Option<First>,
}

impl Startup {
    // Start the user's initial open in parallel with graphics device creation.
    pub fn new(paths: Vec<PathBuf>) -> Self {
        let first = if let [file] = paths.as_slice()
            && import::is_model(file)
        {
            let file = std::path::absolute(file).unwrap_or_else(|_| file.clone());
            std::thread::Builder::new()
                .name("initial-model".into())
                .spawn(move || {
                    let stamp = super::browse::stamp(&file)?;
                    let start = Instant::now();
                    let scene = guarded(|| {
                        let bytes = std::fs::read(&file).context(text().file_read)?;
                        import::staged(&file, &[], &import::TextureCache::default(), &bytes)
                    });
                    Some((stamp, scene, start.elapsed().as_millis()))
                })
                .ok()
        } else {
            None
        };
        Self { paths, first }
    }
}

pub(super) struct Request {
    pub id: u64,
    pub path: PathBuf,
    pub companions: Vec<PathBuf>,
    pub keep: bool,
    pub force: bool,
    pub started: Instant,
}

pub(super) struct OpenModel {
    pub model: Model,
    pub gpu: GpuModel,
    pub triangles: usize,
    pub textures: usize,
    pub parse_ms: u128,
    pub warmed: bool,
    pub deferred: usize,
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
    Texture(u64, usize, String, Result<GpuImage>),
}

pub(super) struct Loader {
    pub cache: Arc<import::TextureCache>,
    pub ahead: ReadAhead,
    jobs: mpsc::Sender<Job>,
    reports: mpsc::Receiver<Report>,
    latest: Arc<AtomicU64>,
}

impl Loader {
    pub fn start(upload: Upload, ctx: Context, startup: &mut Startup) -> Result<Self> {
        let mut first = startup.first.take();
        let cache = Arc::new(import::TextureCache::default());
        let worker_cache = Arc::clone(&cache);
        let (jobs, input) = mpsc::channel();
        let (output, reports) = mpsc::channel();
        let latest = Arc::new(AtomicU64::new(0));
        let next_id = Arc::clone(&latest);
        let ahead = ReadAhead::new()?;
        let store = ahead.store.clone();
        std::thread::Builder::new()
            .name("model-loader".into())
            .spawn(move || {
                for job in input {
                    let report = match job {
                        Job::Model(request) => {
                            if request.id != next_id.load(Ordering::Relaxed) {
                                continue;
                            }
                            let loaded = guarded(|| {
                                let start = Instant::now();
                                let initial = first
                                    .take()
                                    .filter(|_| request.id == 1 && !request.force)
                                    .and_then(|handle| handle.join().ok().flatten())
                                    .filter(|(stamp, _, _)| {
                                        super::browse::stamp(&request.path) == Some(*stamp)
                                    });
                                let data = if request.force || initial.is_some() {
                                    None
                                } else {
                                    let stamp = super::browse::stamp(&request.path);
                                    store.lock().unwrap().take(&request.path, stamp)
                                };
                                let warmed = data.is_some();
                                let mut initial_ms = None;
                                let (mut model, pending) = if let Some((_, result, ms)) = initial {
                                    initial_ms = Some(ms);
                                    result?
                                } else {
                                    match data {
                                        Some(Data::Mesh(model, images)) => (*model, images),
                                        source => {
                                            let bytes = match source {
                                                Some(Data::File(data)) => data,
                                                _ => std::fs::read(&request.path)
                                                    .context(text().file_read)?,
                                            };
                                            import::staged(
                                                &request.path,
                                                &request.companions,
                                                &worker_cache,
                                                &bytes,
                                            )?
                                        }
                                    }
                                };
                                let parse_ms =
                                    initial_ms.unwrap_or_else(|| start.elapsed().as_millis());
                                ensure!(
                                    request.id == next_id.load(Ordering::Relaxed),
                                    "Model selection changed"
                                );
                                let triangles = model.triangle_count();
                                let textures = model.textures.iter().flatten().count();
                                let gpu = upload.model(&model)?;
                                let images = pending
                                    .into_iter()
                                    .map(|image| {
                                        let mips = ImageMips::for_replacement(&model, image.index);
                                        (image, mips)
                                    })
                                    .collect::<Vec<_>>();
                                for mesh in &mut model.meshes {
                                    mesh.vertices = Vec::new();
                                    mesh.indices = Vec::new();
                                }
                                model.textures = Vec::new();
                                Ok((
                                    Box::new(OpenModel {
                                        model,
                                        gpu,
                                        triangles,
                                        textures,
                                        parse_ms,
                                        warmed,
                                        deferred: images.len(),
                                    }),
                                    images,
                                ))
                            });
                            match loaded {
                                Err(e) => Report::Model(request, Err(e)),
                                Ok((opened, images)) => {
                                    let id = request.id;
                                    if id != next_id.load(Ordering::Relaxed) {
                                        continue;
                                    }
                                    if output.send(Report::Model(request, Ok(opened))).is_err() {
                                        break;
                                    }
                                    ctx.request_repaint();
                                    for (image, mips) in images {
                                        if id != next_id.load(Ordering::Relaxed) {
                                            break;
                                        }
                                        let result = guarded(|| {
                                            let decoded =
                                                worker_cache.load(&image.bytes, &image.name)?;
                                            ensure!(
                                                id == next_id.load(Ordering::Relaxed),
                                                "Selection changed"
                                            );
                                            upload.image(&decoded, mips)
                                        });
                                        if output
                                            .send(Report::Texture(
                                                id,
                                                image.index,
                                                image.name,
                                                result,
                                            ))
                                            .is_err()
                                        {
                                            return;
                                        }
                                        ctx.request_repaint();
                                    }
                                    continue;
                                }
                            }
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
            ahead,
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

pub(super) fn guarded<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
        .unwrap_or_else(|_| Err(anyhow::anyhow!(text().bad_data)))
}
