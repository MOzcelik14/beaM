//! Interactive viewport overlay for non-destructive Spot Removal (Heal & Clone).

use beam_core::sidecar::{SpotMode, SpotRemoval, MAX_SPOTS};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};

/// Result returned by [`show_spot_overlay`] after handling user pointer interactions.
#[derive(Default)]
pub struct SpotOverlayOutcome {
    pub changed: bool,
    pub commit_history: bool,
}

fn norm_to_screen(p: [f32; 2], rect: Rect) -> Pos2 {
    Pos2::new(
        rect.left() + p[0] * rect.width(),
        rect.top() + p[1] * rect.height(),
    )
}

fn screen_to_norm(p: Pos2, rect: Rect) -> [f32; 2] {
    let w = rect.width().max(1.0);
    let h = rect.height().max(1.0);
    [
        ((p.x - rect.left()) / w).clamp(0.0, 1.0),
        ((p.y - rect.top()) / h).clamp(0.0, 1.0),
    ]
}

/// Renders and handles interactive placement, dragging, selection, and deletion of spots.
#[allow(clippy::too_many_arguments)]
pub fn show_spot_overlay(
    ui: &mut egui::Ui,
    image_rect: Rect,
    spots: &mut Vec<SpotRemoval>,
    selected_spot_id: &mut Option<u64>,
    next_spot_id: &mut u64,
    tool_mode: SpotMode,
    tool_radius: f32,
    tool_feather: f32,
    tool_opacity: f32,
) -> SpotOverlayOutcome {
    let mut out = SpotOverlayOutcome::default();
    let h = image_rect.height().max(1.0);
    let w = image_rect.width().max(1.0);

    let accent = Color32::from_rgb(214, 168, 92);
    let src_color = Color32::from_rgb(120, 190, 235);
    let mut interacted_with_existing = false;
    let mut delete_id: Option<u64> = None;

    for spot in spots.iter_mut() {
        let is_selected = *selected_spot_id == Some(spot.id);
        let radius_px = (spot.radius * h).max(8.0);
        let target_pos = norm_to_screen(spot.target, image_rect);
        let source_pos = norm_to_screen(spot.source, image_rect);

        // Connector line for selected spot
        if is_selected {
            ui.painter().line_segment(
                [target_pos, source_pos],
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(214, 168, 92, 160)),
            );
        }

        // Target circle interaction
        let target_rect =
            Rect::from_center_size(target_pos, Vec2::splat((radius_px * 2.0).max(20.0)));
        let target_resp = ui.interact(
            target_rect,
            ui.make_persistent_id(format!("spot_target_{}", spot.id)),
            Sense::click_and_drag(),
        );
        if target_resp.clicked() || target_resp.drag_started() {
            *selected_spot_id = Some(spot.id);
            interacted_with_existing = true;
        }
        if target_resp.secondary_clicked() {
            delete_id = Some(spot.id);
            interacted_with_existing = true;
        }
        if target_resp.dragged() {
            let d = target_resp.drag_delta();
            spot.target[0] = (spot.target[0] + d.x / w).clamp(0.0, 1.0);
            spot.target[1] = (spot.target[1] + d.y / h).clamp(0.0, 1.0);
            out.changed = true;
            interacted_with_existing = true;
        }
        if target_resp.drag_stopped() {
            out.commit_history = true;
            interacted_with_existing = true;
        }

        let target_stroke = if is_selected {
            Stroke::new(1.8, accent)
        } else {
            Stroke::new(1.2, Color32::from_rgba_unmultiplied(235, 238, 245, 190))
        };
        ui.painter()
            .circle_stroke(target_pos, radius_px, target_stroke);

        // Source circle (shown and draggable for selected spot)
        if is_selected {
            let src_rect =
                Rect::from_center_size(source_pos, Vec2::splat((radius_px * 2.0).max(20.0)));
            let src_resp = ui.interact(
                src_rect,
                ui.make_persistent_id(format!("spot_source_{}", spot.id)),
                Sense::click_and_drag(),
            );
            if src_resp.dragged() {
                let d = src_resp.drag_delta();
                spot.source[0] = (spot.source[0] + d.x / w).clamp(0.0, 1.0);
                spot.source[1] = (spot.source[1] + d.y / h).clamp(0.0, 1.0);
                out.changed = true;
                interacted_with_existing = true;
            }
            if src_resp.drag_stopped() {
                out.commit_history = true;
                interacted_with_existing = true;
            }
            if src_resp.clicked() {
                interacted_with_existing = true;
            }
            ui.painter()
                .circle_stroke(source_pos, radius_px, Stroke::new(1.4, src_color));
        }
    }

    if let Some(id) = delete_id {
        spots.retain(|s| s.id != id);
        if *selected_spot_id == Some(id) {
            *selected_spot_id = spots.last().map(|s| s.id);
        }
        out.changed = true;
        out.commit_history = true;
    }

    // Click empty canvas area to place a new spot
    let bg_resp = ui.interact(
        image_rect,
        ui.make_persistent_id("spot_canvas_add"),
        Sense::click(),
    );
    if !interacted_with_existing && bg_resp.clicked() && spots.len() < MAX_SPOTS {
        if let Some(pos) = bg_resp.interact_pointer_pos() {
            let target = screen_to_norm(pos, image_rect);
            let offset_x = if target[0] > 0.85 { -0.07 } else { 0.07 };
            let source = [(target[0] + offset_x).clamp(0.02, 0.98), target[1]];
            let id = *next_spot_id;
            *next_spot_id = next_spot_id.saturating_add(1);
            spots.push(SpotRemoval {
                id,
                target,
                source,
                radius: tool_radius.clamp(0.002, 0.25),
                feather: tool_feather.clamp(0.0, 1.0),
                opacity: tool_opacity.clamp(0.0, 1.0),
                mode: tool_mode,
            });
            *selected_spot_id = Some(id);
            out.changed = true;
            out.commit_history = true;
        }
    }

    out
}
