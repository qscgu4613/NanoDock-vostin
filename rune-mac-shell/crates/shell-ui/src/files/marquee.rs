//! Mouse rubber-band marquee multi-selection for List and Grid views.

use std::collections::HashSet;

use rune::{Drag, El, Phase, Spring, Transition, Tx, el};

use crate::colors::FilesColors;

use super::content_grid::{GRID_GAP_DIP, GRID_PAD_DIP, GRID_ROW_STRIDE_DIP, GRID_TILE_H_DIP, GRID_TILE_W_DIP};
use super::content_list::list_row_height_dip;
use super::list_header::ROW_INSET_X_DIP;
use super::model::{FilesAction, FilesMarqueeState};
use super::state::NanoFilesState;

const MARQUEE_THRESHOLD_DIP: f32 = 4.0;
const LIST_TOP_PAD_DIP: f32 = 4.0;

#[derive(Clone, Copy)]
enum MarqueeLayout {
    List { row_h: f32 },
    Grid { cols: usize },
}

/// Clears selection in `pane_idx` when the user clicks empty background space without modifiers.
pub(super) fn clear_pane_selection(state: &mut NanoFilesState, pane_idx: usize) {
    state.finish_inline_rename(pane_idx);
    state.dismiss_popups();
    state.active_pane = pane_idx;
    if let Some(tab) = state.pane_mut(pane_idx).current_tab_mut() {
        if tab.selected_ids.is_empty() {
            return;
        }
        tab.selected_ids.clear();
        tab.focused_index = None;
    }
    state.dispatch(FilesAction::SetSelectionPaths {
        pane: pane_idx,
        paths: Vec::new(),
    });
}

/// Drives rubber-band marquee selection inside the virtualized List view.
pub(super) fn handle_list_marquee_drag(
    state: &mut NanoFilesState,
    d: &Drag,
    tx: &mut Tx,
    pane_idx: usize,
) {
    let row_h = list_row_height_dip(state.compact_rows);
    handle_marquee_drag(state, d, tx, pane_idx, MarqueeLayout::List { row_h });
}

/// Drives rubber-band marquee selection inside the virtualized Icon Grid view.
pub(super) fn handle_grid_marquee_drag(
    state: &mut NanoFilesState,
    d: &Drag,
    tx: &mut Tx,
    pane_idx: usize,
    cols: usize,
) {
    handle_marquee_drag(state, d, tx, pane_idx, MarqueeLayout::Grid { cols: cols.max(1) });
}

fn handle_marquee_drag(
    state: &mut NanoFilesState,
    d: &Drag,
    tx: &mut Tx,
    pane_idx: usize,
    layout: MarqueeLayout,
) {
    if d.cancelled() {
        state.marquee = None;
        state.marquee_base_ids.clear();
        return;
    }

    let [wx, wy] = d.window_point();
    match d.phase {
        Phase::Down => {
            if state.inline_rename_path.is_some() {
                tx.live_only();
                return;
            }
            let mods = tx.mods();
            let additive = mods.ctrl || mods.cmd || mods.shift;
            state.marquee_base_ids = if additive {
                state
                    .pane(pane_idx)
                    .current_tab()
                    .map(|t| t.selected_ids.clone())
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            state.marquee = Some(FilesMarqueeState {
                pane: pane_idx,
                start_x: wx,
                start_y: wy,
                curr_x: wx,
                curr_y: wy,
                active: false,
                additive,
            });
            tx.live_only();
        }
        Phase::Move => {
            let Some(mut m) = state.marquee else {
                tx.live_only();
                return;
            };
            if m.pane != pane_idx {
                tx.live_only();
                return;
            }
            m.curr_x = wx;
            m.curr_y = wy;
            if !m.active {
                let dist = (m.curr_x - m.start_x).abs().max((m.curr_y - m.start_y).abs());
                if dist <= MARQUEE_THRESHOLD_DIP {
                    state.marquee = Some(m);
                    tx.live_only();
                    return;
                }
                state.dismiss_popups();
                state.active_pane = pane_idx;
                m.active = true;
            }
            state.marquee = Some(m);
            apply_marquee_selection(state, m, layout);
        }
        Phase::Up => {
            let ended = state.marquee.take();
            state.marquee_base_ids.clear();
            if ended.is_none_or(|m| !m.active) {
                tx.live_only();
            }
        }
    }
}

fn apply_marquee_selection(
    state: &mut NanoFilesState,
    marquee: FilesMarqueeState,
    layout: MarqueeLayout,
) {
    let vp = rune::Live::get(&state.content_viewport_rect);
    if vp[2] <= 1.0 || vp[3] <= 1.0 {
        return;
    }

    let (entry_count, scroll_offset) = match state.pane(marquee.pane).current_tab() {
        Some(tab) => (tab.entries.len(), tab.scroll_offset.max(0.0)),
        None => return,
    };

    let min_x = marquee.start_x.min(marquee.curr_x).clamp(vp[0], vp[0] + vp[2]) - vp[0];
    let max_x = marquee.start_x.max(marquee.curr_x).clamp(vp[0], vp[0] + vp[2]) - vp[0];
    let min_y = (marquee.start_y.min(marquee.curr_y).clamp(vp[1], vp[1] + vp[3]) - vp[1]) + scroll_offset;
    let max_y = (marquee.start_y.max(marquee.curr_y).clamp(vp[1], vp[1] + vp[3]) - vp[1]) + scroll_offset;

    let hit_indices = match layout {
        MarqueeLayout::List { row_h } => {
            list_marquee_hit_indices(entry_count, row_h, vp[2], [min_x, min_y, max_x, max_y])
        }
        MarqueeLayout::Grid { cols } => {
            grid_marquee_hit_indices(entry_count, cols, [min_x, min_y, max_x, max_y])
        }
    };

    let (next_ids, next_paths, changed) = {
        let Some(tab) = state.pane(marquee.pane).current_tab() else {
            return;
        };
        let mut seen = HashSet::new();
        let mut ids = Vec::new();
        let mut paths = Vec::new();

        if marquee.additive {
            for base_id in &state.marquee_base_ids {
                if let Some(entry) = tab.entries.iter().find(|e| &e.id == base_id)
                    && seen.insert(entry.id.clone())
                {
                    ids.push(entry.id.clone());
                    paths.push(entry.path.clone());
                }
            }
        }
        for idx in hit_indices {
            if let Some(entry) = tab.entries.get(idx)
                && seen.insert(entry.id.clone())
            {
                ids.push(entry.id.clone());
                paths.push(entry.path.clone());
            }
        }
        let changed = ids != tab.selected_ids;
        (ids, paths, changed)
    };

    if changed {
        if let Some(tab) = state.pane_mut(marquee.pane).current_tab_mut() {
            tab.selected_ids = next_ids;
        }
        state.dispatch(FilesAction::SetSelectionPaths {
            pane: marquee.pane,
            paths: next_paths,
        });
    }
}

/// Computes indices of List rows intersecting content-space marquee bounds `[x0, y0, x1, y1]`.
pub(super) fn list_marquee_hit_indices(
    entry_count: usize,
    row_h: f32,
    viewport_w: f32,
    rect: [f32; 4],
) -> Vec<usize> {
    if entry_count == 0 || row_h <= 0.0 {
        return Vec::new();
    }
    let [x0, y0, x1, y1] = rect;
    let row_left = ROW_INSET_X_DIP;
    let row_right = (viewport_w - ROW_INSET_X_DIP).max(row_left + 1.0);
    if x1 < row_left || x0 > row_right {
        return Vec::new();
    }
    let rel_top = (y0 - LIST_TOP_PAD_DIP).max(0.0);
    let rel_bot = y1 - LIST_TOP_PAD_DIP;
    if rel_bot < 0.0 {
        return Vec::new();
    }
    let first = (rel_top / row_h).floor().max(0.0) as usize;
    let last = (rel_bot / row_h).floor().max(0.0) as usize;
    if first >= entry_count {
        return Vec::new();
    }
    (first..=last.min(entry_count - 1)).collect()
}

/// Computes indices of Grid tiles intersecting content-space marquee bounds `[x0, y0, x1, y1]`.
pub(super) fn grid_marquee_hit_indices(
    entry_count: usize,
    cols: usize,
    rect: [f32; 4],
) -> Vec<usize> {
    if entry_count == 0 || cols == 0 {
        return Vec::new();
    }
    let [x0, y0, x1, y1] = rect;
    let col_stride = GRID_TILE_W_DIP + GRID_GAP_DIP;
    let mut hits = Vec::new();
    for idx in 0..entry_count {
        let c = idx % cols;
        let r = idx / cols;
        let tx0 = GRID_PAD_DIP + (c as f32) * col_stride;
        let ty0 = GRID_PAD_DIP + (r as f32) * GRID_ROW_STRIDE_DIP;
        let tx1 = tx0 + GRID_TILE_W_DIP;
        let ty1 = ty0 + GRID_TILE_H_DIP;
        if x1 >= tx0 && x0 <= tx1 && y1 >= ty0 && y0 <= ty1 {
            hits.push(idx);
        }
    }
    hits
}

/// Renders the translucent rubber-band marquee box clipped to the active file list viewport.
pub(super) fn build_marquee_overlay(state: &NanoFilesState, colors: &FilesColors) -> Option<El> {
    let m = state.marquee?;
    if !m.active {
        return None;
    }
    let vp = rune::Live::get(&state.content_viewport_rect);
    let (x0, y0, x1, y1) = if vp[2] > 1.0 && vp[3] > 1.0 {
        (
            m.start_x.min(m.curr_x).clamp(vp[0], vp[0] + vp[2]),
            m.start_y.min(m.curr_y).clamp(vp[1], vp[1] + vp[3]),
            m.start_x.max(m.curr_x).clamp(vp[0], vp[0] + vp[2]),
            m.start_y.max(m.curr_y).clamp(vp[1], vp[1] + vp[3]),
        )
    } else {
        (
            m.start_x.min(m.curr_x),
            m.start_y.min(m.curr_y),
            m.start_x.max(m.curr_x),
            m.start_y.max(m.curr_y),
        )
    };
    let w = (x1 - x0).max(1.0);
    let h = (y1 - y0).max(1.0);

    Some(
        el().key("nanofiles-marquee-layer")
            .w_full()
            .h_full()
            .inert()
            .child(
                el().key("nanofiles-marquee-box")
                    .absolute(x0, y0)
                    .size(w, h)
                    .radius(3.0)
                    .fill(colors.marquee_fill)
                    .border(1.0, colors.marquee_border)
                    .transition(Transition::none())
                    .motion(Spring::NONE)
                    .inert(),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_marquee_hits_overlapping_rows_with_scroll() {
        // 10 rows of 28pt starting at y=4: row 0=[4..32], row 1=[32..60], row 2=[60..88], row 3=[88..116].
        let hits = list_marquee_hit_indices(10, 28.0, 600.0, [40.0, 40.0, 300.0, 95.0]);
        assert_eq!(hits, vec![1, 2, 3]);
        // Outside horizontal row bounds yields empty.
        assert!(list_marquee_hit_indices(10, 28.0, 600.0, [0.0, 40.0, 2.0, 95.0]).is_empty());
    }

    #[test]
    fn grid_marquee_hits_intersecting_tiles() {
        // 3 columns: tile (0,0) = [14..126, 14..128], tile (1,0) = [136..248, 14..128], tile (0,1) = [14..126, 138..252].
        let hits = grid_marquee_hit_indices(6, 3, [100.0, 100.0, 160.0, 150.0]);
        assert_eq!(hits, vec![0, 1, 3, 4]);
    }
}
