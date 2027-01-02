//! Side-by-side Compare View for culling photographs with synchronized zoom/pan and quick rating.

use crate::views::library::{truncate_filename, LibraryViewState, ThumbnailStatus};
use beam_core::t;
use beam_library::{LibraryDb, PhotoRecord};
use eframe::egui::{
    self, Align, Color32, ColorImage, CornerRadius, Layout, Pos2, Rect, RichText, Sense, Stroke,
    TextureHandle, Vec2,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread;

const COMPARE_PREVIEW_MAX_EDGE: u32 = 1600;
const MAX_COMPARE_ZOOM: f32 = 6.0;

pub enum CompareAction {
    None,
    Close,
    OpenInDevelop(PathBuf),
}

struct DecodedPreview {
    photo_id: i64,
    image: Option<ColorImage>,
}

pub struct CompareState {
    pub left_id: Option<i64>,
    pub right_id: Option<i64>,
    pub zoom: f32,
    pub pan: Vec2,
    pub left_zoom: f32,
    pub right_zoom: f32,
    pub left_pan: Vec2,
    pub right_pan: Vec2,
    pub sync_locked: bool,
    textures: HashMap<i64, TextureHandle>,
    loading: HashSet<i64>,
    tx: Sender<DecodedPreview>,
    rx: Receiver<DecodedPreview>,
}

impl Default for CompareState {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            left_id: None,
            right_id: None,
            zoom: 1.0,
            pan: Vec2::ZERO,
            left_zoom: 1.0,
            right_zoom: 1.0,
            left_pan: Vec2::ZERO,
            right_pan: Vec2::ZERO,
            sync_locked: true,
            textures: HashMap::new(),
            loading: HashSet::new(),
            tx,
            rx,
        }
    }
}

impl CompareState {
    /// Open Compare View with the given candidate photo IDs (falls back to first 2 visible photos).
    pub fn open_with(&mut self, ids: Vec<i64>, photos: &[PhotoRecord]) {
        self.zoom = 1.0;
        self.pan = Vec2::ZERO;
        self.left_zoom = 1.0;
        self.right_zoom = 1.0;
        self.left_pan = Vec2::ZERO;
        self.right_pan = Vec2::ZERO;
        if ids.len() >= 2 {
            self.left_id = Some(ids[0]);
            self.right_id = Some(ids[1]);
        } else if ids.len() == 1 {
            let first = ids[0];
            let second = photos.iter().find(|p| p.id != first).map(|p| p.id);
            self.left_id = Some(first);
            self.right_id = second;
        } else {
            self.left_id = photos.first().map(|p| p.id);
            self.right_id = photos.get(1).map(|p| p.id);
        }
    }

    pub fn swap(&mut self) {
        std::mem::swap(&mut self.left_id, &mut self.right_id);
    }

    pub fn cycle_right(&mut self, photos: &[PhotoRecord], forward: bool) {
        if photos.len() < 2 {
            return;
        }
        let cur_idx = self
            .right_id
            .and_then(|rid| photos.iter().position(|p| p.id == rid))
            .unwrap_or(0);
        let len = photos.len();
        let mut next = cur_idx;
        for _ in 0..len {
            next = if forward {
                (next + 1) % len
            } else if next == 0 {
                len - 1
            } else {
                next - 1
            };
            if Some(photos[next].id) != self.left_id {
                self.right_id = Some(photos[next].id);
                break;
            }
        }
    }

    fn poll_decoded(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            self.loading.remove(&msg.photo_id);
            if let Some(img) = msg.image {
                if self.textures.len() >= 8 {
                    let keep_l = self.left_id;
                    let keep_r = self.right_id;
                    self.textures
                        .retain(|k, _| Some(*k) == keep_l || Some(*k) == keep_r);
                }
                let tex = ctx.load_texture(
                    format!("compare_preview_{}", msg.photo_id),
                    img,
                    egui::TextureOptions::LINEAR,
                );
                self.textures.insert(msg.photo_id, tex);
            }
        }
    }

    fn ensure_preview(&mut self, photo: &PhotoRecord) {
        if self.textures.contains_key(&photo.id) || self.loading.contains(&photo.id) {
            return;
        }
        self.loading.insert(photo.id);
        let id = photo.id;
        let path = PathBuf::from(&photo.file_path);
        let tx = self.tx.clone();
        thread::spawn(move || {
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let edits = beam_core::sidecar::Sidecar::find_sidecar_for(&path)
                    .and_then(|sc_path| beam_core::sidecar::Sidecar::load_from_file(&sc_path).ok())
                    .map(|sc| sc.edit_stack);
                beam_media::generate_thumbnail_with_edits(
                    &path,
                    edits.as_ref(),
                    COMPARE_PREVIEW_MAX_EDGE,
                )
                .ok()
                .map(|rgba| {
                    let size = [rgba.width() as usize, rgba.height() as usize];
                    ColorImage::from_rgba_unmultiplied(size, &rgba.into_raw())
                })
            }));
            let image = res.ok().flatten();
            let _ = tx.send(DecodedPreview {
                photo_id: id,
                image,
            });
        });
    }
}

fn format_date_short(raw: &str) -> &str {
    raw.split(['T', ' ']).next().unwrap_or(raw)
}

/// Render the side-by-side Compare View.
pub fn show_compare_view(
    ui: &mut egui::Ui,
    compare: &mut CompareState,
    library_state: &mut LibraryViewState,
    db: &LibraryDb,
) -> CompareAction {
    let ctx = ui.ctx().clone();
    compare.poll_decoded(&ctx);

    if library_state.needs_refresh {
        library_state.refresh(db);
    }

    let mut action = CompareAction::None;

    if !ctx.egui_wants_keyboard_input() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        return CompareAction::Close;
    }

    let left_photo = compare
        .left_id
        .and_then(|id| library_state.photos.iter().find(|p| p.id == id))
        .cloned();
    let right_photo = compare
        .right_id
        .and_then(|id| library_state.photos.iter().find(|p| p.id == id))
        .cloned();

    if let Some(ref p) = left_photo {
        compare.ensure_preview(p);
    }
    if let Some(ref p) = right_photo {
        compare.ensure_preview(p);
    }

    // Toolbar
    egui::Frame::new()
        .fill(Color32::from_rgb(18, 19, 24))
        .stroke(Stroke::new(1.0, Color32::from_rgb(38, 41, 52)))
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button(format!("← {}", t!("compare_back"))).clicked() {
                    action = CompareAction::Close;
                }
                ui.separator();
                ui.label(
                    RichText::new(t!("compare_title"))
                        .size(13.5)
                        .strong()
                        .color(Color32::from_rgb(240, 242, 248)),
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("▶").on_hover_text(t!("compare_next")).clicked() {
                        compare.cycle_right(&library_state.photos, true);
                    }
                    if ui.button("◀").on_hover_text(t!("compare_prev")).clicked() {
                        compare.cycle_right(&library_state.photos, false);
                    }
                    ui.separator();
                    if ui.button(t!("compare_swap")).clicked() {
                        compare.swap();
                    }
                    if ui
                        .checkbox(&mut compare.sync_locked, t!("compare_sync"))
                        .changed()
                        && compare.sync_locked
                    {
                        // Adopt the left pane's view when re-locking to avoid a jump.
                        compare.zoom = compare.left_zoom;
                        compare.pan = compare.left_pan;
                        compare.right_zoom = compare.left_zoom;
                        compare.right_pan = compare.left_pan;
                    }
                    ui.separator();
                    if ui.button("200%").clicked() {
                        compare.zoom = 2.0;
                        compare.left_zoom = 2.0;
                        compare.right_zoom = 2.0;
                    }
                    if ui.button(t!("compare_fit")).clicked() {
                        compare.zoom = 1.0;
                        compare.pan = Vec2::ZERO;
                        compare.left_zoom = 1.0;
                        compare.right_zoom = 1.0;
                        compare.left_pan = Vec2::ZERO;
                        compare.right_pan = Vec2::ZERO;
                    }
                    let zoom_text = if compare.sync_locked {
                        format!("{:.0}%", compare.zoom * 100.0)
                    } else {
                        format!(
                            "{:.0}% / {:.0}%",
                            compare.left_zoom * 100.0,
                            compare.right_zoom * 100.0
                        )
                    };
                    ui.label(
                        RichText::new(zoom_text)
                            .size(11.5)
                            .color(Color32::from_rgb(214, 168, 92)),
                    );
                });
            });
        });

    ui.add_space(6.0);

    // Dual Side-by-Side Panes
    let avail = ui.available_size();
    let gap = 10.0;
    let pane_w = ((avail.x - gap) * 0.5).max(160.0);
    let pane_h = (avail.y - 6.0).max(200.0);

    let mut rating_update: Option<(i64, u8)> = None;
    let mut open_develop: Option<PathBuf> = None;

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (idx, (label_key, photo_opt)) in [
            ("compare_select", left_photo.as_ref()),
            ("compare_candidate", right_photo.as_ref()),
        ]
        .into_iter()
        .enumerate()
        {
            egui::Frame::new()
                .fill(Color32::from_rgb(14, 15, 19))
                .stroke(Stroke::new(1.0, Color32::from_rgb(38, 41, 52)))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(pane_w - 16.0);
                    ui.set_height(pane_h - 16.0);

                    let Some(photo) = photo_opt else {
                        ui.centered_and_justified(|ui| {
                            ui.label(
                                RichText::new(t!("compare_empty"))
                                    .size(13.0)
                                    .color(Color32::from_rgb(130, 136, 150)),
                            );
                        });
                        return;
                    };

                    // Image viewport area
                    let img_h = (ui.available_height() - 60.0).max(100.0);
                    let (rect, resp) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), img_h),
                        Sense::click_and_drag(),
                    );
                    ui.painter()
                        .rect_filled(rect, 4.0, Color32::from_rgb(10, 11, 14));

                    let (pane_zoom, pane_pan) = if compare.sync_locked {
                        (&mut compare.zoom, &mut compare.pan)
                    } else if idx == 0 {
                        (&mut compare.left_zoom, &mut compare.left_pan)
                    } else {
                        (&mut compare.right_zoom, &mut compare.right_pan)
                    };

                    if resp.hovered() {
                        let scroll_y: f32 = ui.input(|i| {
                            i.raw
                                .events
                                .iter()
                                .filter_map(|e| match e {
                                    egui::Event::MouseWheel { delta, .. } => Some(delta.y),
                                    _ => None,
                                })
                                .sum()
                        });
                        if scroll_y.abs() > 0.01 {
                            let factor = (scroll_y * 0.003).clamp(-0.3, 0.3).exp();
                            *pane_zoom = (*pane_zoom * factor).clamp(1.0, MAX_COMPARE_ZOOM);
                            if *pane_zoom <= 1.001 {
                                *pane_pan = Vec2::ZERO;
                            }
                        }
                    }
                    if resp.dragged() && *pane_zoom > 1.001 {
                        *pane_pan += resp.drag_delta();
                    }
                    if resp.double_clicked() {
                        if *pane_zoom > 1.05 {
                            *pane_zoom = 1.0;
                            *pane_pan = Vec2::ZERO;
                        } else {
                            *pane_zoom = 2.0;
                        }
                    }

                    let draw_zoom = *pane_zoom;
                    let draw_pan = *pane_pan;
                    if compare.sync_locked {
                        compare.left_zoom = draw_zoom;
                        compare.right_zoom = draw_zoom;
                        compare.left_pan = draw_pan;
                        compare.right_pan = draw_pan;
                    }

                    let tex = compare.textures.get(&photo.id).or_else(|| {
                        match library_state.thumbnail_status.get(&photo.id) {
                            Some(ThumbnailStatus::Ready(t)) => Some(t),
                            _ => None,
                        }
                    });

                    if let Some(tex) = tex {
                        let ts = tex.size_vec2();
                        let fit_scale =
                            (rect.width() / ts.x.max(1.0)).min(rect.height() / ts.y.max(1.0));
                        let draw_size = ts * fit_scale * draw_zoom;
                        let draw_center = rect.center() + draw_pan;
                        let img_rect = Rect::from_center_size(draw_center, draw_size);
                        ui.painter().with_clip_rect(rect).image(
                            tex.id(),
                            img_rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    } else {
                        ui.painter().text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            t!("welcome_loading_preview"),
                            egui::FontId::proportional(12.5),
                            Color32::from_rgb(130, 136, 150),
                        );
                    }

                    ui.add_space(6.0);

                    // Metadata & Quick Rating Bar
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(t!(label_key))
                                .size(10.5)
                                .strong()
                                .color(Color32::from_rgb(214, 168, 92)),
                        );
                        ui.label(
                            RichText::new(truncate_filename(&photo.file_name, 26))
                                .size(12.0)
                                .strong()
                                .color(Color32::from_rgb(240, 242, 248)),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button(t!("compare_open_develop")).clicked() {
                                open_develop = Some(PathBuf::from(&photo.file_path));
                            }
                        });
                    });

                    ui.horizontal(|ui| {
                        for star in 1u8..=5 {
                            let active = photo.rating >= star;
                            let glyph = if active { "★" } else { "☆" };
                            let col = if active {
                                Color32::from_rgb(214, 168, 92)
                            } else {
                                Color32::from_rgb(95, 100, 114)
                            };
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(glyph).color(col).size(13.0))
                                        .frame(false),
                                )
                                .clicked()
                            {
                                let next_rating = if photo.rating == star { 0 } else { star };
                                rating_update = Some((photo.id, next_rating));
                            }
                        }
                        ui.add_space(8.0);
                        let mut meta_parts = Vec::new();
                        if photo.width > 0 && photo.height > 0 {
                            meta_parts.push(format!("{}×{}", photo.width, photo.height));
                        }
                        if let Some(ref cam) = photo.camera_model {
                            if !cam.trim().is_empty() {
                                meta_parts.push(cam.trim().to_string());
                            }
                        }
                        if let Some(ref dt) = photo.created_at {
                            meta_parts.push(format_date_short(dt).to_string());
                        }
                        ui.label(
                            RichText::new(meta_parts.join(" · "))
                                .size(10.5)
                                .color(Color32::from_rgb(145, 150, 164)),
                        );
                    });
                });
        }
    });

    if let Some((pid, rating)) = rating_update {
        let _ = db.update_rating(pid, rating);
        library_state.needs_refresh = true;
    }
    if let Some(path) = open_develop {
        action = CompareAction::OpenInDevelop(path);
    }

    action
}
