use super::*;

impl BeamApp {
    pub fn browse_folder(&mut self, folder: PathBuf) {
        self.library_state.active_folder = Some(folder.clone());
        self.library_state.filter.folder_path = Some(folder.clone());
        self.library_state.subdirectories = beam_library::list_subdirectories(&folder);
        self.app_config.last_opened_folder = Some(folder.clone());
        let _ = self.app_config.save();
        self.import_folder_path(folder);
        self.library_state.needs_refresh = true;
    }

    /// Open file dialog and spawn background thread to decode the image
    pub fn open_file_dialog(&mut self) {
        self.decode_generation = self.decode_generation.wrapping_add(1);
        let gen_id = self.decode_generation;
        let tx = self.tx.clone();
        let dialog_title = t!("menu_file_open");
        thread::spawn(move || {
            let file = rfd::FileDialog::new()
                .set_title(dialog_title)
                .add_filter(
                    "All Supported Photos",
                    &[
                        // RAW formats (lowercase & camera uppercase)
                        "arw", "cr2", "cr3", "nef", "dng", "raf", "rw2", "orf", "pef", "ARW", "CR2",
                        "CR3", "NEF", "DNG", "RAF", "RW2", "ORF", "PEF",
                        // JPEG formats
                        "jpg", "jpeg", "JPG", "JPEG", // Raster formats
                        "png", "tif", "tiff", "webp", "PNG", "TIF", "TIFF", "WEBP",
                    ],
                )
                .add_filter(
                    "JPEG Photos (*.jpg, *.jpeg, *.JPG, *.JPEG)",
                    &["jpg", "jpeg", "JPG", "JPEG"],
                )
                .add_filter(
                    "RAW Photos (*.arw, *.cr2, *.nef, *.dng...)",
                    &[
                        "arw", "cr2", "cr3", "nef", "dng", "raf", "rw2", "orf", "pef", "ARW",
                        "CR2", "CR3", "NEF", "DNG", "RAF", "RW2", "ORF", "PEF",
                    ],
                )
                .add_filter("All Files", &["*"])
                .pick_file();

            if let Some(path) = file {
                let _ = tx.send(BackgroundMsg::Started(gen_id, path.clone()));
                let res =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| decode_image(&path)));
                match res {
                    Ok(Ok(decoded)) => {
                        let _ = tx.send(BackgroundMsg::Success(gen_id, Box::new(decoded)));
                    }
                    Ok(Err(err)) => {
                        let _ = tx.send(BackgroundMsg::DecodeError {
                            gen_id,
                            msg: err.to_string(),
                        });
                    }
                    Err(panic_err) => {
                        log::error!("Image decoding worker panicked: {panic_err:?}");
                        let _ = tx.send(BackgroundMsg::DecodeError {
                            gen_id,
                            msg: "Image decoding panicked".to_string(),
                        });
                    }
                }
            }
        });
    }

    /// Import a folder path asynchronously into the library catalog
    pub fn import_folder_path(&mut self, dir: PathBuf) {
        let tx = self.tx.clone();
        let thumb_dir = self.thumbnail_cache_dir.clone();
        let catalog_path = default_catalog_path();
        let recursive = self.app_config.recursive_browse;
        self.active_imports += 1;
        self.library_state.is_importing = true;
        self.library_state.import_status = Some(t!("library_importing"));

        let scan_dir = dir.clone();
        thread::spawn(move || {
            let db = match LibraryDb::open(&catalog_path) {
                Ok(d) => d,
                Err(e) => {
                    let _ = tx.send(BackgroundMsg::Error(format!(
                        "Failed to open database for import: {e}"
                    )));
                    return;
                }
            };

            let scan_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                db.scan_and_import_folder(&scan_dir, &thumb_dir, recursive)
            }));

            match scan_res {
                Ok(Ok(count)) => {
                    let _ = tx.send(BackgroundMsg::ImportComplete {
                        count,
                        folder: Some(scan_dir),
                    });
                }
                Ok(Err(e)) => {
                    let _ = tx.send(BackgroundMsg::Error(format!("Folder import failed: {e}")));
                }
                Err(panic_err) => {
                    log::error!("Folder import panicked: {panic_err:?}");
                    let _ = tx.send(BackgroundMsg::Error("Folder import panicked".to_string()));
                }
            }
        });
    }

    /// Open folder dialog and recursively import all photos into the library catalog
    pub fn import_folder_dialog(&mut self) {
        let tx = self.tx.clone();
        let thumb_dir = self.thumbnail_cache_dir.clone();
        let catalog_path = default_catalog_path();
        let dialog_title = t!("menu_file_import");
        let recursive = self.app_config.recursive_browse;

        thread::spawn(move || {
            let folder = rfd::FileDialog::new().set_title(dialog_title).pick_folder();

            if let Some(dir) = folder {
                let db = match LibraryDb::open(&catalog_path) {
                    Ok(d) => d,
                    Err(e) => {
                        let _ = tx.send(BackgroundMsg::Error(format!(
                            "Failed to open database for import: {e}"
                        )));
                        return;
                    }
                };

                let scan_dir = dir.clone();
                let scan_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    db.scan_and_import_folder(&scan_dir, &thumb_dir, recursive)
                }));

                match scan_res {
                    Ok(Ok(count)) => {
                        let _ = tx.send(BackgroundMsg::ImportComplete {
                            count,
                            folder: Some(dir),
                        });
                    }
                    Ok(Err(e)) => {
                        let _ = tx.send(BackgroundMsg::Error(format!("Folder import failed: {e}")));
                    }
                    Err(panic_err) => {
                        log::error!("Folder import dialog panicked: {panic_err:?}");
                        let _ = tx.send(BackgroundMsg::Error("Folder import panicked".to_string()));
                    }
                }
            }
        });
    }

    /// Request closing the project. If there are unsaved changes, prompt the user.
    pub fn request_close_project(&mut self) {
        if self.has_unsaved_changes() {
            self.pending_action = Some(PendingAction::CloseProject);
            self.show_unsaved_changes_dialog = true;
        } else {
            self.close_project();
        }
    }

    /// Close current project / photo and clear the workspace
    pub fn close_project(&mut self) {
        self.current_image = None;
        self.current_path = None;
        self.sidecar_path = None;
        self.last_saved_stack = None;
        self.edit_stack = EditStack::default();
        self.history = vec![HistoryStep::new(
            t!("history_initial"),
            EditStack::default(),
        )];
        self.history_index = 0;
        self.current_metadata = None;
        self.sidecar_status = String::new();
        self.gpu_proxy_image = None;
        self.gpu_display_texture = None;
        self.egui_texture_id = None;
        self.gpu_before_texture = None;
        self.egui_before_texture_id = None;
        self.gpu_full_image = None;
        self.gpu_full_texture = None;
        self.egui_full_texture_id = None;
        self.histogram_data = None;
        self.snapshots.clear();
        self.selected_mask_id = None;
        self.wb_eyedropper_active = false;
        self.crop_mode_active = false;
        self.spot_mode_active = false;
        self.selected_spot_id = None;
        self.slider_drag_start_stack = None;
        self.slider_drag_action_name = None;
        self.current_view = AppView::Library;
    }

    /// Request opening a file dialog. If there are unsaved changes, prompt first.
    pub fn request_open_file_dialog(&mut self) {
        if self.has_unsaved_changes() {
            self.pending_action = Some(PendingAction::OpenFileDialog);
            self.show_unsaved_changes_dialog = true;
        } else {
            self.open_file_dialog();
        }
    }

    /// Request opening a project dialog. If there are unsaved changes, prompt first.
    pub fn request_open_project_dialog(&mut self) {
        if self.has_unsaved_changes() {
            self.pending_action = Some(PendingAction::OpenProjectDialog);
            self.show_unsaved_changes_dialog = true;
        } else {
            self.open_project_dialog();
        }
    }

    /// Request importing a folder dialog. If there are unsaved changes, prompt first.
    pub fn request_import_folder_dialog(&mut self) {
        if self.has_unsaved_changes() {
            self.pending_action = Some(PendingAction::ImportFolderDialog);
            self.show_unsaved_changes_dialog = true;
        } else {
            self.import_folder_dialog();
        }
    }

    /// Request loading a file path. If there are unsaved changes, prompt first.
    pub fn request_load_file_path(&mut self, path: PathBuf) {
        if self.has_unsaved_changes() {
            self.pending_action = Some(PendingAction::OpenFile(path));
            self.show_unsaved_changes_dialog = true;
        } else {
            self.load_file_path(path);
        }
    }

    /// Request loading a project file. If there are unsaved changes, prompt first.
    pub fn request_load_project_file(&mut self, path: PathBuf) {
        if self.has_unsaved_changes() {
            self.pending_action = Some(PendingAction::OpenProject(path));
            self.show_unsaved_changes_dialog = true;
        } else {
            self.load_project_file(path);
        }
    }

    /// Request application exit. If there are unsaved changes, prompt first.
    pub fn request_exit(&mut self, ctx: &egui::Context) {
        if self.has_unsaved_changes() {
            self.pending_action = Some(PendingAction::ExitApp);
            self.show_unsaved_changes_dialog = true;
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Execute a deferred pending action after unsaved changes confirmation
    pub fn execute_pending_action(&mut self, action: PendingAction, ctx: &egui::Context) {
        match action {
            PendingAction::ExitApp => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            PendingAction::CloseProject => {
                self.close_project();
                ctx.request_repaint();
            }
            PendingAction::OpenFile(path) => {
                self.load_file_path(path);
            }
            PendingAction::OpenProject(path) => {
                self.load_project_file(path);
            }
            PendingAction::OpenFileDialog => {
                self.open_file_dialog();
            }
            PendingAction::OpenProjectDialog => {
                self.open_project_dialog();
            }
            PendingAction::ImportFolderDialog => {
                self.import_folder_dialog();
            }
        }
    }

    /// Load a specific file path asynchronously
    pub fn load_file_path(&mut self, path: PathBuf) {
        self.load_file_path_with_sidecar(path, None);
    }

    /// Load a specific file path asynchronously with optional preloaded project/sidecar
    pub fn load_file_path_with_sidecar(
        &mut self,
        path: PathBuf,
        project_sidecar: Option<(PathBuf, Sidecar)>,
    ) {
        self.decode_generation = self.decode_generation.wrapping_add(1);
        let gen_id = self.decode_generation;
        self.pending_project_sidecar = project_sidecar;
        self.current_view = AppView::Develop;
        let tx = self.tx.clone();
        let _ = tx.send(BackgroundMsg::Started(gen_id, path.clone()));
        thread::spawn(move || {
            let res =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| decode_image(&path)));
            match res {
                Ok(Ok(decoded)) => {
                    let _ = tx.send(BackgroundMsg::Success(gen_id, Box::new(decoded)));
                }
                Ok(Err(err)) => {
                    let _ = tx.send(BackgroundMsg::DecodeError {
                        gen_id,
                        msg: err.to_string(),
                    });
                }
                Err(panic_err) => {
                    log::error!("Image decoding worker panicked: {panic_err:?}");
                    let _ = tx.send(BackgroundMsg::DecodeError {
                        gen_id,
                        msg: "Image decoding panicked".to_string(),
                    });
                }
            }
        });
    }

    /// Load a .beam project file
    pub fn load_project_file(&mut self, project_path: PathBuf) {
        let sidecar = match Sidecar::load_from_file(&project_path) {
            Ok(sc) => sc,
            Err(e) => {
                self.error_message = Some(format!("{}: {e}", t!("project_load_error")));
                return;
            }
        };

        // Resolve original photo path strictly within the project directory (prevent path traversal)
        let mut resolved_image_path = None;
        if !sidecar.source_filename.is_empty() {
            if let Some(parent) = project_path.parent() {
                let candidate = parent.join(&sidecar.source_filename);
                let parent_canon = parent.canonicalize().ok();
                let candidate_canon = candidate.canonicalize().ok();
                let stays_inside_parent = match (&parent_canon, &candidate_canon) {
                    (Some(p), Some(c)) => c.starts_with(p),
                    _ => false,
                };
                if stays_inside_parent && candidate.is_file() {
                    resolved_image_path = Some(candidate);
                } else if let Ok(entries) = std::fs::read_dir(parent) {
                    let target_lower = sidecar.source_filename.to_ascii_lowercase();
                    let target_stem = Path::new(&sidecar.source_filename)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .map(|s| s.to_ascii_lowercase());

                    for entry in entries.flatten() {
                        let p = entry.path();
                        if p.is_file() {
                            let fname = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                            if fname.to_ascii_lowercase() == target_lower {
                                resolved_image_path = Some(p);
                                break;
                            }
                            if let Some(ref stem) = target_stem {
                                if let Some(p_stem) = p.file_stem().and_then(|s| s.to_str()) {
                                    if p_stem.to_ascii_lowercase() == *stem
                                        && beam_library::is_supported_image(&p)
                                    {
                                        resolved_image_path = Some(p);
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        if let Some(img_path) = resolved_image_path {
            self.load_file_path_with_sidecar(img_path, Some((project_path, sidecar)));
        } else {
            self.error_message = Some(t!(
                "project_image_not_found",
                "path" => sidecar.source_filename
            ));
        }
    }

    /// Save current project / sidecar
    pub fn save_project(&mut self) {
        if self.current_image.is_some() {
            self.save_sidecar();
        }
    }

    /// Save current project as a standalone .beam project file
    pub fn save_project_as_dialog(&mut self) {
        if let Some(path) = &self.current_path {
            let suggested_name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("project");
            let default_name = format!("{suggested_name}.beam");
            let dialog = rfd::FileDialog::new()
                .set_title(t!("menu_save_project_as"))
                .set_file_name(&default_name)
                .add_filter("beaM Project (*.beam)", &["beam", "BEAM"]);

            let target = if let Some(parent) = path.parent() {
                dialog.set_directory(parent).save_file()
            } else {
                dialog.save_file()
            };

            if let Some(save_path) = target {
                let filename = path.file_name().and_then(|n| n.to_str()).unwrap_or("image");
                let mut sidecar = Sidecar::new(filename);
                sidecar.edit_stack = self.edit_stack.clone();
                sidecar.history = self.history.clone();
                sidecar.history_index = self.history_index;
                sidecar.snapshots = self.snapshots.clone();
                if let Some(photo_id) = self.library_state.selected_photo_id {
                    if let Ok(Some(photo)) = self.library_db.get_photo(photo_id) {
                        sidecar.set_rating(photo.rating);
                        sidecar.set_color_label(photo.color_label);
                    }
                }
                if let Err(e) = sidecar.save_to_file(&save_path) {
                    log::error!("Failed to save project to {}: {e}", save_path.display());
                    self.error_message = Some(format!("Failed to save project: {e}"));
                } else {
                    self.last_saved_stack = Some(self.edit_stack.clone());
                    self.sidecar_path = Some(save_path.clone());
                    self.sidecar_status = t!("project_saved");
                    log::info!("Project saved to {}", save_path.display());
                }
            }
        }
    }

    /// Open project dialog to select and open a .beam project
    pub fn open_project_dialog(&mut self) {
        let dialog_title = t!("menu_open_project");
        let file = rfd::FileDialog::new()
            .set_title(dialog_title)
            .add_filter("beaM Project (*.beam)", &["beam", "BEAM", "beam.ron"])
            .add_filter("All Files", &["*"])
            .pick_file();

        if let Some(path) = file {
            self.load_project_file(path);
        }
    }
}
