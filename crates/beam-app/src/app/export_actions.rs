use super::*;

impl BeamApp {
    /// Open export dialog for current photo or library selection
    pub fn open_export_dialog(&mut self) {
        let mut targets = Vec::new();
        match self.current_view {
            AppView::Welcome | AppView::Compare => {}
            AppView::Develop => {
                if let Some(path) = &self.current_path {
                    targets.push((path.clone(), self.edit_stack.clone()));
                }
            }
            AppView::Library => {
                let selected = &self.library_state.selected_photo_ids;
                let photos: Vec<_> = if !selected.is_empty() {
                    self.library_state
                        .photos
                        .iter()
                        .filter(|p| selected.contains(&p.id))
                        .collect()
                } else if let Some(id) = self.library_state.selected_photo_id {
                    self.library_state
                        .photos
                        .iter()
                        .filter(|p| p.id == id)
                        .collect()
                } else {
                    self.library_state.photos.iter().collect()
                };

                for photo in photos {
                    let path = PathBuf::from(&photo.file_path);
                    let sidecar_p = Sidecar::path_for(&path);
                    let stack = Sidecar::load_from_file(&sidecar_p)
                        .map(|s| s.edit_stack)
                        .unwrap_or_default();
                    targets.push((path, stack));
                }
            }
        }

        if !targets.is_empty() {
            self.export_targets = targets;
            self.show_export_dialog = true;
        }
    }

    /// Open export dialog with explicitly provided photo paths
    pub fn open_export_dialog_with_paths(&mut self, paths: Vec<PathBuf>) {
        let mut targets = Vec::new();
        for path in paths {
            let sidecar_p = Sidecar::path_for(&path);
            let stack = Sidecar::load_from_file(&sidecar_p)
                .map(|s| s.edit_stack)
                .unwrap_or_default();
            targets.push((path, stack));
        }
        if !targets.is_empty() {
            self.export_targets = targets;
            self.show_export_dialog = true;
        }
    }

    /// Launch background export thread
    pub fn start_export(&mut self) {
        if self.export_is_running || self.export_targets.is_empty() {
            return;
        }

        self.show_export_dialog = false;
        self.show_export_progress = true;
        self.export_is_running = true;
        self.export_status_message = None;
        self.export_progress_data = None;

        let cancel_flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.export_cancel_flag = Some(cancel_flag.clone());

        let tx = self.tx.clone();
        let resize = match self.export_resize_mode_index {
            1 => beam_media::ResizeMode::LongEdge(self.export_resize_long_edge.max(1)),
            2 => beam_media::ResizeMode::Percentage(self.export_resize_percentage.max(1.0)),
            3 => beam_media::ResizeMode::Exact {
                width: self.export_resize_width.max(1),
                height: self.export_resize_height.max(1),
                lock_aspect: self.export_resize_lock_aspect,
            },
            _ => beam_media::ResizeMode::Original,
        };

        let sharpening = match self.export_sharpening_index {
            1 => beam_media::OutputSharpening::Screen,
            2 => beam_media::OutputSharpening::Print,
            _ => beam_media::OutputSharpening::None,
        };

        let config = beam_media::ExportConfig {
            output_dir: self.export_output_dir.clone(),
            format: match self.export_format_index {
                1 => beam_media::ExportFormat::Png,
                2 => beam_media::ExportFormat::Tiff16,
                3 => beam_media::ExportFormat::WebP,
                _ => beam_media::ExportFormat::Jpeg {
                    quality: self.export_jpeg_quality,
                },
            },
            color_space: self.export_color_space,
            resize,
            sharpening,
            export_exif: self.export_include_exif,
            filename_template: if self.export_template.trim().is_empty() {
                "{name}".to_string()
            } else {
                self.export_template.clone()
            },
            custom_suffix: if self.export_suffix.trim().is_empty() {
                None
            } else {
                Some(self.export_suffix.clone())
            },
            watermark: beam_media::WatermarkConfig {
                enabled: self.export_watermark_enabled,
                text: self.export_watermark_text.clone(),
                image_path: self.export_watermark_logo_path.clone(),
                anchor: self.export_watermark_anchor,
                opacity: self.export_watermark_opacity,
                scale: self.export_watermark_scale,
                margin: 0.03,
            },
        };
        let targets = self.export_targets.clone();

        thread::spawn(move || {
            let cancel_clone = cancel_flag.clone();
            let tx_prog = tx.clone();
            let batch_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                beam_media::export_batch(&targets, &config, &cancel_clone, move |progress| {
                    let _ = tx_prog.send(BackgroundMsg::ExportProgress(progress));
                })
            }));

            let cancelled = cancel_flag.load(std::sync::atomic::Ordering::Relaxed);
            let success_count = match batch_res {
                Ok(Ok(ref list)) => list.len(),
                Ok(Err(ref e)) => {
                    log::error!("Export batch error: {e}");
                    0
                }
                Err(panic_err) => {
                    log::error!("Export batch panicked: {panic_err:?}");
                    0
                }
            };
            let _ = tx.send(BackgroundMsg::ExportFinished {
                success_count,
                total: targets.len(),
                cancelled,
            });
        });
    }

    /// Save current window layout and panel dimensions to AppConfig
    pub fn save_session_state(&mut self) {
        self.app_config.filmstrip_visible = self.filmstrip_visible;
        self.app_config.filmstrip_height = Some(self.filmstrip_height);
        self.app_config.show_history_panel = self.show_history_panel;
        self.app_config.show_develop_panel = self.show_develop_panel;
        let _ = self.app_config.save();
    }

    /// Update star rating for active photo
    pub fn set_active_photo_rating(&mut self, rating: u8) {
        if let Some(path) = &self.current_path {
            let sidecar_p = Sidecar::path_for(path);
            let mut sidecar = Sidecar::load_from_file(&sidecar_p).unwrap_or_else(|_| {
                let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("image");
                Sidecar::new(fname)
            });
            sidecar.set_rating(rating);
            let _ = sidecar.save_to_file(&sidecar_p);

            let path_str = path.to_string_lossy().to_string();
            if let Some(photo) = self
                .library_state
                .photos
                .iter_mut()
                .find(|p| p.file_path == path_str)
            {
                photo.rating = rating;
                let _ = self.library_db.update_rating(photo.id, rating);
            }
            self.sidecar_status = format!("Rating: {rating}★");
        }
    }

    /// Update color label for active photo
    pub fn set_active_photo_color_label(&mut self, label: ColorLabel) {
        if let Some(path) = &self.current_path {
            let sidecar_p = Sidecar::path_for(path);
            let mut sidecar = Sidecar::load_from_file(&sidecar_p).unwrap_or_else(|_| {
                let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("image");
                Sidecar::new(fname)
            });
            sidecar.set_color_label(label);
            let _ = sidecar.save_to_file(&sidecar_p);

            let path_str = path.to_string_lossy().to_string();
            if let Some(photo) = self
                .library_state
                .photos
                .iter_mut()
                .find(|p| p.file_path == path_str)
            {
                photo.color_label = label;
                let _ = self.library_db.update_color_label(photo.id, label);
            }
            self.sidecar_status = format!("Label: {:?}", label);
        }
    }

    /// Navigate to next or previous photo in the active library / filmstrip list
    pub fn navigate_photo(&mut self, forward: bool) {
        if self.library_state.photos.is_empty() {
            return;
        }
        let current_pos = self.current_path.as_ref().and_then(|path| {
            let p_str = path.to_string_lossy();
            self.library_state
                .photos
                .iter()
                .position(|p| p.file_path == p_str)
        });

        let next_idx = match current_pos {
            Some(idx) => {
                if forward {
                    (idx + 1) % self.library_state.photos.len()
                } else if idx == 0 {
                    self.library_state.photos.len() - 1
                } else {
                    idx - 1
                }
            }
            None => 0,
        };

        let target_path = PathBuf::from(&self.library_state.photos[next_idx].file_path);
        self.request_load_file_path(target_path);
    }

    /// Render horizontal filmstrip thumbnail carousel at bottom of Develop view
    pub(super) fn show_develop_filmstrip(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(t!("develop_filmstrip")).strong().size(12.0));
            if ui
                .small_button("▼")
                .on_hover_text("Hide Filmstrip")
                .clicked()
            {
                self.filmstrip_visible = false;
                self.app_config.filmstrip_visible = false;
                let _ = self.app_config.save();
            }
        });

        ui.add_space(2.0);

        if self.library_state.photos.is_empty() {
            ui.label(t!("develop_filmstrip_empty"));
            return;
        }

        let mut clicked_photo = None;

        egui::ScrollArea::horizontal()
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for photo in &self.library_state.photos {
                        let is_active = self
                            .current_path
                            .as_ref()
                            .map(|p| p.to_string_lossy() == photo.file_path)
                            .unwrap_or(false);

                        let file_path = PathBuf::from(&photo.file_path);
                        let file_name = file_path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("image");

                        ui.vertical(|ui| {
                            let thumb_size = egui::vec2(60.0, 60.0);
                            let status = self.library_state.thumbnail_status.get(&photo.id);

                            let frame_stroke = if is_active {
                                Stroke::new(2.0, Color32::from_rgb(60, 140, 255))
                            } else {
                                Stroke::new(1.0, Color32::from_rgb(50, 50, 55))
                            };

                            let resp = egui::Frame::canvas(ui.style())
                                .stroke(frame_stroke)
                                .inner_margin(2.0)
                                .show(ui, |ui| match status {
                                    Some(ThumbnailStatus::Ready(tex_id)) => ui.image(
                                        egui::load::SizedTexture::new(tex_id.id(), thumb_size),
                                    ),
                                    _ => {
                                        let (rect, resp) = ui
                                            .allocate_exact_size(thumb_size, egui::Sense::click());
                                        ui.painter().rect_filled(
                                            rect,
                                            2.0,
                                            Color32::from_rgb(30, 30, 35),
                                        );
                                        resp
                                    }
                                })
                                .response;

                            // Truncated filename
                            let truncated_name = if file_name.len() > 10 {
                                format!("{}...", &file_name[..8])
                            } else {
                                file_name.to_string()
                            };
                            let label_resp = ui.small(truncated_name);

                            if resp.clicked() || label_resp.clicked() {
                                clicked_photo = Some(photo.file_path.clone());
                            }
                        });
                        ui.add_space(4.0);
                    }
                });
            });

        if let Some(target_path) = clicked_photo {
            self.request_load_file_path(PathBuf::from(target_path));
        }
    }

    /// Check if current image or project has unsaved edits
    pub fn has_unsaved_changes(&self) -> bool {
        if self.current_image.is_none() && self.current_path.is_none() {
            return false;
        }
        match &self.last_saved_stack {
            Some(saved) => *saved != self.edit_stack,
            None => self.edit_stack != EditStack::default(),
        }
    }
}
