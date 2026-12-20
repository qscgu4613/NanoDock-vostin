//! Renders the real menu bar offline to PNG, without touching the desktop.
//! Usage: menubar_preview <icon-dir> <out-dir> <width-dip>
use std::{fs::File, io::BufWriter, path::Path};

use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
use rune::{Env, Runtime};
use shell_ui::{
    MenuBarBackdropMode, MenuBarState, TrayIconViewItem, UiLocale,
    menubar_poll, menubar_view,
};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (icons, out, width) = (&args[1], Path::new(&args[2]), args[3].parse::<f32>().unwrap());
    let scale = 1.5;
    let height = shell_ui::tokens::BAR_WINDOW_HEIGHT_DIP;
    let mut files: Vec<_> = std::fs::read_dir(icons).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    let tray: Vec<TrayIconViewItem> = files
        .iter()
        .enumerate()
        .map(|(i, path)| {
            let img = image::open(path).unwrap().to_rgba8();
            let (w, h) = img.dimensions();
            let name = path.file_stem().unwrap().to_string_lossy().to_string();
            let mut item = TrayIconViewItem::with_straight_rgba(name.clone(), name, w, h, img.into_raw());
            item.is_promoted = i == 0;
            item
        })
        .collect();
    let gpu = Gpu::test_headless().expect("gpu");
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    for (name, luma, expanded) in [("dark", 0.08, false), ("dark_tray", 0.08, true), ("light_tray", 0.95, true)] {
        let mut state = MenuBarState {
            active_app_name: "桌面".into(),
            tray_items: tray.clone(),
            tray_zones_explicit: true,
            tray_background: 0,
            battery_percent: Some(86),
            is_charging: true,
            clock_text: "12月20日 周日 03:20:45".into(),
            backdrop_mode: MenuBarBackdropMode::FrostedBar,
            backdrop_luma: luma,
            network_icon: shell_ui::MenuBarNetworkIconState::Wifi { bars: 3 },
            active_trigger: expanded.then_some(shell_ui::MenuBarTriggerKind::Battery),
            locale: UiLocale::ZhCn,
            window_width_dip: width,
            ..Default::default()
        };
        state.light_wallpaper_top = false;
        state.tray_expanded = expanded;
        state.tray_anim.pos = if expanded { 1.0 } else { 0.0 };
        let mut rt = Runtime::new(state, menubar_view, (width, height), Env::new(true, scale));
        rt.poll = Some(menubar_poll);
        for _ in 0..90 {
            rt.frame(1.0 / 60.0);
        }
        let (w, h) = ((width * scale) as u32, (height * scale) as u32);
        let target = Offscreen::new(&gpu.device, w, h);
        macos_optical::render_runtime_to_offscreen(&mut renderer, &gpu.device, &gpu.queue, &target, &mut rt);
        let mut enc = png::Encoder::new(BufWriter::new(File::create(out.join(format!("{name}.png"))).unwrap()), w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&target.read(&gpu.device)).unwrap();
    }
}
