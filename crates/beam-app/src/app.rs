#[path = "develop_panel.rs"]
mod develop_panel;
#[path = "dialogs.rs"]
mod dialogs;
mod export_actions;
mod gpu_render;
mod project_io;

use crate::views::compare::{show_compare_view, CompareAction, CompareState};
use crate::views::library::{
    show_library_view, LibraryAction, LibraryViewState, ThumbnailRequest, ThumbnailStatus,
};
use crate::views::welcome::{show_welcome_view, WelcomeAction, WelcomeContext};
use crate::widgets::color_wheel::show_color_wheel;
use crate::widgets::crop::show_crop_overlay;
use crate::widgets::curve::show_tone_curve_colored;
use crate::widgets::histogram::{show_histogram_with_clipping, HistogramData, HistogramMode};
use crate::widgets::mask_overlay::show_mask_overlay;
use crate::widgets::spot_overlay::show_spot_overlay;
use beam_core::geometry::{calculate_effective_aspect_ratio, create_centered_crop_rect};
use beam_core::sidecar::{
    ColorLabel, CropAspectPreset, EditStack, HistoryStep, Sidecar, MAX_HISTORY_STEPS,
};
use beam_core::{
    built_in_presets, default_presets_dir, delete_user_preset, load_user_presets, save_user_preset,
    set_language, t, AppConfig, Language, Preset, PresetGroupMask, ShortcutProfile, APP_NAME,
};
use beam_gpu::{EditPipeline, GpuImage};
use beam_library::{default_catalog_path, default_thumbnail_cache_dir, LibraryDb};
use beam_media::{decode_image, DecodedImage, ImageMetadata};
use eframe::egui::{
    self, Align2, Color32, FontId, MenuBar, Panel, Pos2, Rect, RichText, Slider, Stroke, Vec2,
};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppView {
    Welcome,
    Library,
    Compare,
    Develop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LeftPanelTab {
    #[default]
    Presets,
    History,
    Snapshots,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BeforeAfterMode {
    #[default]
    Normal,
    Toggle,
    SplitView,
    SideBySide,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    General,
    Shortcuts,
    Plugins,
}

enum BackgroundMsg {
    Started(u64, PathBuf),
    Success(u64, Box<DecodedImage>),
    DecodeError {
        gen_id: u64,
        msg: String,
    },
    Error(String),
    ImportComplete {
        count: usize,
        folder: Option<PathBuf>,
    },
    ExportProgress(beam_media::BatchProgress),
    ExportFinished {
        success_count: usize,
        total: usize,
        cancelled: bool,
    },
    ThumbnailReady {
        photo_id: i64,
        thumb_path: String,
        image: egui::ColorImage,
    },
    ThumbnailFailed {
        photo_id: i64,
        error: String,
    },
    PluginFinished(String),
}

pub struct BeamApp {
    // Current application view mode
    pub current_view: AppView,

    // Library catalog database and view state
    pub library_db: LibraryDb,
    pub library_state: LibraryViewState,
    pub compare_state: CompareState,
    pub thumbnail_cache_dir: PathBuf,
    thumb_queue: Arc<(Mutex<VecDeque<ThumbnailRequest>>, Condvar)>,

    // Current decoded image and metadata
    current_image: Option<Box<DecodedImage>>,
    current_path: Option<PathBuf>,
    current_metadata: Option<ImageMetadata>,

    // Non-destructive edit stack & sidecar
    edit_stack: EditStack,
    sidecar_path: Option<PathBuf>,
    sidecar_status: String,

    // GPU rendering state
    edit_pipeline: Option<EditPipeline>,
    gpu_proxy_image: Option<GpuImage>,
    gpu_display_texture: Option<wgpu::Texture>,
    egui_texture_id: Option<egui::TextureId>,
    gpu_before_texture: Option<wgpu::Texture>,
    egui_before_texture_id: Option<egui::TextureId>,
    texture_aspect_ratio: f32,
    before_after_mode: BeforeAfterMode,
    split_view_divider: f32,
    pub crop_mode_active: bool,
    pub spot_mode_active: bool,
    pub selected_spot_id: Option<u64>,
    pub spot_tool_mode: beam_core::sidecar::SpotMode,
    pub spot_tool_radius: f32,
    pub spot_tool_feather: f32,
    pub spot_tool_opacity: f32,
    pub next_spot_id: u64,
    pub wb_eyedropper_active: bool,
    pub active_curve_channel: usize,
    pub selected_mask_id: Option<u64>,
    pub show_mask_overlay: bool,
    pub next_mask_id: u64,

    // Background decoding
    tx: Sender<BackgroundMsg>,
    rx: Receiver<BackgroundMsg>,
    is_loading: bool,
    loading_filename: Option<String>,

    // UI & Widget state
    histogram_data: Option<HistogramData>,
    histogram_mode: HistogramMode,
    hsl_selected_band: usize,
    error_message: Option<String>,
    gpu_error: Arc<Mutex<Option<String>>>,
    show_about: bool,
    show_settings: bool,
    show_develop_panel: bool,
    show_history_panel: bool,
    history: Vec<HistoryStep>,
    history_index: usize,
    slider_drag_start_stack: Option<EditStack>,
    slider_drag_action_name: Option<String>,
    app_config: AppConfig,

    // Zoom, Pan & Full-Resolution Inspection
    zoom_level: f32,
    is_one_to_one: bool,
    pan_offset: Vec2,
    last_fit_width: f32,
    gpu_full_image: Option<GpuImage>,
    gpu_full_texture: Option<wgpu::Texture>,
    egui_full_texture_id: Option<egui::TextureId>,

    // Clipping & Soft Proofing overlays
    show_shadow_clipping: bool,
    show_highlight_clipping: bool,
    soft_proof_space: Option<beam_core::ExportColorSpace>,
    show_gamut_warning: bool,
    show_focus_peaking: bool,

    // Filmstrip & Fullscreen
    filmstrip_visible: bool,
    filmstrip_height: f32,
    is_fullscreen: bool,

    // Settings modal tab & plugins
    settings_tab: SettingsTab,
    plugins: Vec<beam_core::PluginManifest>,
    plugin_status: Option<String>,
    pending_plugin_approval: Option<(beam_core::PluginManifest, PathBuf, Option<PathBuf>)>,

    // Presets & Settings Sync
    left_panel_tab: LeftPanelTab,
    user_presets: Vec<Preset>,
    preset_dir: PathBuf,
    hovered_preset: Option<Preset>,
    stack_before_hover: Option<EditStack>,
    show_new_preset_dialog: bool,
    new_preset_name: String,
    new_preset_mask: PresetGroupMask,
    copied_settings: Option<(EditStack, PresetGroupMask)>,
    show_copy_dialog: bool,
    copy_dialog_mask: PresetGroupMask,
    show_sync_dialog: bool,
    sync_dialog_mask: PresetGroupMask,
    sync_dialog_source_photo: Option<(i64, String, EditStack)>,

    // Export dialog & process state
    show_export_dialog: bool,
    show_export_progress: bool,
    export_output_dir: PathBuf,
    export_format_index: usize,
    export_jpeg_quality: u8,
    export_color_space: beam_core::ExportColorSpace,
    export_resize_mode_index: usize,
    export_resize_long_edge: u32,
    export_resize_percentage: f32,
    export_resize_width: u32,
    export_resize_height: u32,
    export_resize_lock_aspect: bool,
    export_sharpening_index: usize,
    export_include_exif: bool,
    export_template: String,
    export_suffix: String,
    export_watermark_enabled: bool,
    export_watermark_text: String,
    export_watermark_logo_path: Option<PathBuf>,
    export_watermark_anchor: beam_media::WatermarkAnchor,
    export_watermark_opacity: f32,
    export_watermark_scale: f32,
    export_targets: Vec<(PathBuf, EditStack)>,
    export_cancel_flag: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    export_progress_data: Option<beam_media::BatchProgress>,
    export_is_running: bool,
    export_status_message: Option<String>,
    logo_texture: egui::TextureHandle,
    pending_project_sidecar: Option<(PathBuf, Sidecar)>,
    last_saved_stack: Option<EditStack>,
    pending_action: Option<PendingAction>,
    show_unsaved_changes_dialog: bool,
    allow_close: bool,
    decode_generation: u64,
    active_imports: usize,
    snapshots: Vec<HistoryStep>,
    snapshot_name_input: String,
}

/// Action to be executed after unsaved changes confirmation
#[derive(Clone, Debug, PartialEq)]
pub enum PendingAction {
    ExitApp,
    CloseProject,
    OpenFile(PathBuf),
    OpenProject(PathBuf),
    OpenFileDialog,
    OpenProjectDialog,
    ImportFolderDialog,
}

fn compute_wheel_zoom(current_zoom: f32, raw_scroll_y: f32, max_zoom: f32) -> f32 {
    let zoom_mult = 1.12_f32.powf(raw_scroll_y / 40.0).clamp(0.75, 1.35);
    (current_zoom * zoom_mult).clamp(0.2, max_zoom)
}

fn default_export_dir() -> PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        let pic = PathBuf::from(home).join("Pictures");
        if pic.exists() {
            return pic;
        }
    }
    if let Ok(userprofile) = std::env::var("USERPROFILE") {
        let pic = PathBuf::from(userprofile).join("Pictures");
        if pic.exists() {
            return pic;
        }
    }
    std::env::temp_dir()
}

fn generate_and_save_thumb(
    req: &ThumbnailRequest,
    thumb_path: &Path,
) -> std::result::Result<(PathBuf, egui::ColorImage), String> {
    let edit_stack = req
        .sidecar_path
        .as_ref()
        .and_then(|sp| Sidecar::load_from_file(sp).map(|sc| sc.edit_stack).ok());

    let rgba_img =
        beam_media::generate_thumbnail_with_edits(&req.source_path, edit_stack.as_ref(), 256)
            .map_err(|e| e.to_string())?;

    let size = [rgba_img.width() as usize, rgba_img.height() as usize];
    let pixels = rgba_img.as_raw().clone();

    if let Err(e) = beam_media::save_thumbnail(&rgba_img, thumb_path) {
        log::warn!("Failed to save thumbnail to {}: {e}", thumb_path.display());
    }

    Ok((
        thumb_path.to_path_buf(),
        egui::ColorImage::from_rgba_unmultiplied(size, &pixels),
    ))
}

impl BeamApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (tx, rx) = channel();

        let gpu_error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let mut initial_error_message: Option<String> = None;
        let edit_pipeline = cc.wgpu_render_state.as_ref().and_then(|rs| {
            let err_slot = gpu_error.clone();
            rs.device.on_uncaptured_error(Arc::new(move |err| {
                log::error!("GPU uncaptured error: {err}");
                if let Ok(mut guard) = err_slot.lock() {
                    *guard = Some(err.to_string());
                }
            }));
            let lost_slot = gpu_error.clone();
            rs.device.set_device_lost_callback(move |reason, msg| {
                log::error!("GPU device lost ({reason:?}): {msg}");
                if let Ok(mut guard) = lost_slot.lock() {
                    *guard = Some(format!("Device lost ({reason:?}): {msg}"));
                }
            });

            match EditPipeline::new_for_adapter(
                &rs.device,
                &rs.adapter,
                wgpu::TextureFormat::Rgba8Unorm,
            ) {
                Ok(p) => Some(p),
                Err(e) => {
                    log::error!("Failed to initialize GPU EditPipeline: {e}");
                    initial_error_message =
                        Some(t!("gpu_init_error", "error" => e.to_string()).to_string());
                    None
                }
            }
        });

        let catalog_path = default_catalog_path();
        #[allow(clippy::expect_used)] // Unrecoverable if even in-memory SQLite fails at startup
        let library_db = LibraryDb::open(&catalog_path)
            .or_else(|e| {
                log::warn!(
                    "Could not open persistent catalog at {}: {e}. Using in-memory database.",
                    catalog_path.display()
                );
                LibraryDb::open_in_memory()
            })
            .expect("Failed to initialize catalog database");

        let thumbnail_cache_dir = default_thumbnail_cache_dir();
        let _ = std::fs::create_dir_all(&thumbnail_cache_dir);

        let app_config = AppConfig::load();
        set_language(app_config.language);

        let export_output_dir = default_export_dir();

        let thumb_queue: Arc<(Mutex<VecDeque<ThumbnailRequest>>, Condvar)> =
            Arc::new((Mutex::new(VecDeque::new()), Condvar::new()));
        let worker_queue = thumb_queue.clone();
        let worker_tx = tx.clone();
        let worker_thumb_dir = thumbnail_cache_dir.clone();

        thread::spawn(move || {
            let (lock, cvar) = &*worker_queue;
            loop {
                let req = {
                    let mut q = lock.lock().unwrap_or_else(|e| e.into_inner());
                    while q.is_empty() {
                        q = cvar.wait(q).unwrap_or_else(|e| e.into_inner());
                    }
                    q.pop_front()
                };

                let Some(req) = req else { continue };
                let req_id = req.photo_id;

                let thumb_path =
                    beam_media::thumbnail_cache_path(&req.source_path, &worker_thumb_dir);

                let unwind_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if thumb_path.exists() {
                        match image::open(&thumb_path) {
                            Ok(img) => {
                                let rgba = img.to_rgba8();
                                let size = [rgba.width() as usize, rgba.height() as usize];
                                Ok((
                                    thumb_path.clone(),
                                    egui::ColorImage::from_rgba_unmultiplied(
                                        size,
                                        &rgba.into_raw(),
                                    ),
                                ))
                            }
                            Err(_) => generate_and_save_thumb(&req, &thumb_path),
                        }
                    } else {
                        generate_and_save_thumb(&req, &thumb_path)
                    }
                }));

                match unwind_res {
                    Ok(Ok((path, color_image))) => {
                        let _ = worker_tx.send(BackgroundMsg::ThumbnailReady {
                            photo_id: req_id,
                            thumb_path: path.to_string_lossy().to_string(),
                            image: color_image,
                        });
                    }
                    Ok(Err(e)) => {
                        let _ = worker_tx.send(BackgroundMsg::ThumbnailFailed {
                            photo_id: req_id,
                            error: e,
                        });
                    }
                    Err(panic_err) => {
                        log::error!(
                            "Thumbnail worker caught panic for photo {req_id}: {panic_err:?}"
                        );
                        let _ = worker_tx.send(BackgroundMsg::ThumbnailFailed {
                            photo_id: req_id,
                            error: "Thumbnail generation panicked".to_string(),
                        });
                    }
                }
            }
        });

        let preset_dir = default_presets_dir();
        let user_presets = load_user_presets(&preset_dir);

        cc.egui_ctx.set_theme(egui::Theme::Dark);
        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            cc.egui_ctx.style_mut_of(theme, |s| {
                s.spacing.item_spacing = egui::vec2(8.0, 8.0);
                s.spacing.button_padding = egui::vec2(10.0, 6.0);
                s.spacing.indent = 16.0;
                s.spacing.slider_width = 140.0;

                let v = &mut s.visuals;
                v.panel_fill = Color32::from_rgb(22, 23, 28);
                v.window_fill = Color32::from_rgb(26, 28, 34);
                v.faint_bg_color = Color32::from_rgb(18, 19, 23);
                v.extreme_bg_color = Color32::from_rgb(14, 15, 18);
                v.code_bg_color = Color32::from_rgb(18, 19, 23);

                v.window_corner_radius = 8.0.into();
                v.menu_corner_radius = 7.0.into();

                v.widgets.noninteractive.corner_radius = 7.0.into();
                v.widgets.noninteractive.bg_fill = Color32::from_rgb(26, 28, 34);
                v.widgets.noninteractive.bg_stroke =
                    Stroke::new(1.0, Color32::from_rgb(38, 41, 50));
                v.widgets.noninteractive.fg_stroke =
                    Stroke::new(1.0, Color32::from_rgb(185, 190, 202));

                v.widgets.inactive.corner_radius = 7.0.into();
                v.widgets.inactive.bg_fill = Color32::from_rgb(32, 35, 43);
                v.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(46, 50, 62));
                v.widgets.inactive.fg_stroke = Stroke::new(1.0, Color32::from_rgb(215, 220, 230));

                v.widgets.hovered.corner_radius = 7.0.into();
                v.widgets.hovered.bg_fill = Color32::from_rgb(44, 49, 60);
                v.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(70, 78, 96));
                v.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::from_rgb(250, 252, 255));

                v.widgets.active.corner_radius = 7.0.into();
                v.widgets.active.bg_fill = Color32::from_rgb(52, 60, 78);
                v.widgets.active.bg_stroke = Stroke::new(1.0, Color32::from_rgb(90, 110, 150));
                v.widgets.active.fg_stroke = Stroke::new(1.0, Color32::from_rgb(255, 255, 255));

                v.widgets.open.corner_radius = 7.0.into();
                v.widgets.open.bg_fill = Color32::from_rgb(36, 40, 50);
                v.widgets.open.bg_stroke = Stroke::new(1.0, Color32::from_rgb(60, 68, 84));

                v.selection.bg_fill = Color32::from_rgba_unmultiplied(59, 130, 246, 180);
                v.selection.stroke = Stroke::new(1.5, Color32::from_rgb(96, 165, 250));
                v.slider_trailing_fill = true;
            });
        }

        let logo_texture = {
            let color_image =
                match image::load_from_memory(include_bytes!("../../../assets/logo.png")) {
                    Ok(img) => {
                        let rgba = img.to_rgba8();
                        let size = [rgba.width() as usize, rgba.height() as usize];
                        egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw())
                    }
                    Err(e) => {
                        log::error!("Failed to decode embedded logo asset: {e}");
                        egui::ColorImage::filled([1, 1], Color32::TRANSPARENT)
                    }
                };
            cc.egui_ctx
                .load_texture("beam_app_logo", color_image, egui::TextureOptions::LINEAR)
        };

        let active_folder = app_config.last_opened_folder.clone().or_else(|| {
            let home = std::env::var("HOME")
                .or_else(|_| std::env::var("USERPROFILE"))
                .ok()
                .map(PathBuf::from)?;
            let pictures = home.join("Pictures");
            if pictures.exists() {
                Some(pictures)
            } else {
                Some(home)
            }
        });
        let subdirectories = active_folder
            .as_ref()
            .map(|f| beam_library::list_subdirectories(f))
            .unwrap_or_default();

        let mut library_state = LibraryViewState {
            logo_texture: Some(logo_texture.clone()),
            active_folder: active_folder.clone(),
            bookmarked_folders: app_config.bookmarked_folders.clone(),
            subdirectories,
            ..Default::default()
        };
        if let Some(ref folder) = active_folder {
            library_state.filter.folder_path = Some(folder.clone());
            library_state.filter.recursive = app_config.recursive_browse;
        }

        let mut app = Self {
            current_view: AppView::Welcome,
            library_db,
            library_state,
            compare_state: CompareState::default(),
            thumbnail_cache_dir,
            thumb_queue,
            current_image: None,
            current_path: None,
            current_metadata: None,
            edit_stack: EditStack::default(),
            sidecar_path: None,
            sidecar_status: "No image".to_string(),
            edit_pipeline,
            gpu_proxy_image: None,
            gpu_display_texture: None,
            egui_texture_id: None,
            gpu_before_texture: None,
            egui_before_texture_id: None,
            texture_aspect_ratio: 1.0,
            before_after_mode: BeforeAfterMode::Normal,
            split_view_divider: 0.5,
            crop_mode_active: false,
            spot_mode_active: false,
            selected_spot_id: None,
            spot_tool_mode: beam_core::sidecar::SpotMode::Heal,
            spot_tool_radius: 0.025,
            spot_tool_feather: 0.55,
            spot_tool_opacity: 1.0,
            next_spot_id: 1,
            wb_eyedropper_active: false,
            active_curve_channel: 0,
            selected_mask_id: None,
            show_mask_overlay: true,
            next_mask_id: 1,
            tx,
            rx,
            is_loading: false,
            loading_filename: None,
            histogram_data: None,
            histogram_mode: HistogramMode::Rgb,
            hsl_selected_band: 0,
            error_message: initial_error_message,
            gpu_error,
            show_about: false,
            show_settings: false,
            show_develop_panel: app_config.show_develop_panel,
            show_history_panel: app_config.show_history_panel,
            zoom_level: 1.0,
            is_one_to_one: false,
            pan_offset: Vec2::ZERO,
            last_fit_width: 0.0,
            gpu_full_image: None,
            gpu_full_texture: None,
            egui_full_texture_id: None,
            show_shadow_clipping: false,
            show_highlight_clipping: false,
            soft_proof_space: None,
            show_gamut_warning: false,
            show_focus_peaking: false,
            filmstrip_visible: app_config.filmstrip_visible,
            filmstrip_height: app_config.filmstrip_height.unwrap_or(110.0),
            is_fullscreen: false,
            settings_tab: SettingsTab::General,
            plugins: beam_core::discover_plugins(&beam_core::default_plugins_dir()),
            plugin_status: None,
            pending_plugin_approval: None,
            left_panel_tab: LeftPanelTab::Presets,
            user_presets,
            preset_dir,
            hovered_preset: None,
            stack_before_hover: None,
            show_new_preset_dialog: false,
            new_preset_name: String::new(),
            new_preset_mask: PresetGroupMask::default(),
            copied_settings: None,
            show_copy_dialog: false,
            copy_dialog_mask: PresetGroupMask::default(),
            show_sync_dialog: false,
            sync_dialog_mask: PresetGroupMask::default(),
            sync_dialog_source_photo: None,
            history: vec![HistoryStep::new("Initial", EditStack::default())],
            history_index: 0,
            slider_drag_start_stack: None,
            slider_drag_action_name: None,
            app_config,
            show_export_dialog: false,
            show_export_progress: false,
            export_output_dir,
            export_format_index: 0,
            export_jpeg_quality: 90,
            export_color_space: beam_core::ExportColorSpace::Srgb,
            export_resize_mode_index: 0,
            export_resize_long_edge: 2048,
            export_resize_percentage: 100.0,
            export_resize_width: 1920,
            export_resize_height: 1080,
            export_resize_lock_aspect: true,
            export_sharpening_index: 0,
            export_include_exif: true,
            export_template: "{name}".to_string(),
            export_suffix: "_beam".to_string(),
            export_watermark_enabled: false,
            export_watermark_text: String::new(),
            export_watermark_logo_path: None,
            export_watermark_anchor: beam_media::WatermarkAnchor::BottomRight,
            export_watermark_opacity: 0.65,
            export_watermark_scale: 0.12,
            export_targets: Vec::new(),
            export_cancel_flag: None,
            export_progress_data: None,
            export_is_running: false,
            export_status_message: None,
            logo_texture,
            pending_project_sidecar: None,
            last_saved_stack: None,
            pending_action: None,
            show_unsaved_changes_dialog: false,
            allow_close: false,
            decode_generation: 0,
            active_imports: 0,
            snapshots: Vec::new(),
            snapshot_name_input: String::new(),
        };

        if let Some(ref folder) = app.library_state.active_folder.clone() {
            if folder.exists() {
                app.import_folder_path(folder.clone());
            }
        }

        app
    }

    /// Navigate to a folder in the file browser and scan its photos
    /// Process messages from the background decoding and import threads
    fn check_background_messages(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if let Ok(mut guard) = self.gpu_error.lock() {
            if let Some(msg) = guard.take() {
                self.error_message = Some(t!("gpu_runtime_error", "error" => msg).to_string());
            }
        }
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                BackgroundMsg::Started(gen_id, path) => {
                    if gen_id != self.decode_generation {
                        continue;
                    }
                    self.is_loading = true;
                    self.loading_filename = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(|s| s.to_string());
                    self.current_path = Some(path.clone());
                    self.error_message = None;

                    // Compute sidecar path and load existing edits if present
                    let (sidecar_p, loaded_sidecar) =
                        if let Some((proj_p, sc)) = self.pending_project_sidecar.take() {
                            (proj_p, Some(sc))
                        } else if let Some(existing_p) = Sidecar::find_sidecar_for(&path) {
                            let sc = Sidecar::load_from_file(&existing_p).ok();
                            (Sidecar::path_for(&path), sc)
                        } else {
                            (Sidecar::path_for(&path), None)
                        };

                    if let Some(sidecar) = loaded_sidecar {
                        self.edit_stack = sidecar.edit_stack;
                        self.history = sidecar.history;
                        self.history_index = sidecar.history_index;
                        self.snapshots = sidecar.snapshots;
                        self.sidecar_status = t!("status_ready");
                    } else {
                        self.edit_stack = EditStack::default();
                        self.history = vec![HistoryStep::new(
                            t!("history_initial"),
                            EditStack::default(),
                        )];
                        self.history_index = 0;
                        self.snapshots.clear();
                        self.sidecar_status = t!("status_ready");
                    }
                    self.next_mask_id = self
                        .edit_stack
                        .masks
                        .iter()
                        .map(|m| m.id)
                        .max()
                        .unwrap_or(0)
                        .saturating_add(1);
                    self.selected_mask_id = None;
                    self.next_spot_id = self
                        .edit_stack
                        .spots
                        .iter()
                        .map(|s| s.id)
                        .max()
                        .unwrap_or(0)
                        .saturating_add(1);
                    self.selected_spot_id = None;
                    self.slider_drag_start_stack = None;
                    self.slider_drag_action_name = None;
                    self.sidecar_path = Some(sidecar_p);
                    self.last_saved_stack = Some(self.edit_stack.clone());
                    ctx.request_repaint();
                }
                BackgroundMsg::Success(gen_id, decoded) => {
                    if gen_id != self.decode_generation {
                        continue;
                    }
                    self.is_loading = false;
                    self.loading_filename = None;
                    self.current_metadata = Some(decoded.metadata.clone());
                    self.upload_proxy_and_render(frame, *decoded);
                    ctx.request_repaint();
                }
                BackgroundMsg::DecodeError { gen_id, msg } => {
                    if gen_id != self.decode_generation {
                        continue;
                    }
                    self.is_loading = false;
                    self.loading_filename = None;
                    self.error_message = Some(msg);
                    ctx.request_repaint();
                }
                BackgroundMsg::Error(err_msg) => {
                    self.active_imports = self.active_imports.saturating_sub(1);
                    if self.active_imports == 0 {
                        self.library_state.is_importing = false;
                        self.library_state.import_status = None;
                    }
                    self.error_message = Some(err_msg);
                    ctx.request_repaint();
                }
                BackgroundMsg::ImportComplete { count, folder } => {
                    self.active_imports = self.active_imports.saturating_sub(1);
                    if self.active_imports == 0 {
                        self.library_state.is_importing = false;
                        self.library_state.import_status = None;
                    }
                    if let Some(folder) = folder {
                        if self.library_state.active_folder.as_ref() == Some(&folder) {
                            self.library_state.subdirectories =
                                beam_library::list_subdirectories(&folder);
                        }
                    }
                    self.library_state.needs_refresh = true;
                    log::info!("Imported {count} photos into catalog");
                    ctx.request_repaint();
                }
                BackgroundMsg::ExportProgress(progress) => {
                    self.export_progress_data = Some(progress);
                    ctx.request_repaint();
                }
                BackgroundMsg::ExportFinished {
                    success_count,
                    total,
                    cancelled,
                } => {
                    self.export_is_running = false;
                    self.export_cancel_flag = None;
                    self.export_status_message = if cancelled {
                        Some(t!(
                            "export_cancelled",
                            "count" => success_count,
                            "total" => total
                        ))
                    } else {
                        Some(t!(
                            "export_complete",
                            "count" => success_count,
                            "total" => total
                        ))
                    };
                    ctx.request_repaint();
                }
                BackgroundMsg::ThumbnailReady {
                    photo_id,
                    thumb_path,
                    image,
                } => {
                    let tex = ctx.load_texture(
                        format!("thumb_{photo_id}"),
                        image,
                        egui::TextureOptions::LINEAR,
                    );
                    self.library_state
                        .insert_thumbnail(photo_id, ThumbnailStatus::Ready(tex));
                    let _ = self.library_db.update_thumbnail_path(photo_id, &thumb_path);
                    ctx.request_repaint();
                }
                BackgroundMsg::ThumbnailFailed { photo_id, error } => {
                    log::warn!("Thumbnail generation failed for photo {photo_id}: {error}");
                    self.library_state
                        .insert_thumbnail(photo_id, ThumbnailStatus::Failed(error));
                    ctx.request_repaint();
                }
                BackgroundMsg::PluginFinished(msg) => {
                    self.plugin_status = Some(msg);
                    ctx.request_repaint();
                }
            }
        }
    }

    /// Upload proxy buffer to GPU and render edit pipeline
    /// Push a new history step onto the history stack.
    pub fn push_history_step(&mut self, name: impl Into<String>) {
        let name_str = name.into();
        if self.history.is_empty() {
            self.history.push(HistoryStep::new(
                t!("history_initial"),
                EditStack::default(),
            ));
        }

        if self.history_index + 1 < self.history.len() {
            self.history.truncate(self.history_index + 1);
        }

        self.history
            .push(HistoryStep::new(name_str, self.edit_stack.clone()));
        self.history_index = self.history.len() - 1;

        if self.history.len() > MAX_HISTORY_STEPS {
            self.history.remove(1);
            self.history_index = self.history.len() - 1;
        }
        self.save_sidecar();
    }

    /// Undo to previous history step
    pub fn undo(&mut self, frame: &mut eframe::Frame) {
        if self.history_index > 0 && !self.history.is_empty() {
            self.history_index -= 1;
            self.edit_stack = self.history[self.history_index].stack.clone();
            self.re_render_edits(frame);
            self.save_sidecar();
        }
    }

    /// Redo to next history step
    pub fn redo(&mut self, frame: &mut eframe::Frame) {
        if self.history_index + 1 < self.history.len() {
            self.history_index += 1;
            self.edit_stack = self.history[self.history_index].stack.clone();
            self.re_render_edits(frame);
            self.save_sidecar();
        }
    }

    /// Jump directly to a step by index
    pub fn jump_to_history_step(&mut self, frame: &mut eframe::Frame, index: usize) {
        if index < self.history.len() {
            self.history_index = index;
            self.edit_stack = self.history[index].stack.clone();
            self.re_render_edits(frame);
            self.save_sidecar();
        }
    }

    /// Paste settings from clipboard to current image
    pub fn paste_settings(&mut self, frame: &mut eframe::Frame) {
        if let Some((src_stack, mask)) = &self.copied_settings {
            let preset = Preset::from_stack("clipboard", "Clipboard", src_stack, *mask);
            preset.apply_to(&mut self.edit_stack);
            self.push_history_step(t!("history_paste_settings"));
            self.re_render_edits(frame);
        }
    }

    /// Import preset file via file picker
    pub fn import_preset_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("beaM Preset", &["ron"])
            .pick_file()
        {
            if let Ok(content) = std::fs::read_to_string(&path) {
                if let Ok(preset) = Preset::from_ron_str(&content) {
                    let _ = save_user_preset(&preset, &self.preset_dir);
                    self.user_presets = load_user_presets(&self.preset_dir);
                }
            }
        }
    }

    /// Toggle Before/After view
    pub fn toggle_before_after(&mut self) {
        self.before_after_mode = match self.before_after_mode {
            BeforeAfterMode::Normal => BeforeAfterMode::Toggle,
            BeforeAfterMode::Toggle => BeforeAfterMode::Normal,
            BeforeAfterMode::SplitView => BeforeAfterMode::Normal,
            BeforeAfterMode::SideBySide => BeforeAfterMode::Normal,
        };
    }

    /// Persist current edit stack and history to the sidecar file on disk
    fn save_sidecar(&mut self) {
        if let Some(path) = &self.current_path {
            let sidecar_p = self
                .sidecar_path
                .clone()
                .unwrap_or_else(|| Sidecar::path_for(path));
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

            if let Err(e) = sidecar.save_to_file(&sidecar_p) {
                log::error!("Failed to save sidecar to {}: {e}", sidecar_p.display());
                self.sidecar_status = t!("status_save_error", "error" => e.to_string());
            } else {
                self.sidecar_path = Some(sidecar_p);
                self.last_saved_stack = Some(self.edit_stack.clone());
                self.sidecar_status = t!("status_saved");
                if let Some(photo_id) = self.library_state.selected_photo_id {
                    self.library_state.thumbnail_status.remove(&photo_id);
                    let new_thumb_path =
                        beam_media::thumbnail_cache_path(path, &self.thumbnail_cache_dir);
                    let _ = std::fs::remove_file(&new_thumb_path);
                    let _ = self
                        .library_db
                        .update_thumbnail_path(photo_id, &new_thumb_path.to_string_lossy());
                }
            }
        }
    }

    /// Queue a batch of thumbnail generation requests, prioritizing visible items
    pub fn queue_thumbnail_requests(&self, requests: Vec<ThumbnailRequest>) {
        if requests.is_empty() {
            return;
        }
        let (lock, cvar) = &*self.thumb_queue;
        let mut q = lock.lock().unwrap_or_else(|e| e.into_inner());
        for req in requests {
            if !q.iter().any(|r| r.photo_id == req.photo_id) {
                if q.len() >= 500 {
                    q.pop_back();
                }
                q.push_front(req);
            }
        }
        cvar.notify_all();
    }

    /// Invalidate disk cache and rebuild all thumbnails from scratch
    pub fn rebuild_thumbnails(&mut self) {
        // 1. Clear thumbnail worker queue
        {
            let (lock, _) = &*self.thumb_queue;
            let mut q = lock.lock().unwrap_or_else(|e| e.into_inner());
            q.clear();
        }

        // 2. Clear disk cache files on a background thread so UI stays responsive
        let cache_dir = self.thumbnail_cache_dir.clone();
        std::thread::spawn(move || {
            if let Ok(entries) = std::fs::read_dir(&cache_dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_file() {
                        let _ = std::fs::remove_file(p);
                    }
                }
            }
        });

        // 3. Clear SQLite thumbnail paths
        let _ = self.library_db.clear_all_thumbnails();

        // 4. Reset in-memory textures and status
        self.library_state.thumbnail_status.clear();
        self.library_state.thumbnail_order.clear();
        self.library_state.needs_refresh = true;
    }
}

impl eframe::App for BeamApp {
    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        self.save_session_state();
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        // Intercept window close request if there are unsaved changes
        if ctx.input(|i| i.viewport().close_requested())
            && !self.allow_close
            && self.has_unsaved_changes()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending_action = Some(PendingAction::ExitApp);
            self.show_unsaved_changes_dialog = true;
        }

        self.check_background_messages(&ctx, frame);

        // Handle drag-and-drop of photos or folders onto the window
        let dropped_files = ctx.input(|i| i.raw.dropped_files.clone());
        if !dropped_files.is_empty() {
            for dropped in dropped_files {
                let path = dropped.path();
                if !path.as_os_str().is_empty() {
                    let path_buf = path.to_path_buf();
                    if path_buf.is_dir() {
                        self.browse_folder(path_buf);
                    } else if path_buf.is_file() {
                        let ext = path_buf
                            .extension()
                            .and_then(|s| s.to_str())
                            .unwrap_or("")
                            .to_ascii_lowercase();
                        if ext == "beam" || path_buf.to_string_lossy().ends_with(".beam.ron") {
                            self.request_load_project_file(path_buf);
                        } else {
                            self.request_load_file_path(path_buf);
                        }
                        break;
                    }
                }
            }
        }

        // Top menu bar
        Panel::top("menu_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.image(egui::load::SizedTexture::new(
                    self.logo_texture.id(),
                    Vec2::new(18.0, 18.0),
                ));
                ui.add_space(4.0);
                ui.label(RichText::new(APP_NAME).strong().size(14.5));
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(4.0);

                MenuBar::new().ui(ui, |ui| {
                    ui.menu_button(t!("menu_file"), |ui| {
                        if ui.button(t!("menu_import_folder_shortcut")).clicked() {
                            self.request_import_folder_dialog();
                        }
                        if ui.button(t!("menu_open_photo_shortcut")).clicked() {
                            self.request_open_file_dialog();
                        }
                        if ui.button(t!("menu_open_project_shortcut")).clicked() {
                            self.request_open_project_dialog();
                        }
                        ui.separator();
                        let can_save = self.current_image.is_some() || self.current_path.is_some();
                        if ui
                            .add_enabled(
                                can_save,
                                egui::Button::new(t!("menu_save_project_shortcut")),
                            )
                            .clicked()
                        {
                            self.save_project();
                        }
                        if ui
                            .add_enabled(
                                can_save,
                                egui::Button::new(t!("menu_save_project_as_shortcut")),
                            )
                            .clicked()
                        {
                            self.save_project_as_dialog();
                        }
                        let can_close = self.current_image.is_some() || self.current_path.is_some();
                        if ui
                            .add_enabled(
                                can_close,
                                egui::Button::new(t!("menu_close_project_shortcut")),
                            )
                            .clicked()
                        {
                            self.request_close_project();
                        }
                        ui.separator();
                        let can_export = (self.current_view == AppView::Develop
                            && self.current_image.is_some())
                            || (self.current_view == AppView::Library
                                && !self.library_state.photos.is_empty());
                        if ui
                            .add_enabled(can_export, egui::Button::new(t!("menu_export_shortcut")))
                            .clicked()
                        {
                            self.open_export_dialog();
                        }
                        ui.separator();
                        if ui.button(t!("menu_quit")).clicked() {
                            self.request_exit(ui.ctx());
                        }
                    });

                    ui.menu_button(t!("menu_edit"), |ui| {
                        let can_undo = self.history_index > 0 && !self.history.is_empty();
                        if ui
                            .add_enabled(can_undo, egui::Button::new(t!("menu_undo")))
                            .clicked()
                        {
                            self.undo(frame);
                            ui.close();
                        }
                        let can_redo = self.history_index + 1 < self.history.len();
                        if ui
                            .add_enabled(can_redo, egui::Button::new(t!("menu_redo")))
                            .clicked()
                        {
                            self.redo(frame);
                            ui.close();
                        }
                        ui.separator();
                        let can_copy = self.current_image.is_some();
                        if ui
                            .add_enabled(
                                can_copy,
                                egui::Button::new(format!("{} (Ctrl+C)", t!("menu_copy_settings"))),
                            )
                            .clicked()
                        {
                            self.show_copy_dialog = true;
                            self.copy_dialog_mask = PresetGroupMask::default();
                            ui.close();
                        }
                        let can_paste =
                            self.copied_settings.is_some() && self.current_image.is_some();
                        if ui
                            .add_enabled(
                                can_paste,
                                egui::Button::new(format!(
                                    "{} (Ctrl+V)",
                                    t!("menu_paste_settings")
                                )),
                            )
                            .clicked()
                        {
                            self.paste_settings(frame);
                            ui.close();
                        }
                        ui.separator();
                        if ui.button(t!("menu_settings")).clicked() {
                            self.show_settings = true;
                            ui.close();
                        }
                    });

                    ui.menu_button(t!("menu_library"), |ui| {
                        if ui.button(t!("menu_import_folder_shortcut")).clicked() {
                            self.request_import_folder_dialog();
                        }
                        ui.separator();
                        if ui
                            .button(t!("menu_rebuild_thumbnails"))
                            .on_hover_text(t!("menu_rebuild_thumbnails_tooltip"))
                            .clicked()
                        {
                            self.rebuild_thumbnails();
                        }
                    });

                    ui.menu_button(t!("menu_view"), |ui| {
                        ui.selectable_value(
                            &mut self.current_view,
                            AppView::Welcome,
                            t!("menu_view_welcome"),
                        );
                        ui.selectable_value(
                            &mut self.current_view,
                            AppView::Library,
                            t!("menu_view_library"),
                        );
                        let can_compare = self.library_state.photos.len() >= 2;
                        if ui
                            .add_enabled(
                                can_compare,
                                egui::Button::selectable(
                                    self.current_view == AppView::Compare,
                                    t!("compare_title"),
                                ),
                            )
                            .clicked()
                        {
                            let ids: Vec<i64> = self
                                .library_state
                                .photos
                                .iter()
                                .filter(|p| self.library_state.selected_photo_ids.contains(&p.id))
                                .map(|p| p.id)
                                .collect();
                            self.compare_state
                                .open_with(ids, &self.library_state.photos);
                            self.current_view = AppView::Compare;
                        }
                        ui.selectable_value(
                            &mut self.current_view,
                            AppView::Develop,
                            t!("menu_view_develop"),
                        );
                        ui.separator();
                        if ui
                            .checkbox(&mut self.show_develop_panel, t!("menu_develop_panel"))
                            .changed()
                        {
                            self.save_session_state();
                        }
                        if ui
                            .checkbox(&mut self.show_history_panel, t!("menu_history_panel"))
                            .changed()
                        {
                            self.save_session_state();
                        }
                    });

                    ui.menu_button(t!("menu_help"), |ui| {
                        if ui.button(t!("menu_about")).clicked() {
                            self.show_about = true;
                        }
                    });
                });

                // Right: Mode Switcher (Library / Develop) Segmented Pill Control
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(4.0);
                    let is_lib = self.current_view == AppView::Library;
                    let is_dev = self.current_view == AppView::Develop;

                    egui::Frame::new()
                        .fill(Color32::from_rgb(17, 18, 23))
                        .stroke(Stroke::new(1.0, Color32::from_rgb(38, 41, 52)))
                        .corner_radius(6.0)
                        .inner_margin(egui::Margin::symmetric(2, 2))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;

                                let (dev_bg, dev_stroke, dev_fg) = if is_dev {
                                    (
                                        Color32::from_rgb(46, 56, 78),
                                        Stroke::new(1.0, Color32::from_rgb(70, 92, 138)),
                                        Color32::from_rgb(250, 252, 255),
                                    )
                                } else {
                                    (
                                        Color32::TRANSPARENT,
                                        Stroke::NONE,
                                        Color32::from_rgb(160, 166, 178),
                                    )
                                };
                                let dev_btn = egui::Button::new(
                                    RichText::new(format!("{} (D)", t!("view_develop")))
                                        .size(11.5)
                                        .color(dev_fg)
                                        .strong(),
                                )
                                .fill(dev_bg)
                                .stroke(dev_stroke)
                                .corner_radius(4.0);
                                if ui.add(dev_btn).clicked() {
                                    self.current_view = AppView::Develop;
                                }

                                let (lib_bg, lib_stroke, lib_fg) = if is_lib {
                                    (
                                        Color32::from_rgb(46, 56, 78),
                                        Stroke::new(1.0, Color32::from_rgb(70, 92, 138)),
                                        Color32::from_rgb(250, 252, 255),
                                    )
                                } else {
                                    (
                                        Color32::TRANSPARENT,
                                        Stroke::NONE,
                                        Color32::from_rgb(160, 166, 178),
                                    )
                                };
                                let lib_btn = egui::Button::new(
                                    RichText::new(format!("{} (G)", t!("view_library")))
                                        .size(11.5)
                                        .color(lib_fg)
                                        .strong(),
                                )
                                .fill(lib_bg)
                                .stroke(lib_stroke)
                                .corner_radius(4.0);
                                if ui.add(lib_btn).clicked() {
                                    self.current_view = AppView::Library;
                                }

                                let is_wel = self.current_view == AppView::Welcome;
                                let (wel_bg, wel_stroke, wel_fg) = if is_wel {
                                    (
                                        Color32::from_rgb(44, 37, 26),
                                        Stroke::new(1.0, Color32::from_rgb(138, 108, 58)),
                                        Color32::from_rgb(214, 168, 92),
                                    )
                                } else {
                                    (
                                        Color32::TRANSPARENT,
                                        Stroke::NONE,
                                        Color32::from_rgb(160, 166, 178),
                                    )
                                };
                                let wel_btn = egui::Button::new(
                                    RichText::new(t!("view_welcome"))
                                        .size(11.5)
                                        .color(wel_fg)
                                        .strong(),
                                )
                                .fill(wel_bg)
                                .stroke(wel_stroke)
                                .corner_radius(4.0);
                                if ui.add(wel_btn).clicked() {
                                    self.current_view = AppView::Welcome;
                                }
                            });
                        });
                });
            });
        });

        // Global Keyboard shortcuts
        let typing = ctx.egui_wants_keyboard_input();
        if ctx.input(|i| {
            (i.modifiers.command || i.modifiers.ctrl)
                && i.modifiers.shift
                && i.key_pressed(egui::Key::Z)
        }) || ctx
            .input(|i| (i.modifiers.command || i.modifiers.ctrl) && i.key_pressed(egui::Key::Y))
        {
            self.redo(frame);
            ctx.request_repaint();
        } else if ctx
            .input(|i| (i.modifiers.command || i.modifiers.ctrl) && i.key_pressed(egui::Key::Z))
        {
            self.undo(frame);
            ctx.request_repaint();
        }

        if !typing
            && ctx.input(|i| {
                i.key_pressed(egui::Key::Backslash) && !i.modifiers.command && !i.modifiers.ctrl
            })
        {
            if self.crop_mode_active {
                self.crop_mode_active = false;
                self.re_render_edits(frame);
            }
            self.toggle_before_after();
            ctx.request_repaint();
        }

        if self.current_view == AppView::Develop {
            if ctx.input(|i| {
                (i.modifiers.command || i.modifiers.ctrl)
                    && !i.modifiers.shift
                    && i.key_pressed(egui::Key::C)
            }) {
                if self.current_image.is_some() {
                    self.show_copy_dialog = true;
                    self.copy_dialog_mask = PresetGroupMask::default();
                }
            } else if ctx.input(|i| {
                (i.modifiers.command || i.modifiers.ctrl)
                    && !i.modifiers.shift
                    && i.key_pressed(egui::Key::V)
            }) {
                if self.current_image.is_some() {
                    self.paste_settings(frame);
                    ctx.request_repaint();
                }
            } else if !typing
                && ctx.input(|i| {
                    let is_lr = self.app_config.shortcuts.profile == ShortcutProfile::Lightroom;
                    let crop_key = if is_lr { egui::Key::R } else { egui::Key::C };
                    i.key_pressed(crop_key) && !i.modifiers.command && !i.modifiers.ctrl
                })
            {
                self.crop_mode_active = !self.crop_mode_active;
                if self.crop_mode_active {
                    self.spot_mode_active = false;
                    self.before_after_mode = BeforeAfterMode::Normal;
                }
                self.re_render_edits(frame);
                ctx.request_repaint();
            } else if !typing
                && self.app_config.shortcuts.profile == ShortcutProfile::Lightroom
                && ctx.input(|i| {
                    i.key_pressed(egui::Key::Q) && !i.modifiers.command && !i.modifiers.ctrl
                })
            {
                self.spot_mode_active = !self.spot_mode_active;
                if self.spot_mode_active {
                    self.crop_mode_active = false;
                    self.before_after_mode = BeforeAfterMode::Normal;
                }
                ctx.request_repaint();
            } else if !typing
                && self.crop_mode_active
                && ctx.input(|i| {
                    (i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Escape))
                        && !i.modifiers.command
                        && !i.modifiers.ctrl
                })
            {
                self.crop_mode_active = false;
                self.re_render_edits(frame);
                ctx.request_repaint();
            } else if !typing
                && self.spot_mode_active
                && ctx.input(|i| {
                    (i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Escape))
                        && !i.modifiers.command
                        && !i.modifiers.ctrl
                })
            {
                self.spot_mode_active = false;
                ctx.request_repaint();
            }
        }

        if !typing
            && ctx
                .input(|i| i.key_pressed(egui::Key::G) && !i.modifiers.command && !i.modifiers.ctrl)
        {
            if self.crop_mode_active {
                self.crop_mode_active = false;
                self.re_render_edits(frame);
            }
            self.current_view = AppView::Library;
        }
        if !typing
            && ctx
                .input(|i| i.key_pressed(egui::Key::D) && !i.modifiers.command && !i.modifiers.ctrl)
        {
            self.current_view = AppView::Develop;
        }
        if ctx.input(|i| {
            (i.modifiers.command || i.modifiers.ctrl)
                && !i.modifiers.shift
                && i.key_pressed(egui::Key::W)
        }) {
            self.request_close_project();
        }
        if ctx.input(|i| {
            (i.modifiers.command || i.modifiers.ctrl)
                && !i.modifiers.shift
                && i.key_pressed(egui::Key::O)
        }) {
            self.request_open_file_dialog();
        }
        if ctx.input(|i| {
            (i.modifiers.command || i.modifiers.ctrl)
                && i.modifiers.shift
                && i.key_pressed(egui::Key::O)
        }) {
            self.request_import_folder_dialog();
        }
        if ctx.input(|i| {
            (i.modifiers.command || i.modifiers.ctrl)
                && i.modifiers.shift
                && i.key_pressed(egui::Key::S)
        }) {
            self.save_project_as_dialog();
        } else if ctx.input(|i| {
            (i.modifiers.command || i.modifiers.ctrl)
                && !i.modifiers.shift
                && i.key_pressed(egui::Key::S)
        }) {
            self.save_project();
        }
        if ctx.input(|i| (i.modifiers.command || i.modifiers.ctrl) && i.key_pressed(egui::Key::E)) {
            self.open_export_dialog();
        }
        if ctx
            .input(|i| (i.modifiers.command || i.modifiers.ctrl) && i.key_pressed(egui::Key::Comma))
        {
            self.show_settings = true;
        }

        // Milestone 13: Ratings (0-5) and Color Labels (6-9)
        if !typing
            && self.current_view != AppView::Welcome
            && !ctx.input(|i| i.modifiers.command || i.modifiers.ctrl || i.modifiers.alt)
        {
            if self.app_config.shortcuts.number_keys_rate {
                if ctx.input(|i| i.key_pressed(egui::Key::Num0)) {
                    self.set_active_photo_rating(0);
                    ctx.request_repaint();
                } else if ctx.input(|i| i.key_pressed(egui::Key::Num1)) {
                    self.set_active_photo_rating(1);
                    ctx.request_repaint();
                } else if ctx.input(|i| i.key_pressed(egui::Key::Num2)) {
                    self.set_active_photo_rating(2);
                    ctx.request_repaint();
                } else if ctx.input(|i| i.key_pressed(egui::Key::Num3)) {
                    self.set_active_photo_rating(3);
                    ctx.request_repaint();
                } else if ctx.input(|i| i.key_pressed(egui::Key::Num4)) {
                    self.set_active_photo_rating(4);
                    ctx.request_repaint();
                } else if ctx.input(|i| i.key_pressed(egui::Key::Num5)) {
                    self.set_active_photo_rating(5);
                    ctx.request_repaint();
                }
            }
            if self.app_config.shortcuts.number_keys_label {
                if ctx.input(|i| i.key_pressed(egui::Key::Num6)) {
                    self.set_active_photo_color_label(ColorLabel::Red);
                    ctx.request_repaint();
                } else if ctx.input(|i| i.key_pressed(egui::Key::Num7)) {
                    self.set_active_photo_color_label(ColorLabel::Yellow);
                    ctx.request_repaint();
                } else if ctx.input(|i| i.key_pressed(egui::Key::Num8)) {
                    self.set_active_photo_color_label(ColorLabel::Green);
                    ctx.request_repaint();
                } else if ctx.input(|i| i.key_pressed(egui::Key::Num9)) {
                    self.set_active_photo_color_label(ColorLabel::Blue);
                    ctx.request_repaint();
                }
            }
        }

        // Milestone 13: Navigation (Left/Right Arrows, PageUp/PageDown)
        if !typing
            && self.current_view != AppView::Welcome
            && self.app_config.shortcuts.arrow_keys_navigate
            && !ctx.input(|i| i.modifiers.command || i.modifiers.ctrl || i.modifiers.alt)
        {
            if ctx
                .input(|i| i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::PageUp))
            {
                if self.current_view == AppView::Compare {
                    self.compare_state
                        .cycle_right(&self.library_state.photos, false);
                } else {
                    self.navigate_photo(false);
                }
                ctx.request_repaint();
            } else if ctx.input(|i| {
                i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::PageDown)
            }) {
                if self.current_view == AppView::Compare {
                    self.compare_state
                        .cycle_right(&self.library_state.photos, true);
                } else {
                    self.navigate_photo(true);
                }
                ctx.request_repaint();
            }
        }

        // Milestone 13: Fullscreen (F11 or F)
        if !typing
            && self.app_config.shortcuts.f_fullscreen
            && ctx.input(|i| {
                (i.key_pressed(egui::Key::F11) || i.key_pressed(egui::Key::F))
                    && !i.modifiers.command
                    && !i.modifiers.ctrl
            })
        {
            self.is_fullscreen = !self.is_fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.is_fullscreen));
            ctx.request_repaint();
        }

        // Milestone 13: Zoom to 100% / Fit (Z)
        if !typing
            && self.app_config.shortcuts.z_zoom
            && self.current_view == AppView::Develop
            && ctx.input(|i| {
                i.key_pressed(egui::Key::Z)
                    && !i.modifiers.command
                    && !i.modifiers.ctrl
                    && !i.modifiers.shift
            })
        {
            self.is_one_to_one = !self.is_one_to_one;
            if self.is_one_to_one {
                if let Some(img) = &self.current_image {
                    if self.last_fit_width > 1.0 {
                        self.zoom_level = (img.width as f32 / self.last_fit_width).max(1.0);
                    }
                }
                self.ensure_full_res_rendered(frame);
            } else {
                self.zoom_level = 1.0;
                self.pan_offset = Vec2::ZERO;
            }
            ctx.request_repaint();
        }

        // Milestone 13: Clipping Warnings toggle (J)
        if !typing
            && self.app_config.shortcuts.j_clipping
            && self.current_view == AppView::Develop
            && ctx
                .input(|i| i.key_pressed(egui::Key::J) && !i.modifiers.command && !i.modifiers.ctrl)
        {
            let next_clipping = !(self.show_highlight_clipping || self.show_shadow_clipping);
            self.show_highlight_clipping = next_clipping;
            self.show_shadow_clipping = next_clipping;
            self.re_render_edits(frame);
            ctx.request_repaint();
        }

        // Bottom status bar
        Panel::bottom("status_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some(path) = &self.current_path {
                    let fname = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("Unknown");
                    ui.label(RichText::new(fname).monospace());

                    if let Some(img) = &self.current_image {
                        ui.separator();
                        ui.label(format!("{} × {} px", img.width, img.height));
                    }

                    if let Some(meta) = &self.current_metadata {
                        if let (Some(make), Some(model)) = (&meta.camera_make, &meta.camera_model) {
                            ui.separator();
                            ui.label(format!("{make} {model}"));
                        }
                    }

                    ui.separator();
                    ui.label(t!("status_sidecar", "status" => &self.sidecar_status));
                } else {
                    ui.label(t!("status_no_image_hint"));
                }

                if self.is_loading {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spinner();
                        if let Some(fname) = &self.loading_filename {
                            ui.label(t!("develop_decoding_with_name", "name" => fname));
                        } else {
                            ui.label(t!("develop_decoding"));
                        }
                    });
                } else if self.current_view == AppView::Develop {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let filmstrip_text = if self.filmstrip_visible {
                            t!("develop_filmstrip")
                        } else {
                            format!("{} (▲)", t!("develop_filmstrip"))
                        };
                        if ui
                            .selectable_label(self.filmstrip_visible, filmstrip_text)
                            .clicked()
                        {
                            self.filmstrip_visible = !self.filmstrip_visible;
                            self.app_config.filmstrip_visible = self.filmstrip_visible;
                            let _ = self.app_config.save();
                        }
                    });
                }
            });
        });

        if self.current_view == AppView::Library && self.error_message.is_some() {
            Panel::top("library_error_banner").show(ui, |ui| {
                let mut clear_error = false;
                if let Some(err) = &self.error_message {
                    ui.horizontal(|ui| {
                        ui.colored_label(Color32::RED, t!("develop_error_title"));
                        ui.label(RichText::new(err).color(Color32::LIGHT_RED));
                        if ui.button(t!("develop_dismiss")).clicked() {
                            clear_error = true;
                        }
                    });
                }
                if clear_error {
                    self.error_message = None;
                }
            });
        }

        match self.current_view {
            AppView::Welcome => {
                let active_photo_name = self
                    .current_path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str());
                let wctx = WelcomeContext {
                    language: self.app_config.language,
                    last_folder: self.app_config.last_opened_folder.as_deref(),
                    has_active_edit: self.current_image.is_some(),
                    active_photo_name,
                    is_importing: self.library_state.is_importing,
                };
                let action =
                    show_welcome_view(ui, &wctx, &mut self.library_state, &self.library_db);
                if !self.library_state.pending_thumbnail_requests.is_empty() {
                    let reqs = std::mem::take(&mut self.library_state.pending_thumbnail_requests);
                    self.queue_thumbnail_requests(reqs);
                }
                match action {
                    WelcomeAction::OpenPhotoDialog => self.request_open_file_dialog(),
                    WelcomeAction::BrowseLibrary => self.current_view = AppView::Library,
                    WelcomeAction::ImportFolderDialog => self.request_import_folder_dialog(),
                    WelcomeAction::OpenLastLocation(folder) => {
                        self.browse_folder(folder);
                        self.current_view = AppView::Library;
                    }
                    WelcomeAction::OpenRecentPhoto(path) => self.request_load_file_path(path),
                    WelcomeAction::OpenAllPhotographs => {
                        self.library_state.active_folder = None;
                        self.library_state.filter = beam_library::LibraryFilter::default();
                        self.library_state.needs_refresh = true;
                        self.current_view = AppView::Library;
                    }
                    WelcomeAction::OpenRecentlyImported => {
                        self.library_state.active_folder = None;
                        self.library_state.filter = beam_library::LibraryFilter {
                            sort_by: beam_library::SortOrder::RecentlyImported,
                            ..Default::default()
                        };
                        self.library_state.needs_refresh = true;
                        self.current_view = AppView::Library;
                    }
                    WelcomeAction::OpenFiveStar => {
                        self.library_state.active_folder = None;
                        self.library_state.filter = beam_library::LibraryFilter {
                            min_rating: 5,
                            ..Default::default()
                        };
                        self.library_state.needs_refresh = true;
                        self.current_view = AppView::Library;
                    }
                    WelcomeAction::OpenSmartCollection(sc) => {
                        self.library_state.active_folder = None;
                        self.library_state.filter = beam_library::LibraryFilter {
                            min_rating: sc.min_rating,
                            color_label: sc.color_label,
                            file_type: sc.file_type,
                            search_query: sc.search_query,
                            tag: sc.tag,
                            ..Default::default()
                        };
                        self.library_state.needs_refresh = true;
                        self.current_view = AppView::Library;
                    }
                    WelcomeAction::OpenBookmarkedFolder(folder) => {
                        self.browse_folder(folder);
                        self.current_view = AppView::Library;
                    }
                    WelcomeAction::OpenSettings => {
                        self.show_settings = true;
                    }
                    WelcomeAction::ChangeLanguage(lang) => {
                        self.app_config.language = lang;
                        set_language(lang);
                        let _ = self.app_config.save();
                    }
                    WelcomeAction::None => {}
                }
            }
            AppView::Library => {
                let action = show_library_view(ui, &mut self.library_state, &self.library_db);
                if !self.library_state.pending_thumbnail_requests.is_empty() {
                    let reqs = std::mem::take(&mut self.library_state.pending_thumbnail_requests);
                    self.queue_thumbnail_requests(reqs);
                }
                match action {
                    LibraryAction::OpenPhoto(path) => {
                        self.request_load_file_path(path);
                    }
                    LibraryAction::SelectFolderDialog => {
                        let choose_title = t!("browser_choose_folder");
                        let mut dialog = rfd::FileDialog::new().set_title(choose_title);
                        if let Some(ref current) = self.library_state.active_folder {
                            if current.exists() {
                                dialog = dialog.set_directory(current);
                            }
                        }
                        if let Some(folder) = dialog.pick_folder() {
                            self.browse_folder(folder);
                        }
                    }
                    LibraryAction::ChangeFolder(folder) => {
                        self.browse_folder(folder);
                    }
                    LibraryAction::ToggleBookmark(folder) => {
                        if let Some(pos) = self
                            .library_state
                            .bookmarked_folders
                            .iter()
                            .position(|p| p == &folder)
                        {
                            self.library_state.bookmarked_folders.remove(pos);
                        } else {
                            self.library_state.bookmarked_folders.push(folder);
                        }
                        self.app_config.bookmarked_folders =
                            self.library_state.bookmarked_folders.clone();
                        let _ = self.app_config.save();
                    }
                    LibraryAction::ToggleRecursive(rec) => {
                        self.library_state.filter.recursive = rec;
                        self.app_config.recursive_browse = rec;
                        let _ = self.app_config.save();
                        if let Some(ref folder) = self.library_state.active_folder {
                            self.import_folder_path(folder.clone());
                        }
                        self.library_state.needs_refresh = true;
                    }
                    LibraryAction::ExportPhotos(paths) => {
                        self.open_export_dialog_with_paths(paths);
                    }
                    LibraryAction::RebuildThumbnails => {
                        self.rebuild_thumbnails();
                    }
                    LibraryAction::SyncSettings => {
                        if let Some(source_id) = self.library_state.selected_photo_id {
                            if let Ok(Some(photo)) = self.library_db.get_photo(source_id) {
                                let path = PathBuf::from(&photo.file_path);
                                let sidecar_p = Sidecar::path_for(&path);
                                let stack = if let Ok(sidecar) = Sidecar::load_from_file(&sidecar_p)
                                {
                                    sidecar.edit_stack
                                } else {
                                    EditStack::default()
                                };
                                let fname = path
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("image")
                                    .to_string();
                                self.sync_dialog_source_photo = Some((source_id, fname, stack));
                                self.sync_dialog_mask = PresetGroupMask::default();
                                self.show_sync_dialog = true;
                            }
                        }
                    }
                    LibraryAction::OpenFileDialog => {
                        self.request_open_file_dialog();
                    }
                    LibraryAction::RelocatePhoto(photo_id, old_path) => {
                        let locate_title = t!("library_locate_title");
                        let mut dialog = rfd::FileDialog::new().set_title(locate_title);
                        if let Some(parent) = old_path.parent() {
                            if parent.exists() {
                                dialog = dialog.set_directory(parent);
                            }
                        }
                        if let Some(name) = old_path.file_name().and_then(|n| n.to_str()) {
                            dialog = dialog.set_file_name(name);
                        }
                        if let Some(new_file) = dialog.pick_file() {
                            let _ = self.library_db.update_photo_path(photo_id, &new_file);
                            if let (Some(old_parent), Some(new_parent)) =
                                (old_path.parent(), new_file.parent())
                            {
                                if old_parent != new_parent {
                                    let _ = self.library_db.relink_folder(old_parent, new_parent);
                                }
                            }
                            self.library_state.needs_refresh = true;
                        }
                    }
                    LibraryAction::RelinkFolder => {
                        let relink_title = t!("library_relink_folder_title");
                        if let Some(new_dir) =
                            rfd::FileDialog::new().set_title(relink_title).pick_folder()
                        {
                            let mut old_dirs = std::collections::HashSet::new();
                            for id in &self.library_state.missing_photo_ids {
                                if let Ok(Some(photo)) = self.library_db.get_photo(*id) {
                                    if let Some(parent) = Path::new(&photo.file_path).parent() {
                                        old_dirs.insert(parent.to_path_buf());
                                    }
                                }
                            }
                            for old_dir in old_dirs {
                                let _ = self.library_db.relink_folder(&old_dir, &new_dir);
                            }
                            self.library_state.needs_refresh = true;
                        }
                    }
                    LibraryAction::CleanMissingPhotos => {
                        let _ = self.library_db.remove_missing_photos();
                        self.library_state.needs_refresh = true;
                    }
                    LibraryAction::RemovePhoto(photo_id) => {
                        let _ = self.library_db.delete_photo(photo_id);
                        self.library_state.needs_refresh = true;
                    }
                    LibraryAction::CreateVirtualCopy(photo_id) => {
                        if let Err(e) = self.library_db.create_virtual_copy(photo_id) {
                            log::error!("Failed to create virtual copy: {e}");
                        } else {
                            self.library_state.needs_refresh = true;
                        }
                    }
                    LibraryAction::OpenVirtualCopy(photo_path, vc_sidecar_path) => {
                        if let Ok(sc) = Sidecar::load_from_file(&vc_sidecar_path) {
                            self.pending_project_sidecar = Some((vc_sidecar_path, sc));
                        }
                        self.request_load_file_path(photo_path);
                    }
                    LibraryAction::DeleteVirtualCopy(copy_id) => {
                        let _ = self.library_db.delete_virtual_copy(copy_id);
                        self.library_state.needs_refresh = true;
                    }
                    LibraryAction::OpenWelcomeHub => {
                        self.current_view = AppView::Welcome;
                    }
                    LibraryAction::OpenCompare(ids) => {
                        self.compare_state
                            .open_with(ids, &self.library_state.photos);
                        self.current_view = AppView::Compare;
                    }
                    LibraryAction::None => {}
                }
            }
            AppView::Compare => {
                match show_compare_view(
                    ui,
                    &mut self.compare_state,
                    &mut self.library_state,
                    &self.library_db,
                ) {
                    CompareAction::Close => {
                        self.current_view = AppView::Library;
                    }
                    CompareAction::OpenInDevelop(path) => {
                        self.request_load_file_path(path);
                    }
                    CompareAction::None => {}
                }
            }
            AppView::Develop => {
                // Left-side History Panel
                if self.show_history_panel && self.current_image.is_some() {
                    Panel::left("develop_history_panel")
                        .resizable(true)
                        .default_size(250.0)
                        .min_size(200.0)
                        .show(ui, |ui| {
                            egui::Frame::new()
                                .fill(Color32::from_rgb(17, 18, 23))
                                .stroke(Stroke::new(1.0, Color32::from_rgb(38, 41, 52)))
                                .corner_radius(6.0)
                                .inner_margin(egui::Margin::symmetric(2, 2))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 2.0;
                                        let tab_w = ((ui.available_width() - 4.0) / 3.0).max(10.0);
                                        let is_presets =
                                            self.left_panel_tab == LeftPanelTab::Presets;
                                        let (p_bg, p_stroke, p_fg) = if is_presets {
                                            (
                                                Color32::from_rgb(46, 56, 78),
                                                Stroke::new(1.0, Color32::from_rgb(70, 92, 138)),
                                                Color32::from_rgb(250, 252, 255),
                                            )
                                        } else {
                                            (
                                                Color32::TRANSPARENT,
                                                Stroke::NONE,
                                                Color32::from_rgb(160, 166, 178),
                                            )
                                        };
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(t!("develop_presets"))
                                                        .size(11.5)
                                                        .color(p_fg)
                                                        .strong(),
                                                )
                                                .fill(p_bg)
                                                .stroke(p_stroke)
                                                .corner_radius(5.0)
                                                .min_size(Vec2::new(tab_w, 24.0)),
                                            )
                                            .clicked()
                                        {
                                            self.left_panel_tab = LeftPanelTab::Presets;
                                        }

                                        let is_hist = self.left_panel_tab == LeftPanelTab::History;
                                        let (h_bg, h_stroke, h_fg) = if is_hist {
                                            (
                                                Color32::from_rgb(46, 56, 78),
                                                Stroke::new(1.0, Color32::from_rgb(70, 92, 138)),
                                                Color32::from_rgb(250, 252, 255),
                                            )
                                        } else {
                                            (
                                                Color32::TRANSPARENT,
                                                Stroke::NONE,
                                                Color32::from_rgb(160, 166, 178),
                                            )
                                        };
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(t!("develop_history"))
                                                        .size(11.5)
                                                        .color(h_fg)
                                                        .strong(),
                                                )
                                                .fill(h_bg)
                                                .stroke(h_stroke)
                                                .corner_radius(5.0)
                                                .min_size(Vec2::new(tab_w, 24.0)),
                                            )
                                            .clicked()
                                        {
                                            self.left_panel_tab = LeftPanelTab::History;
                                        }

                                        let is_snap =
                                            self.left_panel_tab == LeftPanelTab::Snapshots;
                                        let (s_bg, s_stroke, s_fg) = if is_snap {
                                            (
                                                Color32::from_rgb(46, 56, 78),
                                                Stroke::new(1.0, Color32::from_rgb(70, 92, 138)),
                                                Color32::from_rgb(250, 252, 255),
                                            )
                                        } else {
                                            (
                                                Color32::TRANSPARENT,
                                                Stroke::NONE,
                                                Color32::from_rgb(160, 166, 178),
                                            )
                                        };
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(t!("develop_snapshots"))
                                                        .size(11.5)
                                                        .color(s_fg)
                                                        .strong(),
                                                )
                                                .fill(s_bg)
                                                .stroke(s_stroke)
                                                .corner_radius(5.0)
                                                .min_size(Vec2::new(tab_w, 24.0)),
                                            )
                                            .clicked()
                                        {
                                            self.left_panel_tab = LeftPanelTab::Snapshots;
                                        }
                                    });
                                });
                            ui.add_space(4.0);
                            ui.separator();
                            ui.add_space(4.0);

                            match self.left_panel_tab {
                                LeftPanelTab::Presets => {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        let btn_w = ((ui.available_width() - 4.0) / 2.0).max(10.0);
                                        let save_btn = egui::Button::new(
                                            RichText::new(format!("+ {}", t!("preset_save_btn")))
                                                .size(11.5)
                                                .color(Color32::from_rgb(230, 240, 255))
                                                .strong(),
                                        )
                                        .fill(Color32::from_rgb(36, 54, 86))
                                        .stroke(Stroke::new(1.0, Color32::from_rgb(62, 92, 148)))
                                        .corner_radius(5.0)
                                        .min_size(Vec2::new(btn_w, 26.0));
                                        if ui.add(save_btn).clicked() {
                                            self.show_new_preset_dialog = true;
                                            self.new_preset_name = String::new();
                                            self.new_preset_mask = PresetGroupMask::default();
                                        }

                                        let import_btn = egui::Button::new(
                                            RichText::new(t!("preset_import_btn"))
                                                .size(11.5)
                                                .color(Color32::from_rgb(200, 208, 222)),
                                        )
                                        .fill(Color32::from_rgb(26, 28, 36))
                                        .stroke(Stroke::new(1.0, Color32::from_rgb(46, 50, 64)))
                                        .corner_radius(5.0)
                                        .min_size(Vec2::new(btn_w, 26.0));
                                        if ui.add(import_btn).clicked() {
                                            self.import_preset_dialog();
                                        }
                                    });
                                    ui.add_space(6.0);

                                    let mut apply_preset = None;
                                    let mut delete_preset_id = None;
                                    let mut export_preset = None;
                                    let mut current_hovered_preset = None;

                                    egui::ScrollArea::vertical().auto_shrink([false; 2]).show(
                                        ui,
                                        |ui| {
                                            // 1. Built-in Category
                                            ui.label(
                                                RichText::new(
                                                    t!("preset_builtin_category").to_uppercase(),
                                                )
                                                .size(10.5)
                                                .strong()
                                                .color(Color32::from_rgb(130, 136, 150)),
                                            );
                                            ui.add_space(3.0);
                                            for preset in &built_in_presets() {
                                                let localized_name = match preset.name.as_str() {
                                                    "preset_name_neutral" => {
                                                        t!("preset_name_neutral")
                                                    }
                                                    "preset_name_vivid" => t!("preset_name_vivid"),
                                                    "preset_name_matte" => t!("preset_name_matte"),
                                                    "preset_name_bw" => t!("preset_name_bw"),
                                                    "preset_name_warm_film" => {
                                                        t!("preset_name_warm_film")
                                                    }
                                                    "preset_name_cool_cinematic" => {
                                                        t!("preset_name_cool_cinematic")
                                                    }
                                                    "preset_name_punchy_contrast" => {
                                                        t!("preset_name_punchy_contrast")
                                                    }
                                                    "preset_name_moody_landscape" => {
                                                        t!("preset_name_moody_landscape")
                                                    }
                                                    _ => preset.name.clone(),
                                                };
                                                let desc = preset
                                                    .description
                                                    .as_deref()
                                                    .map(|d| match d {
                                                        "preset_desc_neutral" => {
                                                            t!("preset_desc_neutral")
                                                        }
                                                        "preset_desc_vivid" => {
                                                            t!("preset_desc_vivid")
                                                        }
                                                        "preset_desc_matte" => {
                                                            t!("preset_desc_matte")
                                                        }
                                                        "preset_desc_bw" => t!("preset_desc_bw"),
                                                        "preset_desc_warm_film" => {
                                                            t!("preset_desc_warm_film")
                                                        }
                                                        "preset_desc_cool_cinematic" => {
                                                            t!("preset_desc_cool_cinematic")
                                                        }
                                                        "preset_desc_punchy_contrast" => {
                                                            t!("preset_desc_punchy_contrast")
                                                        }
                                                        "preset_desc_moody_landscape" => {
                                                            t!("preset_desc_moody_landscape")
                                                        }
                                                        _ => d.to_string(),
                                                    })
                                                    .unwrap_or_default();

                                                let p_btn = egui::Button::new(
                                                    RichText::new(format!("▸  {localized_name}"))
                                                        .size(11.5)
                                                        .color(Color32::from_rgb(205, 212, 225)),
                                                )
                                                .fill(Color32::TRANSPARENT)
                                                .stroke(Stroke::NONE)
                                                .corner_radius(4.0)
                                                .min_size(Vec2::new(ui.available_width(), 24.0));

                                                let resp = ui.add(p_btn).on_hover_text(format!(
                                                    "{}\n\n{}",
                                                    desc,
                                                    t!("preset_hover_preview")
                                                ));
                                                if resp.hovered() {
                                                    current_hovered_preset = Some(preset.clone());
                                                }
                                                if resp.clicked() {
                                                    apply_preset =
                                                        Some((localized_name, preset.clone()));
                                                }
                                            }

                                            ui.add_space(8.0);
                                            ui.separator();
                                            ui.add_space(4.0);

                                            // 2. User Presets Category
                                            ui.label(
                                                RichText::new(
                                                    t!("preset_user_category").to_uppercase(),
                                                )
                                                .size(10.5)
                                                .strong()
                                                .color(Color32::from_rgb(130, 136, 150)),
                                            );
                                            ui.add_space(3.0);
                                            if self.user_presets.is_empty() {
                                                ui.label(
                                                    RichText::new(t!("preset_empty_user"))
                                                        .weak()
                                                        .size(11.0),
                                                );
                                            } else {
                                                for preset in &self.user_presets {
                                                    ui.horizontal(|ui| {
                                                        ui.spacing_mut().item_spacing.x = 2.0;
                                                        let row_w =
                                                            (ui.available_width() - 52.0).max(10.0);
                                                        let p_btn =
                                                            egui::Button::new(
                                                                RichText::new(format!(
                                                                    "★  {}",
                                                                    preset.name
                                                                ))
                                                                .size(11.5)
                                                                .color(Color32::from_rgb(
                                                                    215, 222, 235,
                                                                )),
                                                            )
                                                            .fill(Color32::TRANSPARENT)
                                                            .stroke(Stroke::NONE)
                                                            .corner_radius(4.0)
                                                            .min_size(Vec2::new(row_w, 24.0));

                                                        let resp = ui.add(p_btn).on_hover_text(t!(
                                                            "preset_hover_preview"
                                                        ));
                                                        if resp.hovered() {
                                                            current_hovered_preset =
                                                                Some(preset.clone());
                                                        }
                                                        if resp.clicked() {
                                                            apply_preset = Some((
                                                                preset.name.clone(),
                                                                preset.clone(),
                                                            ));
                                                        }

                                                        let exp_btn = egui::Button::new(
                                                            RichText::new("↗").size(11.0),
                                                        )
                                                        .fill(Color32::from_rgb(24, 26, 34))
                                                        .stroke(Stroke::new(
                                                            1.0,
                                                            Color32::from_rgb(42, 46, 58),
                                                        ))
                                                        .corner_radius(3.0)
                                                        .min_size(Vec2::new(22.0, 22.0));
                                                        if ui
                                                            .add(exp_btn)
                                                            .on_hover_text(t!("preset_export_btn"))
                                                            .clicked()
                                                        {
                                                            export_preset = Some(preset.clone());
                                                        }

                                                        let del_btn = egui::Button::new(
                                                            RichText::new("✕").size(11.0).color(
                                                                Color32::from_rgb(220, 100, 100),
                                                            ),
                                                        )
                                                        .fill(Color32::from_rgb(28, 20, 20))
                                                        .stroke(Stroke::new(
                                                            1.0,
                                                            Color32::from_rgb(58, 30, 30),
                                                        ))
                                                        .corner_radius(3.0)
                                                        .min_size(Vec2::new(22.0, 22.0));
                                                        if ui
                                                            .add(del_btn)
                                                            .on_hover_text(t!("preset_delete_btn"))
                                                            .clicked()
                                                        {
                                                            delete_preset_id =
                                                                Some(preset.id.clone());
                                                        }
                                                    });
                                                }
                                            }
                                        },
                                    );

                                    // Handle hover preview
                                    if current_hovered_preset != self.hovered_preset {
                                        if let Some(p) = &current_hovered_preset {
                                            let orig_stack = self
                                                .stack_before_hover
                                                .get_or_insert_with(|| self.edit_stack.clone());
                                            let mut preview_stack = orig_stack.clone();
                                            p.apply_to(&mut preview_stack);
                                            self.edit_stack = preview_stack;
                                            self.re_render_edits(frame);
                                        } else if let Some(orig) = self.stack_before_hover.take() {
                                            self.edit_stack = orig;
                                            self.re_render_edits(frame);
                                        }
                                        self.hovered_preset = current_hovered_preset;
                                        ctx.request_repaint();
                                    }

                                    // Handle apply preset click
                                    if let Some((name, preset)) = apply_preset {
                                        if let Some(orig) = self.stack_before_hover.take() {
                                            self.edit_stack = orig;
                                        }
                                        self.hovered_preset = None;
                                        preset.apply_to(&mut self.edit_stack);
                                        self.push_history_step(
                                            t!("history_apply_preset", "name" => name),
                                        );
                                        self.re_render_edits(frame);
                                        ctx.request_repaint();
                                    }

                                    // Handle delete preset
                                    if let Some(id) = delete_preset_id {
                                        let _ = delete_user_preset(&id, &self.preset_dir);
                                        self.user_presets = load_user_presets(&self.preset_dir);
                                    }

                                    // Handle export preset
                                    if let Some(preset) = export_preset {
                                        if let Some(dest) = rfd::FileDialog::new()
                                            .set_file_name(format!("{}.beam.preset.ron", preset.id))
                                            .add_filter("beaM Preset", &["ron"])
                                            .save_file()
                                        {
                                            if let Ok(s) = preset.to_ron_string() {
                                                let _ = std::fs::write(dest, s);
                                            }
                                        }
                                    }
                                }
                                LeftPanelTab::History => {
                                    // If hover was active when switching tabs, restore
                                    if let Some(orig) = self.stack_before_hover.take() {
                                        self.edit_stack = orig;
                                        self.re_render_edits(frame);
                                        self.hovered_preset = None;
                                    }

                                    ui.horizontal(|ui| {
                                        let can_undo =
                                            self.history_index > 0 && !self.history.is_empty();
                                        if ui
                                            .add_enabled(
                                                can_undo,
                                                egui::Button::new(t!("develop_undo_btn")),
                                            )
                                            .clicked()
                                        {
                                            self.undo(frame);
                                        }
                                        let can_redo = self.history_index + 1 < self.history.len();
                                        if ui
                                            .add_enabled(
                                                can_redo,
                                                egui::Button::new(t!("develop_redo_btn")),
                                            )
                                            .clicked()
                                        {
                                            self.redo(frame);
                                        }
                                    });
                                    ui.add_space(4.0);

                                    let mut jump_target = None;
                                    egui::ScrollArea::vertical().auto_shrink([false; 2]).show(
                                        ui,
                                        |ui| {
                                            if self.history.is_empty() {
                                                ui.label(t!("develop_history_empty"));
                                            } else {
                                                for (idx, step) in self.history.iter().enumerate() {
                                                    let is_current = idx == self.history_index;
                                                    let is_past = idx <= self.history_index;

                                                    let label_text = if idx == 0 {
                                                        format!(
                                                            "0. {}",
                                                            t!("develop_history_initial")
                                                        )
                                                    } else {
                                                        format!("{}. {}", idx, step.name)
                                                    };

                                                    let text_color = if is_current {
                                                        Color32::from_rgb(100, 200, 255)
                                                    } else if is_past {
                                                        Color32::WHITE
                                                    } else {
                                                        Color32::GRAY
                                                    };

                                                    let text =
                                                        RichText::new(label_text).color(text_color);
                                                    let response = if is_current {
                                                        ui.selectable_label(true, text.strong())
                                                    } else {
                                                        ui.selectable_label(false, text)
                                                    };

                                                    if response.clicked() {
                                                        jump_target = Some(idx);
                                                    }
                                                }
                                            }
                                        },
                                    );

                                    if let Some(target) = jump_target {
                                        self.jump_to_history_step(frame, target);
                                        ctx.request_repaint();
                                    }
                                }
                                LeftPanelTab::Snapshots => {
                                    if let Some(orig) = self.stack_before_hover.take() {
                                        self.edit_stack = orig;
                                        self.re_render_edits(frame);
                                        self.hovered_preset = None;
                                    }

                                    ui.horizontal(|ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(
                                                &mut self.snapshot_name_input,
                                            )
                                            .hint_text(t!("develop_snapshot_placeholder"))
                                            .desired_width((ui.available_width() - 95.0).max(60.0)),
                                        );
                                        if ui
                                            .button(format!("+ {}", t!("develop_snapshot_save")))
                                            .clicked()
                                        {
                                            let trimmed = self.snapshot_name_input.trim();
                                            let name = if trimmed.is_empty() {
                                                format!("Snapshot {}", self.snapshots.len() + 1)
                                            } else {
                                                trimmed.to_string()
                                            };
                                            self.snapshots.push(HistoryStep::new(
                                                name,
                                                self.edit_stack.clone(),
                                            ));
                                            self.snapshot_name_input.clear();
                                            self.save_sidecar();
                                        }
                                    });
                                    ui.add_space(6.0);

                                    let mut apply_idx: Option<usize> = None;
                                    let mut delete_idx: Option<usize> = None;
                                    egui::ScrollArea::vertical().auto_shrink([false; 2]).show(
                                        ui,
                                        |ui| {
                                            if self.snapshots.is_empty() {
                                                ui.label(
                                                    RichText::new(t!("develop_snapshots_empty"))
                                                        .color(Color32::from_rgb(140, 146, 160))
                                                        .size(12.0),
                                                );
                                            } else {
                                                for (idx, snap) in self.snapshots.iter().enumerate()
                                                {
                                                    ui.horizontal(|ui| {
                                                        let row_w =
                                                            (ui.available_width() - 28.0).max(60.0);
                                                        if ui
                                                            .add_sized(
                                                                [row_w, 24.0],
                                                                egui::Button::new(&snap.name),
                                                            )
                                                            .clicked()
                                                        {
                                                            apply_idx = Some(idx);
                                                        }
                                                        if ui.small_button("×").clicked() {
                                                            delete_idx = Some(idx);
                                                        }
                                                    });
                                                }
                                            }
                                        },
                                    );

                                    if let Some(idx) = apply_idx {
                                        if let Some(snap) = self.snapshots.get(idx).cloned() {
                                            self.edit_stack = snap.stack;
                                            self.re_render_edits(frame);
                                            self.push_history_step(
                                                t!("history_snapshot", "name" => snap.name),
                                            );
                                            ctx.request_repaint();
                                        }
                                    }
                                    if let Some(idx) = delete_idx {
                                        if idx < self.snapshots.len() {
                                            self.snapshots.remove(idx);
                                            self.save_sidecar();
                                        }
                                    }
                                }
                            }
                        });
                }

                self.show_develop_right_panel(ui, &ctx, frame);

                // Filmstrip at bottom of Develop view
                if self.filmstrip_visible && self.current_image.is_some() {
                    Panel::bottom("develop_filmstrip")
                        .resizable(true)
                        .default_size(self.filmstrip_height)
                        .min_size(70.0)
                        .max_size(200.0)
                        .show(ui, |ui| {
                            self.show_develop_filmstrip(ui);
                        });
                }

                // Central viewport panel
                egui::CentralPanel::default().show(ui, |ui| {
                    let mut clear_error = false;
                    if let Some(err) = &self.error_message {
                        ui.group(|ui| {
                            ui.horizontal(|ui| {
                                ui.colored_label(Color32::RED, t!("develop_error_title"));
                                ui.label(RichText::new(err).color(Color32::LIGHT_RED));
                                if ui.button(t!("develop_dismiss")).clicked() {
                                    clear_error = true;
                                }
                            });
                        });
                        ui.add_space(8.0);
                    }
                    if clear_error {
                        self.error_message = None;
                    }

                    let available_size = ui.available_size();

                    if let Some(texture_id) = self.egui_texture_id {
                        // Unified Before / After and Zoom control bar
                        egui::Frame::new()
                            .fill(Color32::from_rgb(18, 20, 26))
                            .stroke(Stroke::new(1.0, Color32::from_rgb(34, 38, 48)))
                            .corner_radius(6.0)
                            .inner_margin(egui::Margin::symmetric(10, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;

                                    ui.label(
                                        RichText::new(t!("develop_before_after"))
                                            .strong()
                                            .size(11.5)
                                            .color(Color32::from_rgb(170, 175, 188)),
                                    );

                                    let tip_toggle = t!("develop_before_toggle_tooltip");
                                    let tip_split = t!("develop_split_tooltip");
                                    let tip_side = t!("develop_side_by_side_tooltip");
                                    let modes = [
                                        (BeforeAfterMode::Normal, t!("develop_mode_normal"), ""),
                                        (
                                            BeforeAfterMode::Toggle,
                                            t!("develop_mode_toggle"),
                                            tip_toggle.as_str(),
                                        ),
                                        (
                                            BeforeAfterMode::SplitView,
                                            t!("develop_mode_split"),
                                            tip_split.as_str(),
                                        ),
                                        (
                                            BeforeAfterMode::SideBySide,
                                            t!("develop_mode_side_by_side"),
                                            tip_side.as_str(),
                                        ),
                                    ];

                                    for (mode, text, tip) in modes {
                                        let is_sel = self.before_after_mode == mode;
                                        let (bg, stroke, fg) = if is_sel {
                                            (
                                                Color32::from_rgb(46, 56, 78),
                                                Stroke::new(1.0, Color32::from_rgb(70, 92, 138)),
                                                Color32::from_rgb(250, 252, 255),
                                            )
                                        } else {
                                            (
                                                Color32::from_rgb(24, 26, 33),
                                                Stroke::new(1.0, Color32::from_rgb(38, 42, 52)),
                                                Color32::from_rgb(165, 170, 182),
                                            )
                                        };
                                        let btn = egui::Button::new(
                                            RichText::new(text).size(11.0).color(fg).strong(),
                                        )
                                        .fill(bg)
                                        .stroke(stroke)
                                        .corner_radius(4.0)
                                        .min_size(Vec2::new(0.0, 22.0));

                                        let mut resp = ui.add(btn);
                                        if !tip.is_empty() {
                                            resp = resp.on_hover_text(tip);
                                        }
                                        if resp.clicked() {
                                            if mode != BeforeAfterMode::Normal
                                                && self.crop_mode_active
                                            {
                                                self.crop_mode_active = false;
                                                self.re_render_edits(frame);
                                            }
                                            self.before_after_mode = mode;
                                        }
                                    }

                                    ui.add_space(2.0);
                                    ui.separator();
                                    ui.add_space(2.0);

                                    // Zoom controls
                                    let is_fit =
                                        !self.is_one_to_one && (self.zoom_level - 1.0).abs() < 0.01;
                                    let (fit_bg, fit_stroke, fit_fg) = if is_fit {
                                        (
                                            Color32::from_rgb(46, 56, 78),
                                            Stroke::new(1.0, Color32::from_rgb(70, 92, 138)),
                                            Color32::from_rgb(250, 252, 255),
                                        )
                                    } else {
                                        (
                                            Color32::from_rgb(24, 26, 33),
                                            Stroke::new(1.0, Color32::from_rgb(38, 42, 52)),
                                            Color32::from_rgb(165, 170, 182),
                                        )
                                    };
                                    let fit_btn = egui::Button::new(
                                        RichText::new(t!("develop_zoom_fit"))
                                            .size(11.0)
                                            .color(fit_fg)
                                            .strong(),
                                    )
                                    .fill(fit_bg)
                                    .stroke(fit_stroke)
                                    .corner_radius(4.0)
                                    .min_size(Vec2::new(0.0, 22.0));

                                    if ui.add(fit_btn).clicked() {
                                        self.is_one_to_one = false;
                                        self.zoom_level = 1.0;
                                        self.pan_offset = Vec2::ZERO;
                                    }

                                    let (one_bg, one_stroke, one_fg) = if self.is_one_to_one {
                                        (
                                            Color32::from_rgb(46, 56, 78),
                                            Stroke::new(1.0, Color32::from_rgb(70, 92, 138)),
                                            Color32::from_rgb(250, 252, 255),
                                        )
                                    } else {
                                        (
                                            Color32::from_rgb(24, 26, 33),
                                            Stroke::new(1.0, Color32::from_rgb(38, 42, 52)),
                                            Color32::from_rgb(165, 170, 182),
                                        )
                                    };
                                    let one_btn = egui::Button::new(
                                        RichText::new(t!("develop_zoom_100"))
                                            .size(11.0)
                                            .color(one_fg)
                                            .strong(),
                                    )
                                    .fill(one_bg)
                                    .stroke(one_stroke)
                                    .corner_radius(4.0)
                                    .min_size(Vec2::new(0.0, 22.0));

                                    if ui.add(one_btn).clicked() {
                                        self.is_one_to_one = true;
                                        if let Some(img) = &self.current_image {
                                            if self.last_fit_width > 1.0 {
                                                self.zoom_level =
                                                    (img.width as f32 / self.last_fit_width).max(1.0);
                                            }
                                        }
                                        self.ensure_full_res_rendered(frame);
                                    }

                                    let current_zoom_pct = (self.zoom_level * 100.0).round() as i32;
                                    let zoom_badge = egui::Button::new(
                                        RichText::new(format!("{current_zoom_pct}%"))
                                            .size(11.0)
                                            .color(Color32::from_rgb(150, 155, 168)),
                                    )
                                    .fill(Color32::from_rgb(22, 24, 30))
                                    .stroke(Stroke::new(1.0, Color32::from_rgb(34, 38, 48)))
                                    .corner_radius(4.0)
                                    .min_size(Vec2::new(42.0, 22.0));
                                    ui.add_enabled(false, zoom_badge);
                                });
                            });
                        ui.add_space(6.0);

                        let before_id = self.egui_before_texture_id.unwrap_or(texture_id);

                        match self.before_after_mode {
                            BeforeAfterMode::Normal => {
                                let available_aspect = available_size.x / available_size.y.max(1.0);
                                let fit_size = if available_aspect > self.texture_aspect_ratio {
                                    Vec2::new(
                                        available_size.y * self.texture_aspect_ratio,
                                        available_size.y,
                                    )
                                } else {
                                    Vec2::new(
                                        available_size.x,
                                        available_size.x / self.texture_aspect_ratio,
                                    )
                                };

                                self.last_fit_width = fit_size.x;
                                let native_zoom = self
                                    .current_image
                                    .as_ref()
                                    .map(|img| (img.width as f32 / fit_size.x.max(1.0)).max(1.0))
                                    .unwrap_or(1.0);
                                let display_size = fit_size * self.zoom_level;
                                let active_tex_id = if self.is_one_to_one {
                                    self.egui_full_texture_id.unwrap_or(texture_id)
                                } else {
                                    texture_id
                                };

                                let (viewport_rect, viewport_resp) = ui.allocate_exact_size(
                                    available_size,
                                    egui::Sense::click_and_drag(),
                                );

                                // Mouse-wheel zoom (read raw Event::MouseWheel so smooth_scroll_delta never compounds across frames)
                                if viewport_resp.hovered() {
                                    let scroll_y: f32 = ctx.input(|i| {
                                        i.events
                                            .iter()
                                            .filter_map(|e| match e {
                                                egui::Event::MouseWheel { delta, unit, .. } => {
                                                    let px = match unit {
                                                        egui::MouseWheelUnit::Point => delta.y,
                                                        egui::MouseWheelUnit::Line => delta.y * 40.0,
                                                        egui::MouseWheelUnit::Page => {
                                                            delta.y * 200.0
                                                        }
                                                    };
                                                    Some(px)
                                                }
                                                _ => None,
                                            })
                                            .sum()
                                    });
                                    if scroll_y.abs() > 0.01 {
                                        let max_zoom = (native_zoom * 4.0).max(10.0);
                                        let new_zoom =
                                            compute_wheel_zoom(self.zoom_level, scroll_y, max_zoom);
                                        if (new_zoom - self.zoom_level).abs() > 1e-5 {
                                            if let Some(pointer) = viewport_resp.hover_pos() {
                                                let actual_mult = new_zoom / self.zoom_level;
                                                let rel = pointer
                                                    - (viewport_rect.center() + self.pan_offset);
                                                self.pan_offset -= rel * (actual_mult - 1.0);
                                            }
                                            self.zoom_level = new_zoom;
                                            let projected_w = fit_size.x * self.zoom_level;
                                            if projected_w > 1600.0 && !self.is_one_to_one {
                                                self.is_one_to_one = true;
                                                self.ensure_full_res_rendered(frame);
                                            } else if self.zoom_level <= 1.05 && self.is_one_to_one {
                                                self.is_one_to_one = false;
                                            }
                                            ctx.request_repaint();
                                        }
                                    }
                                }

                                // Drag-panning
                                if viewport_resp.dragged()
                                    && !self.crop_mode_active
                                    && !self.spot_mode_active
                                {
                                    self.pan_offset += viewport_resp.drag_delta();
                                    ctx.request_repaint();
                                }

                                // Double-click toggle 1:1 / Fit
                                if viewport_resp.double_clicked()
                                    && !self.crop_mode_active
                                    && !self.spot_mode_active
                                {
                                    self.is_one_to_one = !self.is_one_to_one;
                                    if self.is_one_to_one {
                                        self.zoom_level = native_zoom;
                                        self.ensure_full_res_rendered(frame);
                                    } else {
                                        self.zoom_level = 1.0;
                                        self.pan_offset = Vec2::ZERO;
                                    }
                                    ctx.request_repaint();
                                }

                                let image_center = viewport_rect.center() + self.pan_offset;
                                let image_rect = Rect::from_center_size(image_center, display_size);

                                let painter = ui.painter_at(viewport_rect);
                                painter.image(
                                    active_tex_id,
                                    image_rect,
                                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                    Color32::WHITE,
                                );

                                // White balance eyedropper interaction
                                if self.wb_eyedropper_active {
                                    if viewport_resp.hovered() {
                                        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                                    }
                                    if viewport_resp.clicked() {
                                        if let Some(click_pos) = viewport_resp.interact_pointer_pos() {
                                            if image_rect.contains(click_pos) {
                                                if let Some(img) = &self.current_image {
                                                    let u_out = ((click_pos.x - image_rect.min.x)
                                                        / image_rect.width().max(1.0))
                                                    .clamp(0.0, 1.0);
                                                    let v_out = ((click_pos.y - image_rect.min.y)
                                                        / image_rect.height().max(1.0))
                                                    .clamp(0.0, 1.0);
                                                    let aspect = (img.width as f32)
                                                        / (img.height.max(1) as f32);
                                                    let (u, v) = beam_core::geometry::map_output_uv_to_source_with_aspect(
                                                        u_out,
                                                        v_out,
                                                        aspect,
                                                        &self.edit_stack.crop,
                                                    );

                                                    // Sample 3x3 neighborhood in source image
                                                    let cx = ((u * img.width as f32) as i32)
                                                        .clamp(0, img.width as i32 - 1);
                                                    let cy = ((v * img.height as f32) as i32)
                                                        .clamp(0, img.height as i32 - 1);
                                                    let mut sum = [0.0f32; 3];
                                                    let mut count = 0.0f32;
                                                    for dy in -1..=1 {
                                                        for dx in -1..=1 {
                                                            let sx = (cx + dx)
                                                                .clamp(0, img.width as i32 - 1)
                                                                as usize;
                                                            let sy = (cy + dy)
                                                                .clamp(0, img.height as i32 - 1)
                                                                as usize;
                                                            let idx = (sy * img.width as usize + sx) * 4;
                                                            if idx + 2 < img.data.len() {
                                                                sum[0] += img.data[idx];
                                                                sum[1] += img.data[idx + 1];
                                                                sum[2] += img.data[idx + 2];
                                                                count += 1.0;
                                                            }
                                                        }
                                                    }
                                                    if count > 0.0 {
                                                        let avg = [
                                                            sum[0] / count,
                                                            sum[1] / count,
                                                            sum[2] / count,
                                                        ];
                                                        let (temp, tint) = beam_core::color::compute_wb_from_neutral_rgb(avg);
                                                        self.edit_stack.white_balance.enabled = true;
                                                        self.edit_stack.white_balance.temperature = temp;
                                                        self.edit_stack.white_balance.tint = tint;
                                                        let label = t!(
                                                            "history_temperature",
                                                            "val" => format!("{:+0.0}", temp)
                                                        );
                                                        self.push_history_step(label);
                                                        self.re_render_edits(frame);
                                                    }
                                                }
                                                self.wb_eyedropper_active = false;
                                            }
                                        }
                                    }
                                }

                                if self.crop_mode_active {
                                    if let Some(img) = &self.current_image {
                                        let orig_aspect = if self.edit_stack.crop.rotation == 90
                                            || self.edit_stack.crop.rotation == 270
                                        {
                                            img.height as f32 / img.width as f32
                                        } else {
                                            img.width as f32 / img.height as f32
                                        };
                                        if show_crop_overlay(
                                            ui,
                                            image_rect,
                                            &mut self.edit_stack.crop,
                                            orig_aspect,
                                        ) {
                                            if self.slider_drag_start_stack.is_none() {
                                                let baseline = if self.history_index
                                                    < self.history.len()
                                                {
                                                    self.history[self.history_index].stack.clone()
                                                } else {
                                                    self.edit_stack.clone()
                                                };
                                                self.slider_drag_start_stack = Some(baseline);
                                            }
                                            self.slider_drag_action_name = Some(t!(
                                                "history_crop",
                                                "preset" => format!(
                                                    "{:?}",
                                                    self.edit_stack.crop.preset
                                                )
                                            ));
                                            self.re_render_edits(frame);
                                            ctx.request_repaint();
                                        }
                                    }
                                } else if self.spot_mode_active {
                                    let spot_out = show_spot_overlay(
                                        ui,
                                        image_rect,
                                        &mut self.edit_stack.spots,
                                        &mut self.selected_spot_id,
                                        &mut self.next_spot_id,
                                        self.spot_tool_mode,
                                        self.spot_tool_radius,
                                        self.spot_tool_feather,
                                        self.spot_tool_opacity,
                                    );
                                    if spot_out.changed {
                                        self.re_render_edits(frame);
                                        ctx.request_repaint();
                                    }
                                    if spot_out.commit_history {
                                        self.push_history_step(t!("history_spots"));
                                    }
                                } else if self.show_mask_overlay {
                                    if let Some(sel_id) = self.selected_mask_id {
                                        if let Some(mask) = self
                                            .edit_stack
                                            .masks
                                            .iter_mut()
                                            .find(|m| m.id == sel_id)
                                        {
                                            let (m_changed, m_stopped) =
                                                show_mask_overlay(ui, image_rect, mask);
                                            if m_changed {
                                                self.re_render_edits(frame);
                                                ctx.request_repaint();
                                            }
                                            if m_stopped {
                                                self.push_history_step(t!("history_masks"));
                                            }
                                        }
                                    }
                                }
                            }
                            BeforeAfterMode::Toggle => {
                                let available_aspect = available_size.x / available_size.y.max(1.0);
                                let display_size = if available_aspect > self.texture_aspect_ratio {
                                    Vec2::new(
                                        available_size.y * self.texture_aspect_ratio,
                                        available_size.y,
                                    )
                                } else {
                                    Vec2::new(
                                        available_size.x,
                                        available_size.x / self.texture_aspect_ratio,
                                    )
                                };

                                ui.centered_and_justified(|ui| {
                                    let (rect, _) =
                                        ui.allocate_exact_size(display_size, egui::Sense::hover());
                                    ui.painter().image(
                                        before_id,
                                        rect,
                                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                        Color32::WHITE,
                                    );
                                    let badge_rect = Rect::from_min_size(
                                        rect.min + Vec2::new(12.0, 12.0),
                                        Vec2::new(80.0, 24.0),
                                    );
                                    ui.painter().rect_filled(
                                        badge_rect,
                                        4.0,
                                        Color32::from_black_alpha(200),
                                    );
                                    ui.painter().text(
                                        badge_rect.center(),
                                        Align2::CENTER_CENTER,
                                        t!("develop_before_badge"),
                                        FontId::proportional(12.0),
                                        Color32::WHITE,
                                    );
                                });
                            }
                            BeforeAfterMode::SideBySide => {
                                let half_w = ((available_size.x - 12.0) * 0.5).max(10.0);
                                let half_aspect = half_w / available_size.y.max(1.0);
                                let display_size = if half_aspect > self.texture_aspect_ratio {
                                    Vec2::new(
                                        available_size.y * self.texture_aspect_ratio,
                                        available_size.y,
                                    )
                                } else {
                                    Vec2::new(half_w, half_w / self.texture_aspect_ratio)
                                };

                                ui.centered_and_justified(|ui| {
                                    ui.horizontal(|ui| {
                                        // Left: Before
                                        let (rect_before, _) = ui.allocate_exact_size(
                                            display_size,
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().image(
                                            before_id,
                                            rect_before,
                                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                            Color32::WHITE,
                                        );
                                        let badge_rect = Rect::from_min_size(
                                            rect_before.min + Vec2::new(8.0, 8.0),
                                            Vec2::new(72.0, 22.0),
                                        );
                                        ui.painter().rect_filled(
                                            badge_rect,
                                            4.0,
                                            Color32::from_black_alpha(200),
                                        );
                                        ui.painter().text(
                                            badge_rect.center(),
                                            Align2::CENTER_CENTER,
                                            t!("develop_before_badge"),
                                            FontId::proportional(11.0),
                                            Color32::WHITE,
                                        );

                                        ui.add_space(8.0);

                                        // Right: After
                                        let (rect_after, _) = ui.allocate_exact_size(
                                            display_size,
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().image(
                                            texture_id,
                                            rect_after,
                                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                            Color32::WHITE,
                                        );
                                        let badge_rect = Rect::from_min_size(
                                            rect_after.min + Vec2::new(8.0, 8.0),
                                            Vec2::new(72.0, 22.0),
                                        );
                                        ui.painter().rect_filled(
                                            badge_rect,
                                            4.0,
                                            Color32::from_black_alpha(200),
                                        );
                                        ui.painter().text(
                                            badge_rect.center(),
                                            Align2::CENTER_CENTER,
                                            t!("develop_after_badge"),
                                            FontId::proportional(11.0),
                                            Color32::WHITE,
                                        );
                                    });
                                });
                            }
                            BeforeAfterMode::SplitView => {
                                let available_aspect = available_size.x / available_size.y.max(1.0);
                                let display_size = if available_aspect > self.texture_aspect_ratio {
                                    Vec2::new(
                                        available_size.y * self.texture_aspect_ratio,
                                        available_size.y,
                                    )
                                } else {
                                    Vec2::new(
                                        available_size.x,
                                        available_size.x / self.texture_aspect_ratio,
                                    )
                                };

                                ui.centered_and_justified(|ui| {
                                    let (rect, response) = ui.allocate_exact_size(
                                        display_size,
                                        egui::Sense::click_and_drag(),
                                    );

                                    if response.dragged() {
                                        if let Some(pos) = response.interact_pointer_pos() {
                                            let fraction = ((pos.x - rect.min.x)
                                                / rect.width().max(1.0))
                                            .clamp(0.02, 0.98);
                                            self.split_view_divider = fraction;
                                        }
                                    }

                                    let split_x =
                                        rect.min.x + rect.width() * self.split_view_divider;

                                    // Left: Before
                                    let left_rect = Rect::from_min_max(
                                        rect.min,
                                        Pos2::new(split_x, rect.max.y),
                                    );
                                    let left_uv = Rect::from_min_max(
                                        Pos2::ZERO,
                                        Pos2::new(self.split_view_divider, 1.0),
                                    );
                                    ui.painter().image(
                                        before_id,
                                        left_rect,
                                        left_uv,
                                        Color32::WHITE,
                                    );

                                    // Right: After
                                    let right_rect = Rect::from_min_max(
                                        Pos2::new(split_x, rect.min.y),
                                        rect.max,
                                    );
                                    let right_uv = Rect::from_min_max(
                                        Pos2::new(self.split_view_divider, 0.0),
                                        Pos2::new(1.0, 1.0),
                                    );
                                    ui.painter().image(
                                        texture_id,
                                        right_rect,
                                        right_uv,
                                        Color32::WHITE,
                                    );

                                    // Divider Line
                                    ui.painter().line_segment(
                                        [
                                            Pos2::new(split_x, rect.min.y),
                                            Pos2::new(split_x, rect.max.y),
                                        ],
                                        Stroke::new(2.0, Color32::WHITE),
                                    );

                                    // Center Handle
                                    let center_pos = Pos2::new(split_x, rect.center().y);
                                    ui.painter().circle_filled(
                                        center_pos,
                                        14.0,
                                        Color32::from_black_alpha(200),
                                    );
                                    ui.painter().circle_stroke(
                                        center_pos,
                                        14.0,
                                        Stroke::new(1.5, Color32::WHITE),
                                    );
                                    ui.painter().text(
                                        center_pos,
                                        Align2::CENTER_CENTER,
                                        "↔",
                                        FontId::proportional(13.0),
                                        Color32::WHITE,
                                    );

                                    // Badges
                                    let before_badge = Rect::from_min_size(
                                        rect.min + Vec2::new(8.0, 8.0),
                                        Vec2::new(72.0, 22.0),
                                    );
                                    ui.painter().rect_filled(
                                        before_badge,
                                        4.0,
                                        Color32::from_black_alpha(200),
                                    );
                                    ui.painter().text(
                                        before_badge.center(),
                                        Align2::CENTER_CENTER,
                                        t!("develop_before_badge"),
                                        FontId::proportional(11.0),
                                        Color32::WHITE,
                                    );

                                    let after_badge = Rect::from_min_size(
                                        Pos2::new(rect.max.x - 80.0, rect.min.y + 8.0),
                                        Vec2::new(72.0, 22.0),
                                    );
                                    ui.painter().rect_filled(
                                        after_badge,
                                        4.0,
                                        Color32::from_black_alpha(200),
                                    );
                                    ui.painter().text(
                                        after_badge.center(),
                                        Align2::CENTER_CENTER,
                                        t!("develop_after_badge"),
                                        FontId::proportional(11.0),
                                        Color32::WHITE,
                                    );
                                });
                            }
                        }
                    } else if !self.is_loading {
                        // Empty state
                        ui.centered_and_justified(|ui| {
                            ui.vertical_centered(|ui| {
                                ui.add_space(available_size.y * 0.15);
                                ui.image(egui::load::SizedTexture::new(
                                    self.logo_texture.id(),
                                    Vec2::new(128.0, 128.0),
                                ));
                                ui.add_space(16.0);
                                ui.heading(RichText::new(APP_NAME).size(32.0));
                                ui.label(t!("develop_empty_desc"));
                                ui.add_space(20.0);
                                if ui
                                    .button(RichText::new(t!("develop_open_btn")).size(16.0))
                                    .clicked()
                                {
                                    self.open_file_dialog();
                                }
                            });
                        });
                    } else {
                        // Loading state
                        ui.centered_and_justified(|ui| {
                            ui.vertical_centered(|ui| {
                                ui.add_space(available_size.y * 0.4);
                                ui.spinner();
                                ui.add_space(10.0);
                                ui.label(t!("develop_decoding"));
                            });
                        });
                    }
                });
            }
        }

        // About dialog
        if self.show_about {
            egui::Window::new(t!("about_title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(&ctx, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(8.0);
                        ui.image(egui::load::SizedTexture::new(
                            self.logo_texture.id(),
                            Vec2::new(96.0, 96.0),
                        ));
                        ui.add_space(10.0);
                        ui.heading(RichText::new(APP_NAME).size(26.0).strong());
                        ui.label(t!("about_version", "version" => env!("CARGO_PKG_VERSION")));
                        ui.label(t!("about_license_text"));
                        ui.add_space(10.0);
                        ui.label(t!("about_desc_1"));
                        ui.label(t!("about_desc_2"));
                        ui.add_space(15.0);
                        if ui.button(t!("about_close")).clicked() {
                            self.show_about = false;
                        }
                    });
                });
        }

        // Settings dialog
        self.show_settings_dialog_window(&ctx);
        self.show_plugin_approval_dialog_window(&ctx);

        // Presets & Sync dialogs
        self.show_new_preset_dialog_window(&ctx);
        self.show_copy_dialog_window(&ctx);
        self.show_sync_dialog_window(&ctx);

        // Export dialogs
        self.show_export_dialog_window(&ctx);
        self.show_export_progress_window(&ctx);

        // Unsaved changes dialog
        self.show_unsaved_changes_dialog_window(&ctx);
    }
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
