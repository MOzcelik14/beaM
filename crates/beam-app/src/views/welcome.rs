//! Welcome Hub view for beaM. — photography-first starting workspace.

use crate::views::library::{
    truncate_filename, LibraryViewState, ThumbnailRequest, ThumbnailStatus, MAX_PENDING_THUMBNAILS,
};
use beam_core::{t, Language, APP_NAME};
use beam_library::{LibraryDb, PhotoRecord, SmartCollection};
use eframe::egui::{self, Align, Color32, CornerRadius, Layout, RichText, Sense, Stroke, Vec2};
use std::path::{Path, PathBuf};

/// Actions emitted by the Welcome Hub to be handled by `BeamApp`.
pub enum WelcomeAction {
    None,
    OpenPhotoDialog,
    BrowseLibrary,
    ImportFolderDialog,
    OpenLastLocation(PathBuf),
    OpenRecentPhoto(PathBuf),
    OpenAllPhotographs,
    OpenRecentlyImported,
    OpenFiveStar,
    OpenSmartCollection(SmartCollection),
    OpenBookmarkedFolder(PathBuf),
    OpenSettings,
    ChangeLanguage(Language),
}

/// Read-only application context needed to render the Welcome Hub.
pub struct WelcomeContext<'a> {
    pub language: Language,
    pub last_folder: Option<&'a Path>,
    pub has_active_edit: bool,
    pub active_photo_name: Option<&'a str>,
    pub is_importing: bool,
}

struct Palette {
    bg: Color32,
    surface: Color32,
    surface_elevated: Color32,
    surface_hover: Color32,
    border: Color32,
    border_accent: Color32,
    text_primary: Color32,
    text_secondary: Color32,
    text_muted: Color32,
    accent: Color32,
    accent_soft: Color32,
    danger: Color32,
}

impl Palette {
    fn from_visuals(dark: bool) -> Self {
        if dark {
            Self {
                bg: Color32::from_rgb(16, 17, 21),
                surface: Color32::from_rgb(22, 24, 29),
                surface_elevated: Color32::from_rgb(28, 30, 37),
                surface_hover: Color32::from_rgb(35, 38, 47),
                border: Color32::from_rgb(42, 45, 55),
                border_accent: Color32::from_rgb(138, 108, 58),
                text_primary: Color32::from_rgb(242, 243, 247),
                text_secondary: Color32::from_rgb(184, 188, 198),
                text_muted: Color32::from_rgb(122, 127, 140),
                accent: Color32::from_rgb(214, 168, 92),
                accent_soft: Color32::from_rgb(44, 37, 26),
                danger: Color32::from_rgb(214, 104, 104),
            }
        } else {
            Self {
                bg: Color32::from_rgb(243, 242, 239),
                surface: Color32::from_rgb(251, 250, 248),
                surface_elevated: Color32::from_rgb(255, 255, 255),
                surface_hover: Color32::from_rgb(245, 242, 236),
                border: Color32::from_rgb(218, 215, 208),
                border_accent: Color32::from_rgb(182, 132, 52),
                text_primary: Color32::from_rgb(26, 27, 32),
                text_secondary: Color32::from_rgb(78, 82, 92),
                text_muted: Color32::from_rgb(128, 132, 142),
                accent: Color32::from_rgb(168, 114, 34),
                accent_soft: Color32::from_rgb(244, 234, 216),
                danger: Color32::from_rgb(186, 58, 58),
            }
        }
    }
}

fn queue_missing_thumbnail(state: &mut LibraryViewState, photo: &PhotoRecord) {
    if !state.thumbnail_status.contains_key(&photo.id)
        && state.pending_thumbnail_requests.len() < MAX_PENDING_THUMBNAILS
    {
        state.insert_thumbnail(photo.id, ThumbnailStatus::Loading);
        state.pending_thumbnail_requests.push(ThumbnailRequest {
            photo_id: photo.id,
            source_path: PathBuf::from(&photo.file_path),
            sidecar_path: photo.sidecar_path.as_ref().map(PathBuf::from),
        });
    }
}

fn format_date_short(raw: &str) -> &str {
    // Handles ISO timestamps like "2026-11-25T14:22:10Z" or EXIF "2026:11:25 14:22:10"
    raw.split(['T', ' ']).next().unwrap_or(raw)
}

/// Render the Photography Welcome Hub view.
pub fn show_welcome_view(
    ui: &mut egui::Ui,
    wctx: &WelcomeContext<'_>,
    state: &mut LibraryViewState,
    db: &LibraryDb,
) -> WelcomeAction {
    if state.needs_refresh {
        state.refresh(db);
    }

    let mut action = WelcomeAction::None;
    let pal = Palette::from_visuals(ui.visuals().dark_mode);

    egui::Frame::new()
        .fill(pal.bg)
        .inner_margin(egui::Margin::same(0))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let avail_w = ui.available_width();
                    let content_w = avail_w.clamp(320.0, 1260.0);
                    let side_pad = ((avail_w - content_w) * 0.5).max(24.0);

                    ui.add_space(24.0);
                    ui.horizontal(|ui| {
                        ui.add_space(side_pad);
                        ui.vertical(|ui| {
                            ui.set_width((avail_w - side_pad * 2.0).max(280.0));

                            // 1. Header
                            render_header(ui, &pal, wctx, state, &mut action);
                            ui.add_space(24.0);

                            // 2. Hero / Welcome Area
                            render_hero(ui, &pal, wctx, state, &mut action);
                            ui.add_space(24.0);

                            // 3. Quick Actions
                            render_quick_actions(ui, &pal, wctx, &mut action);
                            ui.add_space(28.0);

                            // 4. Recent Photographs + 5. Collections & Shortcuts
                            if ui.available_width() >= 920.0 {
                                let total_w = ui.available_width();
                                let gap = 24.0;
                                let right_w = 290.0;
                                let left_w = (total_w - right_w - gap).max(360.0);
                                ui.horizontal_top(|ui| {
                                    ui.vertical(|ui| {
                                        ui.set_width(left_w);
                                        render_recent_photographs(ui, &pal, state, &mut action);
                                    });
                                    ui.add_space(gap);
                                    ui.vertical(|ui| {
                                        ui.set_width(right_w);
                                        render_collections_sidebar(ui, &pal, state, &mut action);
                                    });
                                });
                            } else {
                                render_recent_photographs(ui, &pal, state, &mut action);
                                ui.add_space(24.0);
                                render_collections_sidebar(ui, &pal, state, &mut action);
                            }

                            ui.add_space(32.0);
                        });
                    });
                });
        });

    action
}

fn render_header(
    ui: &mut egui::Ui,
    pal: &Palette,
    wctx: &WelcomeContext<'_>,
    state: &LibraryViewState,
    action: &mut WelcomeAction,
) {
    ui.horizontal(|ui| {
        if let Some(logo) = &state.logo_texture {
            ui.image(egui::load::SizedTexture::new(
                logo.id(),
                Vec2::new(30.0, 30.0),
            ));
            ui.add_space(6.0);
        }

        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(APP_NAME)
                        .size(20.0)
                        .strong()
                        .color(pal.text_primary),
                );
                ui.add_space(6.0);
                egui::Frame::new()
                    .fill(pal.accent_soft)
                    .stroke(Stroke::new(1.0, pal.border_accent))
                    .corner_radius(4.0)
                    .inner_margin(egui::Margin::symmetric(6, 2))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                                .size(10.5)
                                .color(pal.accent),
                        );
                    });
            });
            ui.label(
                RichText::new(t!("welcome_studio_tagline"))
                    .size(11.5)
                    .color(pal.text_muted),
            );
        });

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let settings_btn = egui::Button::new(
                RichText::new(t!("menu_settings"))
                    .size(12.0)
                    .color(pal.text_primary),
            )
            .fill(pal.surface_elevated)
            .stroke(Stroke::new(1.0, pal.border))
            .corner_radius(6.0)
            .min_size(Vec2::new(0.0, 30.0));
            if ui.add(settings_btn).clicked() {
                *action = WelcomeAction::OpenSettings;
            }

            ui.add_space(6.0);

            // Language selector pill
            egui::Frame::new()
                .fill(pal.surface)
                .stroke(Stroke::new(1.0, pal.border))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(3, 3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for (lang, label) in [(Language::En, "EN"), (Language::Tr, "TR")] {
                            let active = wctx.language == lang;
                            let btn = egui::Button::new(
                                RichText::new(label).size(11.0).strong().color(if active {
                                    pal.accent
                                } else {
                                    pal.text_muted
                                }),
                            )
                            .fill(if active {
                                pal.accent_soft
                            } else {
                                Color32::TRANSPARENT
                            })
                            .stroke(if active {
                                Stroke::new(1.0, pal.border_accent)
                            } else {
                                Stroke::NONE
                            })
                            .corner_radius(4.0)
                            .min_size(Vec2::new(30.0, 22.0));
                            if ui.add(btn).clicked() && !active {
                                *action = WelcomeAction::ChangeLanguage(lang);
                            }
                        }
                    });
                });

            if wctx.is_importing {
                ui.add_space(8.0);
                ui.spinner();
                ui.label(
                    RichText::new(t!("library_importing"))
                        .size(11.5)
                        .color(pal.accent),
                );
            }
        });
    });
}

fn render_hero(
    ui: &mut egui::Ui,
    pal: &Palette,
    wctx: &WelcomeContext<'_>,
    state: &mut LibraryViewState,
    action: &mut WelcomeAction,
) {
    // Pick the first recent photograph that exists on disk for the hero showcase.
    let hero_photo = state
        .recent_photos
        .iter()
        .find(|p| Path::new(&p.file_path).is_file())
        .cloned();
    if let Some(ref photo) = hero_photo {
        queue_missing_thumbnail(state, photo);
    }

    egui::Frame::new()
        .fill(pal.surface)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(24))
        .show(ui, |ui| {
            let wide = ui.available_width() >= 760.0;
            if wide {
                let total_w = ui.available_width();
                let preview_w = (total_w * 0.44).clamp(260.0, 460.0);
                let text_w = (total_w - preview_w - 28.0).max(240.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(text_w);
                        render_hero_copy(ui, pal, wctx, state, action);
                    });
                    ui.add_space(28.0);
                    ui.vertical(|ui| {
                        ui.set_width(preview_w);
                        render_hero_preview(ui, pal, state, hero_photo.as_ref(), action);
                    });
                });
            } else {
                render_hero_copy(ui, pal, wctx, state, action);
                ui.add_space(18.0);
                render_hero_preview(ui, pal, state, hero_photo.as_ref(), action);
            }
        });
}

fn render_hero_copy(
    ui: &mut egui::Ui,
    pal: &Palette,
    wctx: &WelcomeContext<'_>,
    state: &LibraryViewState,
    action: &mut WelcomeAction,
) {
    ui.label(
        RichText::new(t!("welcome_eyebrow"))
            .size(11.0)
            .strong()
            .color(pal.accent),
    );
    ui.add_space(8.0);
    ui.label(
        RichText::new(t!("welcome_heading"))
            .size(30.0)
            .strong()
            .color(pal.text_primary),
    );
    ui.add_space(10.0);
    ui.label(
        RichText::new(t!("welcome_description"))
            .size(13.5)
            .color(pal.text_secondary),
    );
    ui.add_space(18.0);

    ui.horizontal_wrapped(|ui| {
        let primary_btn = egui::Button::new(
            RichText::new(if state.total_catalog_count > 0 {
                t!("welcome_action_browse_library")
            } else {
                t!("welcome_action_import_folder")
            })
            .size(12.5)
            .strong()
            .color(pal.text_primary),
        )
        .fill(pal.accent_soft)
        .stroke(Stroke::new(1.0, pal.border_accent))
        .corner_radius(6.0)
        .min_size(Vec2::new(0.0, 34.0));
        if ui.add(primary_btn).clicked() {
            *action = if state.total_catalog_count > 0 {
                WelcomeAction::BrowseLibrary
            } else {
                WelcomeAction::ImportFolderDialog
            };
        }

        let open_btn = egui::Button::new(
            RichText::new(t!("welcome_action_open_photo"))
                .size(12.5)
                .color(pal.text_secondary),
        )
        .fill(pal.surface_elevated)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(6.0)
        .min_size(Vec2::new(0.0, 34.0));
        if ui.add(open_btn).clicked() {
            *action = WelcomeAction::OpenPhotoDialog;
        }

        if wctx.has_active_edit {
            if let Some(name) = wctx.active_photo_name {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(t!("welcome_active_session", "name" => name))
                        .size(11.5)
                        .color(pal.accent),
                );
            }
        }
    });
}

fn render_hero_preview(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &LibraryViewState,
    hero_photo: Option<&PhotoRecord>,
    action: &mut WelcomeAction,
) {
    let preview_h = 220.0;
    match hero_photo {
        Some(photo) => {
            let card = egui::Frame::new()
                .fill(pal.surface_elevated)
                .stroke(Stroke::new(1.0, pal.border))
                .corner_radius(8.0)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    let inner_w = ui.available_width();
                    let img_h = preview_h - 46.0;
                    match state.thumbnail_status.get(&photo.id) {
                        Some(ThumbnailStatus::Ready(tex)) => {
                            let tex_size = tex.size_vec2();
                            let scale =
                                (inner_w / tex_size.x.max(1.0)).min(img_h / tex_size.y.max(1.0));
                            let draw_size = tex_size * scale;
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::new(inner_w, img_h), Sense::click());
                            ui.painter().rect_filled(rect, 6.0, pal.bg);
                            let img_rect = egui::Rect::from_center_size(rect.center(), draw_size);
                            ui.painter().image(
                                tex.id(),
                                img_rect,
                                egui::Rect::from_min_max(
                                    egui::pos2(0.0, 0.0),
                                    egui::pos2(1.0, 1.0),
                                ),
                                Color32::WHITE,
                            );
                            if resp.hovered() {
                                ui.painter().rect_stroke(
                                    rect,
                                    6.0,
                                    Stroke::new(1.5, pal.accent),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            if resp.clicked() {
                                *action =
                                    WelcomeAction::OpenRecentPhoto(PathBuf::from(&photo.file_path));
                            }
                        }
                        _ => {
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::new(inner_w, img_h), Sense::click());
                            ui.painter().rect_filled(rect, 6.0, pal.bg);
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                t!("welcome_loading_preview"),
                                egui::FontId::proportional(12.0),
                                pal.text_muted,
                            );
                            if resp.clicked() {
                                *action =
                                    WelcomeAction::OpenRecentPhoto(PathBuf::from(&photo.file_path));
                            }
                        }
                    }

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(truncate_filename(&photo.file_name, 34))
                                .size(12.0)
                                .strong()
                                .color(pal.text_primary),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let mut meta_parts = Vec::new();
                            if let Some(ref model) = photo.camera_model {
                                if !model.trim().is_empty() {
                                    meta_parts.push(model.trim().to_string());
                                }
                            }
                            if let Some(ref dt) = photo.created_at {
                                meta_parts.push(format_date_short(dt).to_string());
                            }
                            if !meta_parts.is_empty() {
                                ui.label(
                                    RichText::new(meta_parts.join(" · "))
                                        .size(11.0)
                                        .color(pal.text_muted),
                                );
                            }
                        });
                    });
                });
            let _ = card;
        }
        None => {
            egui::Frame::new()
                .fill(pal.surface_elevated)
                .stroke(Stroke::new(1.0, pal.border))
                .corner_radius(8.0)
                .inner_margin(egui::Margin::same(20))
                .show(ui, |ui| {
                    ui.set_min_height(preview_h - 40.0);
                    ui.vertical_centered(|ui| {
                        ui.add_space(28.0);
                        ui.label(
                            RichText::new(t!("welcome_empty_hero_title"))
                                .size(14.0)
                                .strong()
                                .color(pal.text_primary),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(t!("welcome_empty_hero_desc"))
                                .size(12.0)
                                .color(pal.text_muted),
                        );
                        ui.add_space(12.0);
                        let import_btn = egui::Button::new(
                            RichText::new(t!("welcome_action_import_folder"))
                                .size(12.0)
                                .color(pal.accent),
                        )
                        .fill(pal.accent_soft)
                        .stroke(Stroke::new(1.0, pal.border_accent))
                        .corner_radius(5.0);
                        if ui.add(import_btn).clicked() {
                            *action = WelcomeAction::ImportFolderDialog;
                        }
                    });
                });
        }
    }
}

fn render_quick_actions(
    ui: &mut egui::Ui,
    pal: &Palette,
    wctx: &WelcomeContext<'_>,
    action: &mut WelcomeAction,
) {
    ui.label(
        RichText::new(t!("welcome_quick_actions"))
            .size(13.0)
            .strong()
            .color(pal.text_secondary),
    );
    ui.add_space(10.0);

    let last_folder_exists = wctx.last_folder.is_some_and(|p| p.exists());
    let last_folder_sub = match wctx.last_folder {
        Some(p) if p.exists() => p
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.to_string())
            .unwrap_or_else(|| p.display().to_string()),
        Some(p) => t!(
            "welcome_folder_missing",
            "name" => p.file_name().and_then(|n| n.to_str()).unwrap_or("folder")
        ),
        None => t!("welcome_no_last_location"),
    };

    let avail = ui.available_width();
    let cols = if avail >= 860.0 {
        4
    } else if avail >= 480.0 {
        2
    } else {
        1
    };
    let gap = 12.0;
    let card_w = ((avail - gap * (cols - 1) as f32) / cols as f32).max(160.0);

    let cards = [
        (
            "O",
            t!("welcome_action_open_photo"),
            t!("welcome_action_open_photo_desc"),
            true,
            WelcomeAction::OpenPhotoDialog,
        ),
        (
            "L",
            t!("welcome_action_browse_library"),
            t!("welcome_action_browse_library_desc"),
            true,
            WelcomeAction::BrowseLibrary,
        ),
        (
            "+",
            t!("welcome_action_import_folder"),
            t!("welcome_action_import_folder_desc"),
            true,
            WelcomeAction::ImportFolderDialog,
        ),
        (
            "↗",
            t!("welcome_action_last_location"),
            last_folder_sub,
            last_folder_exists,
            wctx.last_folder
                .map(|p| WelcomeAction::OpenLastLocation(p.to_path_buf()))
                .unwrap_or(WelcomeAction::None),
        ),
    ];

    for row in cards.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (badge, title, desc, enabled, card_action) in row {
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(card_w, 86.0), Sense::click());
                let hovered = *enabled && resp.hovered();
                let bg = if hovered {
                    pal.surface_hover
                } else {
                    pal.surface
                };
                let stroke = if hovered {
                    Stroke::new(1.0, pal.border_accent)
                } else {
                    Stroke::new(1.0, pal.border)
                };
                ui.painter()
                    .rect(rect, 8.0, bg, stroke, egui::StrokeKind::Inside);

                let inner = rect.shrink2(Vec2::new(14.0, 12.0));
                let badge_rect = egui::Rect::from_min_size(inner.min, Vec2::new(26.0, 26.0));
                ui.painter().rect_filled(
                    badge_rect,
                    5.0,
                    if *enabled {
                        pal.accent_soft
                    } else {
                        pal.surface_elevated
                    },
                );
                ui.painter().text(
                    badge_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    *badge,
                    egui::FontId::proportional(13.0),
                    if *enabled { pal.accent } else { pal.text_muted },
                );

                ui.painter().text(
                    egui::pos2(inner.min.x + 36.0, inner.min.y + 4.0),
                    egui::Align2::LEFT_TOP,
                    title,
                    egui::FontId::proportional(13.0),
                    if *enabled {
                        pal.text_primary
                    } else {
                        pal.text_muted
                    },
                );
                ui.painter().text(
                    egui::pos2(inner.min.x, inner.min.y + 38.0),
                    egui::Align2::LEFT_TOP,
                    truncate_filename(desc, 34),
                    egui::FontId::proportional(11.5),
                    if *enabled {
                        pal.text_secondary
                    } else {
                        pal.text_muted
                    },
                );

                if *enabled && resp.clicked() {
                    *action = match card_action {
                        WelcomeAction::OpenPhotoDialog => WelcomeAction::OpenPhotoDialog,
                        WelcomeAction::BrowseLibrary => WelcomeAction::BrowseLibrary,
                        WelcomeAction::ImportFolderDialog => WelcomeAction::ImportFolderDialog,
                        WelcomeAction::OpenLastLocation(p) => {
                            WelcomeAction::OpenLastLocation(p.clone())
                        }
                        _ => WelcomeAction::None,
                    };
                }
            }
        });
        ui.add_space(10.0);
    }
}

fn render_recent_photographs(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &mut LibraryViewState,
    action: &mut WelcomeAction,
) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(t!("welcome_recent_photos"))
                .size(14.0)
                .strong()
                .color(pal.text_primary),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !state.recent_photos.is_empty()
                && ui
                    .link(
                        RichText::new(t!("welcome_view_all"))
                            .size(12.0)
                            .color(pal.accent),
                    )
                    .clicked()
            {
                *action = WelcomeAction::OpenRecentlyImported;
            }
        });
    });
    ui.add_space(10.0);

    if state.recent_photos.is_empty() {
        egui::Frame::new()
            .fill(pal.surface)
            .stroke(Stroke::new(1.0, pal.border))
            .corner_radius(8.0)
            .inner_margin(egui::Margin::same(24))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(t!("welcome_recent_empty_title"))
                            .size(13.5)
                            .strong()
                            .color(pal.text_primary),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(t!("welcome_recent_empty_desc"))
                            .size(12.0)
                            .color(pal.text_muted),
                    );
                    ui.add_space(12.0);
                    let btn = egui::Button::new(
                        RichText::new(t!("welcome_action_import_folder"))
                            .size(12.0)
                            .color(pal.accent),
                    )
                    .fill(pal.accent_soft)
                    .stroke(Stroke::new(1.0, pal.border_accent))
                    .corner_radius(5.0);
                    if ui.add(btn).clicked() {
                        *action = WelcomeAction::ImportFolderDialog;
                    }
                });
            });
        return;
    }

    let avail = ui.available_width();
    let cols = if avail >= 660.0 {
        3
    } else if avail >= 400.0 {
        2
    } else {
        1
    };
    let gap = 12.0;
    let card_w = ((avail - gap * (cols - 1) as f32) / cols as f32).max(160.0);
    let photos = state.recent_photos.clone();

    for photo in &photos {
        queue_missing_thumbnail(state, photo);
    }

    for chunk in photos.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for photo in chunk {
                let thumb_h = 128.0;
                let card_h = thumb_h + 62.0;
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
                let hovered = resp.hovered();
                ui.painter().rect(
                    rect,
                    8.0,
                    if hovered {
                        pal.surface_hover
                    } else {
                        pal.surface
                    },
                    if hovered {
                        Stroke::new(1.0, pal.border_accent)
                    } else {
                        Stroke::new(1.0, pal.border)
                    },
                    egui::StrokeKind::Inside,
                );

                let thumb_rect = egui::Rect::from_min_size(
                    rect.min + Vec2::new(6.0, 6.0),
                    Vec2::new(card_w - 12.0, thumb_h - 6.0),
                );
                ui.painter().rect_filled(thumb_rect, 5.0, pal.bg);

                match state.thumbnail_status.get(&photo.id) {
                    Some(ThumbnailStatus::Ready(tex)) => {
                        let ts = tex.size_vec2();
                        let scale = (thumb_rect.width() / ts.x.max(1.0))
                            .min(thumb_rect.height() / ts.y.max(1.0));
                        let draw_rect =
                            egui::Rect::from_center_size(thumb_rect.center(), ts * scale);
                        ui.painter().image(
                            tex.id(),
                            draw_rect,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                    Some(ThumbnailStatus::Failed(_)) => {
                        ui.painter().text(
                            thumb_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            t!("library_missing_badge"),
                            egui::FontId::proportional(11.0),
                            pal.danger,
                        );
                    }
                    _ => {
                        ui.painter().text(
                            thumb_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            "...",
                            egui::FontId::proportional(13.0),
                            pal.text_muted,
                        );
                    }
                }

                // Metadata rows
                let text_x = rect.min.x + 10.0;
                let line1_y = thumb_rect.max.y + 8.0;
                let line2_y = line1_y + 18.0;
                let line3_y = line2_y + 16.0;

                ui.painter().text(
                    egui::pos2(text_x, line1_y),
                    egui::Align2::LEFT_TOP,
                    truncate_filename(&photo.file_name, 22),
                    egui::FontId::proportional(12.0),
                    pal.text_primary,
                );

                if photo.rating > 0 {
                    let stars = "★".repeat(photo.rating.min(5) as usize);
                    ui.painter().text(
                        egui::pos2(rect.max.x - 10.0, line1_y),
                        egui::Align2::RIGHT_TOP,
                        stars,
                        egui::FontId::proportional(11.0),
                        pal.accent,
                    );
                }

                let camera = photo
                    .camera_model
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("—");
                ui.painter().text(
                    egui::pos2(text_x, line2_y),
                    egui::Align2::LEFT_TOP,
                    truncate_filename(camera, 28),
                    egui::FontId::proportional(10.5),
                    pal.text_secondary,
                );

                let date_str = photo
                    .created_at
                    .as_deref()
                    .map(format_date_short)
                    .unwrap_or("—");
                ui.painter().text(
                    egui::pos2(text_x, line3_y),
                    egui::Align2::LEFT_TOP,
                    date_str,
                    egui::FontId::proportional(10.5),
                    pal.text_muted,
                );

                if resp.clicked() {
                    *action = WelcomeAction::OpenRecentPhoto(PathBuf::from(&photo.file_path));
                }
            }
        });
        ui.add_space(12.0);
    }
}

fn render_collections_sidebar(
    ui: &mut egui::Ui,
    pal: &Palette,
    state: &LibraryViewState,
    action: &mut WelcomeAction,
) {
    ui.label(
        RichText::new(t!("welcome_collections"))
            .size(14.0)
            .strong()
            .color(pal.text_primary),
    );
    ui.add_space(10.0);

    egui::Frame::new()
        .fill(pal.surface)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let row_btn = |ui: &mut egui::Ui, label: String, count: Option<usize>| -> bool {
                let text = match count {
                    Some(c) => format!("{label}  ({c})"),
                    None => label,
                };
                let btn = egui::Button::new(RichText::new(text).size(12.0).color(pal.text_primary))
                    .fill(pal.surface_elevated)
                    .stroke(Stroke::new(1.0, pal.border))
                    .corner_radius(5.0)
                    .min_size(Vec2::new(ui.available_width(), 30.0));
                ui.add(btn).clicked()
            };

            if row_btn(ui, t!("welcome_col_all"), Some(state.total_catalog_count)) {
                *action = WelcomeAction::OpenAllPhotographs;
            }
            ui.add_space(4.0);
            if row_btn(ui, t!("welcome_col_recent"), None) {
                *action = WelcomeAction::OpenRecentlyImported;
            }
            ui.add_space(4.0);
            if row_btn(ui, t!("welcome_col_five_star"), Some(state.five_star_count)) {
                *action = WelcomeAction::OpenFiveStar;
            }

            if !state.smart_collections.is_empty() {
                ui.add_space(12.0);
                ui.label(
                    RichText::new(t!("library_smart_collections"))
                        .size(11.5)
                        .strong()
                        .color(pal.text_muted),
                );
                ui.add_space(6.0);
                for sc in &state.smart_collections {
                    if row_btn(ui, sc.name.clone(), None) {
                        *action = WelcomeAction::OpenSmartCollection(sc.clone());
                    }
                    ui.add_space(4.0);
                }
            }

            ui.add_space(12.0);
            ui.label(
                RichText::new(t!("browser_bookmarks"))
                    .size(11.5)
                    .strong()
                    .color(pal.text_muted),
            );
            ui.add_space(6.0);

            if state.bookmarked_folders.is_empty() {
                ui.label(
                    RichText::new(t!("welcome_no_bookmarks"))
                        .size(11.5)
                        .color(pal.text_muted),
                );
            } else {
                for folder in &state.bookmarked_folders {
                    let exists = folder.exists();
                    let name = folder
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| folder.display().to_string());
                    let label = if exists {
                        name
                    } else {
                        t!("welcome_folder_missing", "name" => name)
                    };
                    let btn = egui::Button::new(RichText::new(label).size(12.0).color(if exists {
                        pal.text_primary
                    } else {
                        pal.danger
                    }))
                    .fill(pal.surface_elevated)
                    .stroke(Stroke::new(1.0, pal.border))
                    .corner_radius(5.0)
                    .min_size(Vec2::new(ui.available_width(), 28.0));
                    if ui.add_enabled(exists, btn).clicked() {
                        *action = WelcomeAction::OpenBookmarkedFolder(folder.clone());
                    }
                    ui.add_space(4.0);
                }
            }
        });
}
