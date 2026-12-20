use std::sync::Arc;
use std::time::Duration;

use super::{gestures, view};
use rune::{Cx, El, Live, TextEdit, Tx};

use crate::motion::{
    AnalyticSpring1D, SPRING_LAUNCHPAD_ENTER, SPRING_LAUNCHPAD_EXIT, SPRING_LAUNCHPAD_FOLDER,
    SPRING_LAUNCHPAD_REDUCE_MOTION_FADE, SPRING_LAUNCHPAD_SCROLL,
};
use crate::{AppsLauncherState, UiLocale, apps_launcher_view};

pub(crate) const LONG_PRESS_EDIT_SECS: f64 = 0.45;
pub(super) const EDGE_FLIP_DWELL_SECS: f64 = 0.42;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tile {
    App(String),
    Folder { name: String, members: Vec<String> },
}

#[derive(Debug, PartialEq, Eq)]
pub enum Edit {
    Move {
        from: usize,
        to: usize,
    },
    MoveInFolder {
        folder: usize,
        from: usize,
        to: usize,
    },
    Merge {
        from: usize,
        onto: usize,
        name: String,
    },
    Rename {
        folder: usize,
        name: String,
    },
    Extract {
        folder: usize,
        member: usize,
        to: usize,
    },
    RemoveApp {
        id: String,
    },
}

pub type EditHandler = Arc<dyn Fn(Edit) -> Option<Vec<Tile>> + Send + Sync>;

pub(super) struct ScrollAxisState {
    pub y: f32,
    pub spring: AnalyticSpring1D,
    pub velocity: f32,
    pub max_y: f32,
    pub edge_rate: f32,
    pub cell_h: f32,
    pub viewport_h: f32,
    pub visible_rows: (usize, usize),
    pub live_offset: Live<[f32; 2]>,
}

impl ScrollAxisState {
    fn new(cell_h: f32, viewport_h: f32) -> Self {
        Self {
            y: 0.0,
            spring: AnalyticSpring1D::new(0.0),
            velocity: 0.0,
            max_y: 0.0,
            edge_rate: 0.0,
            cell_h,
            viewport_h,
            visible_rows: (0, 8),
            live_offset: Live::new([0.0, 0.0]),
        }
    }

    #[inline]
    pub(super) fn compute_row_window(&self) -> (usize, usize) {
        let cell_h = self.cell_h.max(1.0);
        let first_row = ((self.y / cell_h).floor() as isize - 1).max(0) as usize;
        let visible_rows = (self.viewport_h.max(cell_h) / cell_h).ceil() as usize + 3;
        (first_row, first_row + visible_rows)
    }

    /// Snaps the GPU `Live` scroll offset and returns `true` only when the virtualized row window
    /// changed (so smooth scrolling within a row skips full tree rebuilds).
    #[inline]
    pub(super) fn sync_live(&mut self) -> bool {
        self.live_offset.snap([0.0, -self.y]);
        let next = self.compute_row_window();
        if next != self.visible_rows {
            self.visible_rows = next;
            true
        } else {
            false
        }
    }

    pub(super) fn reset(&mut self) {
        self.y = 0.0;
        self.spring.snap(0.0);
        self.velocity = 0.0;
        self.edge_rate = 0.0;
        let _ = self.sync_live();
    }

    pub(super) fn snap_settled(&mut self) {
        self.velocity = 0.0;
        self.edge_rate = 0.0;
        self.spring.snap(self.y);
        let _ = self.sync_live();
    }
}

pub struct ClassicState {
    pub(super) columns: usize,
    pub(super) rows: usize,
    pub(super) tiles: Vec<Tile>,
    pub(super) edit: Option<EditHandler>,
    pub(super) page: usize,
    pub(super) folder: Option<usize>,
    pub(super) closing_folder: Option<usize>,
    pub(super) folder_anim: AnalyticSpring1D,
    pub(super) folder_origin_offset: [f32; 2],
    pub(super) folder_scroll: ScrollAxisState,
    pub(super) title: TextEdit,
    pub(super) drag: Option<gestures::Gesture>,
    pub(super) wheel_at: Option<f64>,
    pub(super) scroll: ScrollAxisState,
    pub(super) folder_live_opacity: Live<f32>,
    pub(super) folder_live_scale: Live<f32>,
    pub(super) folder_live_offset: Live<[f32; 2]>,
    pub(super) folder_backdrop_live_opacity: Live<f32>,
    pub(super) grid_live_opacity: Live<f32>,
    pub(super) grid_live_scale: Live<f32>,
    pub(super) last_visible_reported: usize,
    pub(super) swipe_offset: f32,
    pub(super) just_dropped_key: Option<String>,
    pub(super) clock_now: f64,
    pub(super) last_poll_at: Option<f64>,
}

impl ClassicState {
    /// On grid changes retain the active selection and transient folder rename.
    pub fn reflow(&mut self, previous: &Self, selected: usize) {
        self.page = previous.folder.unwrap_or(selected) / self.capacity();
        self.scroll.y = previous.scroll.y;
        self.scroll.spring.snap(previous.scroll.y);
        self.scroll.viewport_h = previous.scroll.viewport_h;
        self.scroll.cell_h = previous.scroll.cell_h;
        let _ = self.scroll.sync_live();
        if let Some(index) = previous.folder
            && previous.tiles.get(index) == self.tiles.get(index)
        {
            self.open_folder(index);
            self.folder_scroll.y = previous.folder_scroll.y;
            self.folder_scroll.spring.snap(previous.folder_scroll.y);
            let _ = self.folder_scroll.sync_live();
            self.title.replace_text(previous.title.text.clone());
        }
    }

    pub fn new(columns: u32, rows: u32, tiles: Vec<Tile>, edit: Option<EditHandler>) -> Self {
        Self {
            columns: columns.clamp(4, 10) as usize,
            rows: rows.clamp(3, 8) as usize,
            tiles,
            edit,
            page: 0,
            folder: None,
            closing_folder: None,
            folder_anim: AnalyticSpring1D::normalized(0.0),
            folder_origin_offset: [0.0, 0.0],
            folder_scroll: ScrollAxisState::new(132.0, 528.0),
            title: TextEdit::new(""),
            drag: None,
            wheel_at: None,
            scroll: ScrollAxisState::new(138.0, 720.0),
            folder_live_opacity: Live::new(0.0),
            folder_live_scale: Live::new(0.24),
            folder_live_offset: Live::new([0.0, 0.0]),
            folder_backdrop_live_opacity: Live::new(0.0),
            grid_live_opacity: Live::new(1.0),
            grid_live_scale: Live::new(1.0),
            last_visible_reported: 0,
            swipe_offset: 0.0,
            just_dropped_key: None,
            clock_now: 0.0,
            last_poll_at: None,
        }
    }

    #[cfg(test)]
    #[inline]
    pub(super) fn sync_scroll_live(&mut self) -> bool {
        self.scroll.sync_live()
    }

    #[inline]
    pub(super) fn sync_folder_scroll_live(&mut self) -> bool {
        self.folder_scroll.sync_live()
    }

    /// Snaps GPU `Live` folder expand/shrink, translation-from-tile, backdrop veil, and desktop
    /// icon fade-out handles from `folder_anim.pos`.
    #[inline]
    pub(super) fn sync_folder_live(&self, reduce_motion: bool) {
        let progress = self.folder_anim.pos.clamp(0.0, 1.0);
        let (scale, offset, grid_scale) = if reduce_motion {
            (1.0, [0.0, 0.0], 1.0)
        } else {
            let inv = 1.0 - progress;
            (
                0.24 + 0.76 * progress,
                [
                    self.folder_origin_offset[0] * inv,
                    self.folder_origin_offset[1] * inv,
                ],
                1.0 + 0.035 * progress,
            )
        };
        let folder_alpha = (progress * 1.45).clamp(0.0, 1.0);
        // Clear desktop icons early so their colors do not shift the expanding folder glass,
        // and lock the backdrop veil to `folder_alpha` so there is no trailing color drift.
        let grid_alpha = (1.0 - progress * 2.0).clamp(0.0, 1.0);
        self.folder_live_opacity.snap(folder_alpha);
        self.folder_live_scale.snap(scale);
        self.folder_live_offset.snap(offset);
        self.folder_backdrop_live_opacity.snap(folder_alpha);
        self.grid_live_opacity.snap(grid_alpha);
        self.grid_live_scale.snap(grid_scale);
    }

    /// Snaps all in-flight classic springs to their target values (for deterministic snapshots).
    pub(crate) fn snap_settled(&mut self) {
        self.scroll.snap_settled();
        self.folder_scroll.snap_settled();
        if self.folder.is_some() {
            self.folder_anim.snap(1.0);
            self.closing_folder = None;
        } else {
            self.folder_anim.snap(0.0);
            self.closing_folder = None;
        }
        self.sync_folder_live(false);
        self.last_poll_at = None;
    }

    pub(crate) fn reset_navigation(&mut self) {
        self.page = 0;
        self.scroll.reset();
        self.folder_scroll.reset();
        self.last_visible_reported = 0;
        self.swipe_offset = 0.0;
        self.just_dropped_key = None;
    }

    pub fn set_tiles(&mut self, tiles: Vec<Tile>) {
        self.tiles = tiles;
        if let Some(folder) = self.folder
            && !matches!(self.tiles.get(folder), Some(Tile::Folder { .. }))
        {
            self.folder = None;
            self.closing_folder = None;
            self.folder_anim.snap(0.0);
            self.folder_scroll.reset();
            self.sync_folder_live(false);
        }
        if let Some(closing) = self.closing_folder
            && !matches!(self.tiles.get(closing), Some(Tile::Folder { .. }))
        {
            self.closing_folder = None;
            self.folder_anim.snap(0.0);
            self.folder_scroll.reset();
            self.sync_folder_live(false);
        }
        self.page = self
            .page
            .min(self.tiles.len().saturating_sub(1) / self.capacity());
    }

    /// Opens a folder immediately settled at `1.0` (used by tests, snapshots, and `reflow`).
    pub fn open_folder(&mut self, index: usize) {
        self.open_folder_at_origin(index, [0.0, 0.0], true);
    }

    /// Opens a folder from screen center, animating `0.0 -> 1.0` unless `reduce_motion` is active.
    #[cfg(test)]
    pub(super) fn open_folder_with_motion(&mut self, index: usize, reduce_motion: bool) {
        self.open_folder_at_origin(index, [0.0, 0.0], reduce_motion);
    }

    /// Opens a folder expanding from `origin_offset` (relative to Launchpad center) to center.
    pub(super) fn open_folder_at_origin(
        &mut self,
        index: usize,
        origin_offset: [f32; 2],
        reduce_motion: bool,
    ) {
        if let Some(Tile::Folder { name, .. }) = self.tiles.get(index) {
            self.title = TextEdit::new(name);
            self.folder = Some(index);
            self.closing_folder = None;
            self.folder_origin_offset = origin_offset;
            self.folder_scroll.reset();
            self.swipe_offset = 0.0;
            self.folder_anim.set_target_with_motion(1.0, reduce_motion);
            self.sync_folder_live(reduce_motion);
        }
    }

    /// Closes the active folder, smoothly shrinking back toward its tile origin (`1.0 -> 0.0`).
    pub(super) fn close_folder_with_motion(&mut self, reduce_motion: bool) -> Option<usize> {
        let index = self.folder?;
        self.commit_title();
        self.folder = None;
        self.swipe_offset = 0.0;
        self.folder_scroll.velocity = 0.0;
        self.folder_scroll.edge_rate = 0.0;
        if reduce_motion {
            self.closing_folder = None;
            self.folder_anim.snap(0.0);
        } else {
            self.closing_folder = Some(index);
            self.folder_anim.retarget(0.0);
        }
        self.sync_folder_live(reduce_motion);
        Some(index)
    }

    pub(crate) fn apply(&mut self, edit: Edit) {
        if let Some(handler) = &self.edit
            && let Some(tiles) = handler(edit)
        {
            self.set_tiles(tiles);
        }
    }

    pub(super) fn commit_title(&mut self) {
        if let Some(folder) = self.folder {
            self.apply(Edit::Rename {
                folder,
                name: self.title.text.clone(),
            });
            if let Some(Tile::Folder { name, .. }) = self.tiles.get(folder) {
                self.title = TextEdit::new(name);
            }
        }
    }

    pub(super) fn capacity(&self) -> usize {
        self.columns * self.rows
    }

    pub(super) fn folder_members(&self) -> Option<&[String]> {
        match self.tiles.get(self.folder?)? {
            Tile::Folder { members, .. } => Some(members),
            _ => None,
        }
    }

    /// Returns `(folder_index, members, progress)` while a folder is open or animating closed.
    pub(super) fn presented_folder(&self) -> Option<(usize, &[String], f32)> {
        let idx = self.folder.or(self.closing_folder)?;
        let progress = self.folder_anim.pos.clamp(0.0, 1.0);
        if self.folder.is_none() && progress <= 0.002 {
            return None;
        }
        match self.tiles.get(idx)? {
            Tile::Folder { members, .. } => Some((idx, members, progress)),
            _ => None,
        }
    }
}

pub(super) fn folder_name(locale: UiLocale) -> &'static str {
    crate::apps_launcher::menus::untitled_folder_name(locale)
}

/// Steps edge auto-scroll, drag-release momentum coasting, and wheel/overscroll spring on one
/// vertical [`ScrollAxisState`]. Returns `(needs_rebuild, live_updated, needs_frame)`.
fn step_scroll_axis(
    axis: &mut ScrollAxisState,
    dragging_bg: bool,
    dragging_icon: bool,
    dt: f32,
    reduce_motion: bool,
) -> (bool, bool, bool) {
    let mut moved = false;
    let mut needs_frame = false;

    if axis.edge_rate.abs() > 1.0 && dragging_icon {
        let next_y = (axis.y + axis.edge_rate * dt).clamp(0.0, axis.max_y);
        if (next_y - axis.y).abs() > 0.01 {
            axis.y = next_y;
            axis.spring.snap(next_y);
            moved = true;
        }
        if (axis.edge_rate < 0.0 && axis.y > 0.0) || (axis.edge_rate > 0.0 && axis.y < axis.max_y) {
            needs_frame = true;
        }
    } else if !dragging_bg {
        if axis.velocity.abs() > 1.0 {
            if reduce_motion {
                axis.velocity = 0.0;
                axis.y = axis.y.clamp(0.0, axis.max_y);
                axis.spring.snap(axis.y);
                moved = true;
            } else {
                axis.y += axis.velocity * dt;
                axis.velocity *= (-4.8 * dt).exp();
                if axis.y < 0.0 || axis.y > axis.max_y {
                    let clamped = axis.y.clamp(-72.0, axis.max_y + 72.0);
                    axis.y = clamped;
                    axis.spring.pos = clamped;
                    axis.spring.vel = axis.velocity * 0.25;
                    axis.spring.retarget(clamped.clamp(0.0, axis.max_y));
                    axis.velocity = 0.0;
                } else if axis.velocity.abs() < 10.0 {
                    axis.velocity = 0.0;
                    axis.spring.snap(axis.y);
                }
                moved = true;
                needs_frame = true;
            }
        } else if !axis.spring.settled {
            if axis
                .spring
                .step_with_motion(SPRING_LAUNCHPAD_SCROLL, dt, reduce_motion)
            {
                axis.y = axis.spring.pos;
                moved = true;
            }
            if !axis.spring.settled {
                needs_frame = true;
            }
        }
    }

    let rebuilt = if moved {
        axis.sync_live() || dragging_icon
    } else {
        false
    };
    (rebuilt, moved, needs_frame)
}

fn step_open_close_animation(
    s: &mut AppsLauncherState,
    now: f64,
    tx: &mut Tx,
) -> (bool, bool, Option<f32>, bool) {
    if s.open_anim.settled && !s.closing {
        s.last_open_poll_at = None;
        return (false, false, None, false);
    }
    let dt = s
        .last_open_poll_at
        .map_or(1.0 / 120.0, |prev| (now - prev).clamp(1.0 / 240.0, 1.0 / 20.0) as f32);
    let spring = if s.reduce_motion {
        SPRING_LAUNCHPAD_REDUCE_MOTION_FADE
    } else if s.closing {
        SPRING_LAUNCHPAD_EXIT
    } else {
        SPRING_LAUNCHPAD_ENTER
    };
    let moved = s.open_anim.step(spring, dt);
    s.open_anim.pos = s.open_anim.pos.clamp(0.0, 1.0);
    let is_classic = s.classic.is_some();
    let mut completed_close = false;
    if s.closing && (s.open_anim.settled || s.open_anim.pos <= 0.015) {
        s.open_anim.snap(0.0);
        s.closing = false;
        s.is_open = false;
        s.last_open_poll_at = None;
        completed_close = true;
    } else if !s.open_anim.settled {
        s.last_open_poll_at = Some(now);
        tx.wake_after(Duration::ZERO);
    } else {
        s.last_open_poll_at = None;
    }
    s.sync_open_live(is_classic);
    let p = s.open_anim.pos.clamp(0.0, 1.0);
    let report_progress = if completed_close
        || s.open_anim.settled
        || (p - s.last_reported_open_progress).abs() >= 0.005
    {
        s.last_reported_open_progress = p;
        Some(p)
    } else {
        None
    };
    (moved || completed_close, completed_close, report_progress, !s.open_anim.settled)
}

fn step_start_group_folder_animation(
    s: &mut AppsLauncherState,
    now: f64,
    reduce_motion: bool,
    tx: &mut Tx,
) -> (bool, bool) {
    if s.group_folder_anim.settled {
        return (false, false);
    }
    let dt = s
        .last_group_folder_poll_at
        .map_or(1.0 / 120.0, |prev| (now - prev).clamp(1.0 / 240.0, 1.0 / 20.0) as f32);
    let mut live_updated = false;
    let mut rebuilt = false;
    if s.group_folder_anim
        .step_with_motion(SPRING_LAUNCHPAD_FOLDER, dt, reduce_motion)
    {
        s.group_folder_anim.pos = s.group_folder_anim.pos.clamp(0.0, 1.0);
        s.sync_group_folder_live();
        live_updated = true;
    }
    if s.group_folder_anim.settled && s.expanded_category_group.is_none() {
        s.closing_category_group = None;
        rebuilt = true;
    }
    if !s.group_folder_anim.settled {
        s.last_group_folder_poll_at = Some(now);
        tx.wake_after(Duration::ZERO);
    } else {
        s.last_group_folder_poll_at = None;
    }
    (rebuilt, live_updated)
}

/// Frame poll hook driving Launchpad open/close spring animations, 450ms long-press edit mode,
/// edge-hold page flipping, smooth desktop & folder scroll momentum physics, and folder
/// expand/shrink springs — with strictly zero idle wakeups.
pub fn launcher_poll(s: &mut AppsLauncherState, now: f64, tx: &mut Tx) -> bool {
    let mut rebuilt = false;
    let mut live_updated = false;
    let mut needs_frame = false;
    let mut flip_to: Option<usize> = None;
    let mut report_visible_idx: Option<usize> = None;
    let reduce_motion = s.reduce_motion;
    let scroll_mode = s.scroll_mode;

    // 0. Fast Launchpad open / close animation (`Live` opacity + scale, synchronized DWM backdrop).
    let (open_live, completed_close, report_open_progress, open_more) =
        step_open_close_animation(s, now, tx);
    live_updated |= open_live;
    needs_frame |= open_more;

    if let Some(c) = &mut s.classic {
        c.clock_now = now;
        let dt = c
            .last_poll_at
            .map_or(1.0 / 120.0, |prev| (now - prev).clamp(1.0 / 240.0, 1.0 / 20.0) as f32);

        // 1. Long-press edit mode activation & repeatable edge-hold page flip.
        if let Some(g) = &mut c.drag {
            if let Some(down_at) = g.long_press_at
                && !g.moving
                && !g.is_background
            {
                if now - down_at >= LONG_PRESS_EDIT_SECS {
                    g.long_press_at = None;
                    g.entered_edit = true;
                    if !s.editing {
                        s.editing = true;
                        s.context_menu_app_id = None;
                        s.toolbar_menu_open = false;
                        rebuilt = true;
                    }
                } else {
                    tx.wake_at(down_at + LONG_PRESS_EDIT_SECS);
                }
            }
            if g.moving
                && !g.is_background
                && let Some(edge_at) = g.edge_enter_at
                && g.edge != 0
            {
                if now - edge_at >= EDGE_FLIP_DWELL_SECS {
                    g.edge_enter_at = Some(now);
                    flip_to = Some(c.page.saturating_add_signed(g.edge));
                    tx.wake_at(now + EDGE_FLIP_DWELL_SECS);
                    rebuilt = true;
                } else {
                    tx.wake_at(edge_at + EDGE_FLIP_DWELL_SECS);
                }
            }
        }

        let dragging_bg = c
            .drag
            .as_ref()
            .is_some_and(|g| g.moving && g.is_background);
        let dragging_icon = c
            .drag
            .as_ref()
            .is_some_and(|g| g.moving && !g.is_background);

        // 2a. Desktop scroll-mode physics.
        if scroll_mode && c.folder.is_none() {
            let prev_y = c.scroll.y;
            let (s_reb, s_live, s_more) =
                step_scroll_axis(&mut c.scroll, dragging_bg, dragging_icon, dt, reduce_motion);
            rebuilt |= s_reb;
            live_updated |= s_live;
            needs_frame |= s_more;
            if (c.scroll.y - prev_y).abs() > 0.5 && c.scroll.cell_h > 1.0 {
                let first_row = (c.scroll.y.max(0.0) / c.scroll.cell_h).floor() as usize;
                let vis_idx = first_row * c.columns;
                if vis_idx != c.last_visible_reported {
                    c.last_visible_reported = vis_idx;
                    report_visible_idx = Some(vis_idx);
                }
            }
        }

        // 2b. Expanded folder vertical scroll physics (for folders with > 4 rows).
        if c.folder.is_some() {
            let (f_reb, f_live, f_more) = step_scroll_axis(
                &mut c.folder_scroll,
                dragging_bg,
                dragging_icon,
                dt,
                reduce_motion,
            );
            rebuilt |= f_reb;
            live_updated |= f_live;
            needs_frame |= f_more;
        }

        // 3. Folder expand / shrink spring transition (GPU Live opacity/scale/offset).
        if !c.folder_anim.settled {
            if c.folder_anim
                .step_with_motion(SPRING_LAUNCHPAD_FOLDER, dt, reduce_motion)
            {
                c.folder_anim.pos = c.folder_anim.pos.clamp(0.0, 1.0);
                c.sync_folder_live(reduce_motion);
                live_updated = true;
            }
            if c.folder_anim.settled && c.folder.is_none() {
                c.closing_folder = None;
                rebuilt = true;
            }
            if !c.folder_anim.settled {
                needs_frame = true;
            }
        }

        if needs_frame {
            c.last_poll_at = Some(now);
            tx.wake_after(Duration::ZERO);
        } else {
            c.last_poll_at = None;
        }
    } else {
        let (gf_reb, gf_live) = step_start_group_folder_animation(s, now, reduce_motion, tx);
        rebuilt |= gf_reb;
        live_updated |= gf_live;
    }

    if let Some(next_page) = flip_to {
        gestures::page(s, next_page);
        rebuilt = true;
    }
    if let Some(vis_idx) = report_visible_idx
        && let Some(cb) = &s.callbacks.on_visible_range_change
    {
        cb(vis_idx);
    }
    if let Some(p) = report_open_progress
        && let Some(cb) = &s.callbacks.on_open_progress
    {
        cb(p);
    }
    if completed_close
        && let Some(cb) = &s.callbacks.on_close_animation_complete
    {
        cb();
    }

    if let Some((down_at, _)) = s.floating_long_press {
        if now - down_at >= LONG_PRESS_EDIT_SECS {
            s.floating_long_press = None;
            s.floating_entered_edit = true;
            if !s.editing {
                s.editing = true;
                s.context_menu_app_id = None;
                s.toolbar_menu_open = false;
                rebuilt = true;
            }
        } else {
            tx.wake_at(down_at + LONG_PRESS_EDIT_SECS);
        }
    }
    if !rebuilt && live_updated {
        tx.live_only();
    }
    rebuilt
}

/// Entry point for the shared Rune window. Existing floating snapshots use the original view.
pub fn launcher_view(s: &AppsLauncherState, cx: &mut Cx<AppsLauncherState>) -> El {
    match &s.classic {
        Some(classic) => view::fullscreen(s, classic, cx),
        None => apps_launcher_view(s, cx),
    }
}
