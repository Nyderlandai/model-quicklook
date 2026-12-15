use anyhow::Result;
use eframe::egui::{self, Context};
use model_preview::i18n::text;
use std::path::PathBuf;

use crate::render::{GpuImage, ImageMips, Renderer};

use super::{App, IMAGE_EXTENSIONS, ImageRequest, file_name};

impl App {
    pub(super) fn texture_window(&mut self, ctx: &Context) {
        if !self.missing_open {
            return;
        }
        let Some(active) = &self.active else {
            return;
        };
        let mut chosen = None;
        egui::Window::new(text().missing)
            .open(&mut self.missing_open)
            .default_width(410.0)
            .show(ctx, |ui| {
                let missing = &active.model.missing_textures;
                if missing.is_empty() {
                    ui.label(text().complete);
                    return;
                }
                egui::ScrollArea::vertical()
                    .max_height(340.0)
                    .show(ui, |ui| {
                        for image in missing {
                            ui.horizontal(|ui| {
                                ui.add_sized(
                                    [230.0, 24.0],
                                    egui::Label::new(&image.name).truncate(),
                                )
                                .on_hover_text(&image.name);
                                let busy = self.image_busy == Some((active.id, image.image));
                                let can_pick = self.image_busy.is_none() && !self.loading;
                                if ui
                                    .add_enabled(
                                        can_pick,
                                        egui::Button::new(if busy {
                                            text().reading
                                        } else {
                                            text().pick
                                        }),
                                    )
                                    .clicked()
                                {
                                    chosen = Some(image.image);
                                }
                            });
                            ui.label(
                                egui::RichText::new(&image.problem)
                                    .color(self.palette.dim)
                                    .small(),
                            );
                            ui.separator();
                        }
                    });
            });
        if let Some(slot) = chosen {
            let picked = rfd::FileDialog::new()
                .add_filter(text().texture, IMAGE_EXTENSIONS)
                .pick_file();
            if let Some(path) = picked {
                self.relink_image(slot, path);
            }
        }
    }

    pub(super) fn relink_image(&mut self, slot: usize, path: PathBuf) {
        let Some(active) = &self.active else { return };
        let request = ImageRequest {
            model_id: active.id,
            slot,
            path,
            mips: ImageMips::for_replacement(&active.model, slot),
        };
        if self.loader.image(request) {
            self.image_busy = Some((active.id, slot));
        } else {
            self.notice = Some((true, text().texture_worker.into()));
        }
    }

    pub(super) fn image_loaded(&mut self, request: ImageRequest, result: Result<GpuImage>) {
        let key = (request.model_id, request.slot);
        if self.image_busy == Some(key) {
            self.image_busy = None;
        }
        let Some(active) = self
            .active
            .as_mut()
            .filter(|active| active.id == request.model_id)
        else {
            return;
        };
        let Some(index) = active
            .model
            .missing_textures
            .iter()
            .position(|image| image.image == request.slot)
        else {
            return;
        };
        match result {
            Ok(view) => {
                self.device
                    .renderer
                    .write()
                    .callback_resources
                    .get_mut::<Renderer>()
                    .unwrap()
                    .model
                    .as_mut()
                    .unwrap()
                    .replace_image(&self.upload, &active.model, request.slot, view);
                active.model.missing_textures.remove(index);
                active.textures += 1;
                if !self.loading {
                    self.notice = Some((
                        false,
                        format!("{}  {}", text().relinked, file_name(&request.path)),
                    ));
                }
            }
            Err(error) => {
                active.model.missing_textures[index].problem =
                    if error.to_string() == text().invalid_texture {
                        format!("{error:#}")
                    } else {
                        format!("{}  {error:#}", text().invalid_texture)
                    };
            }
        }
    }
}
