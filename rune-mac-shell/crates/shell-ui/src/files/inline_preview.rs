//! Containerless inline Quick Look preview & metadata renderer for the trailing Columns
//! preview pane and toggleable right-hand inspector.

use macos_kit::MacTheme;
use rune::{Color, El, ScrollSpec, SurfaceFit, TextStyle, col, el, row, spacer, text};

use crate::colors::FilesColors;
use crate::i18n::files::FilesStrings;

use super::entry_icon::build_entry_icon_slot;
use super::model::{FilesColumnPreview, QuickLookPreviewKind};

const INLINE_ICON_SIZE_DIP: f32 = 72.0;
const INLINE_MEDIA_RADIUS_DIP: f32 = 8.0;
const INLINE_ARCHIVE_ROW_H_DIP: f32 = 22.0;

/// Renders the containerless Quick Look preview directly in the hero/icon position of the
/// inspector column—no outer card fill, border, or floating glass box.
pub(super) fn build_inline_preview_hero(
    item: &FilesColumnPreview,
    max_w: f32,
    max_h: f32,
    s: &FilesStrings,
    theme: &MacTheme,
    colors: &FilesColors,
) -> El {
    let preview_w = max_w.max(140.0);
    let preview_h = max_h.clamp(140.0, 320.0);

    match item.preview_kind.as_ref() {
        Some(QuickLookPreviewKind::Image(pixels, width, height)) => {
            if let Some(px) = pixels.as_ref().or(item.thumbnail.as_ref()) {
                return build_bare_image_preview(px, *width, *height, preview_w, preview_h);
            }
            build_bare_icon_hero(item, colors, theme)
        }
        Some(QuickLookPreviewKind::Text {
            content, truncated, ..
        }) if !content.trim().is_empty() => {
            build_bare_text_preview(content, *truncated, preview_h, s, theme)
        }
        Some(QuickLookPreviewKind::Archive { items, total }) if !items.is_empty() => {
            build_bare_archive_preview(items, *total, preview_h, s, theme, colors)
        }
        Some(QuickLookPreviewKind::Directory { .. } | QuickLookPreviewKind::Meta { .. })
        | Some(QuickLookPreviewKind::Text { .. } | QuickLookPreviewKind::Archive { .. })
        | None => {
            if let Some(px) = item.thumbnail.as_ref() {
                build_bare_image_preview(px, 0, 0, preview_w, preview_h.min(200.0))
            } else {
                build_bare_icon_hero(item, colors, theme)
            }
        }
    }
}

/// Renders the metadata details list below the inline Quick Look preview and title.
pub(super) fn build_inspector_details(
    item: &FilesColumnPreview,
    s: &FilesStrings,
    theme: &MacTheme,
) -> El {
    let palette = theme.palette();
    let meta_row = |label: &str, value: &str| {
        row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(
                text(label)
                    .font(TextStyle::new(11.5, 500.0))
                    .color(palette.label_tertiary),
            )
            .child(spacer())
            .child(
                text(value)
                    .font(TextStyle::new(11.5, 460.0))
                    .color(palette.label_primary)
                    .truncate(),
            )
    };

    let mut details = col()
        .w_full()
        .gap(6.0)
        .child(meta_row(s.ql_kind, &item.kind_label));

    if let Some(QuickLookPreviewKind::Image(_, w, h)) = &item.preview_kind
        && *w > 0
        && *h > 0
    {
        details = details.child(meta_row(s.ql_dimensions, &format!("{w} × {h}")));
    }

    let size_value = match &item.preview_kind {
        Some(QuickLookPreviewKind::Directory { total_size, .. })
            if !total_size.trim().is_empty() =>
        {
            total_size.as_str()
        }
        _ => item.size_label.as_str(),
    };
    details = details.child(meta_row(s.ql_size, size_value));

    match &item.preview_kind {
        Some(QuickLookPreviewKind::Directory { item_count, .. }) => {
            details = details.child(meta_row(
                s.ql_items_count,
                &format!("{item_count} {}", s.items_unit),
            ));
        }
        Some(QuickLookPreviewKind::Archive { total, .. }) if *total > 0 => {
            details = details.child(meta_row(
                s.ql_items_count,
                &format!("{total} {}", s.items_unit),
            ));
        }
        _ => {}
    }

    details = details.child(meta_row(s.ql_modified, &item.modified_label));

    let extra_note = item.detail_note.as_deref().or_else(|| match &item.preview_kind {
        Some(QuickLookPreviewKind::Meta { detail })
            if !detail.trim().is_empty() && detail.trim() != item.kind_label.trim() =>
        {
            Some(detail.as_str())
        }
        _ => None,
    });
    if let Some(note) = extra_note {
        details = details.child(
            text(note)
                .font(TextStyle::new(11.0, 420.0))
                .color(palette.label_secondary),
        );
    }
    details
}

fn build_bare_icon_hero(
    item: &FilesColumnPreview,
    colors: &FilesColors,
    theme: &MacTheme,
) -> El {
    el().key("nanofiles-inspector-preview-icon")
        .w_full()
        .h(124.0)
        .center()
        .child(build_entry_icon_slot(
            None,
            item.icon_kind,
            INLINE_ICON_SIZE_DIP,
            false,
            colors,
            theme,
        ))
}

fn build_bare_image_preview(
    px: &rune::Pixels,
    width: u32,
    height: u32,
    max_w: f32,
    max_h: f32,
) -> El {
    let (disp_w, disp_h) = fit_inline_image_dimensions(width, height, max_w, max_h);
    el().key("nanofiles-inspector-preview-image-wrap")
        .w_full()
        .center()
        .child(
            el().key("nanofiles-inspector-preview-image")
                .size(disp_w, disp_h)
                .radius(INLINE_MEDIA_RADIUS_DIP)
                .continuous_corners()
                .clip_rounded(INLINE_MEDIA_RADIUS_DIP)
                .pixels_fit(px, SurfaceFit::Fit),
        )
}

fn build_bare_text_preview(
    content: &str,
    truncated: bool,
    max_h: f32,
    s: &FilesStrings,
    theme: &MacTheme,
) -> El {
    let palette = theme.palette();
    let mut inner = col().w_full().gap(6.0).child(
        text(content)
            .font(TextStyle::new(11.5, 420.0))
            .color(palette.label_primary),
    );
    if truncated {
        inner = inner.child(
            text(s.ql_truncated_notice)
                .font(TextStyle::new(10.5, 450.0))
                .color(palette.label_tertiary),
        );
    }
    col()
        .key("nanofiles-inspector-preview-text")
        .w_full()
        .max_h(max_h)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(inner)
}

fn build_bare_archive_preview(
    items: &[(String, String)],
    total: usize,
    max_h: f32,
    s: &FilesStrings,
    theme: &MacTheme,
    colors: &FilesColors,
) -> El {
    let palette = theme.palette();
    let mut list = col().w_full().gap(2.0);
    for (idx, (name, sz)) in items.iter().enumerate() {
        list = list.child(
            row()
                .key(format!("nanofiles-inspector-arc-{idx}"))
                .w_full()
                .h(INLINE_ARCHIVE_ROW_H_DIP)
                .px(4.0)
                .radius(4.0)
                .center_y()
                .fill(if idx % 2 == 1 {
                    colors.row_zebra_bg
                } else {
                    Color::TRANSPARENT
                })
                .child(
                    text(name)
                        .font(TextStyle::new(11.5, 440.0))
                        .color(palette.label_primary)
                        .truncate()
                        .grow(1.0)
                        .shrink(),
                )
                .child(
                    text(sz)
                        .font(TextStyle::new(11.0, 420.0))
                        .color(palette.label_secondary),
                ),
        );
    }
    if total > items.len() {
        list = list.child(
            text(format!("{} · {total} {}", s.ql_archive_contents, s.items_unit))
                .font(TextStyle::new(10.5, 450.0))
                .color(palette.label_tertiary),
        );
    }
    col()
        .key("nanofiles-inspector-preview-archive")
        .w_full()
        .max_h(max_h)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(list)
}

pub(super) fn fit_inline_image_dimensions(w: u32, h: u32, max_w: f32, max_h: f32) -> (f32, f32) {
    if w == 0 || h == 0 {
        return (max_w.clamp(96.0, 260.0), max_h.clamp(96.0, 180.0));
    }
    let wf = w as f32;
    let hf = h as f32;
    let scale = (max_w / wf).min(max_h / hf).min(1.0);
    ((wf * scale).max(64.0), (hf * scale).max(64.0))
}
