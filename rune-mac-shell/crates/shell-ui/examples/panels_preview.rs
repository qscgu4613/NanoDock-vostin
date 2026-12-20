//! Renders the real menu bar panels offline to PNG, without touching the desktop.
//! Usage: panels_preview <out-dir>
use std::{fs::File, io::BufWriter, path::Path};

use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
use rune::{Cx, El, Env, Runtime, el};
use shell_ui::i18n::{build_apple_menu_items, build_window_menu_items, build_workspace_menu_items};
use shell_ui::{
    BatteryPopoverState, ControlCenterNetworkKind, ControlCenterState, NetworkMenuState,
    NotificationCenterState, PopoverCallbacks, PopoverContent, PopoverState, UiLocale,
    WifiNetworkViewItem, compute_popover_size_dip, popover_view,
};

const PAD: f32 = 24.0;

fn wifi(name: &str, bars: u8, connected: bool) -> WifiNetworkViewItem {
    WifiNetworkViewItem {
        ssid: name.into(),
        signal_quality: bars * 30,
        signal_bars: bars,
        secured: true,
        security_tag: "WPA2".into(),
        cipher_tag: "AES".into(),
        phy_generation: "Wi-Fi 6".into(),
        connected,
        has_profile: connected,
        interface_guid_u128: 1,
    }
}

fn view(s: &PopoverState, cx: &mut Cx<PopoverState>) -> El {
    let (w, h) = s.size_dip();
    el().w_full().h_full().child(el().absolute(PAD, PAD).size(w, h).child(popover_view(s, cx)))
}

fn main() {
    let out = std::env::args().nth(1).unwrap();
    let locale = UiLocale::ZhCn;
    let cc = ControlCenterState {
        volume_percent: 45,
        wifi_connected: true,
        wifi_radio_on: true,
        wifi_ssid: Some("示例网络".into()),
        wifi_signal_bars: Some(3),
        wifi_networks: vec![wifi("示例网络", 3, true), wifi("邻居的网络", 2, false), wifi("访客", 1, false)],
        network_kind: ControlCenterNetworkKind::Wifi,
        bluetooth_available: true,
        bluetooth_enabled: true,
        brightness_percent: Some(70),
        night_light_enabled: Some(false),
        energy_saver_enabled: Some(false),
        cpu_percent: 18,
        memory_percent: 62,
        locale,
        ..Default::default()
    };
    let music = ControlCenterState {
        media_title: Some("示例歌曲".into()), media_artist: Some("示例歌手".into()),
        media_is_playing: true, media_can_next: true, media_can_prev: true, do_not_disturb: true,
        night_light_enabled: Some(true), ..cc.clone()
    };
    let mut many = cc.clone();
    many.wifi_networks.extend([wifi("另一个很长很长的网络名称示例", 3, false), wifi("五楼", 1, false), wifi("六楼", 2, false)]);
    let clock = shell_ui::popover::PanelClock { year: 2026, month: 12, day: 20, weekday: 0, time: "14:37".into() };
    let weather = Some(shell_ui::popover::PanelWeather { city: "阳泉".into(), degrees: -12, icon: &shell_ui::glass::MOON });
    let time = NotificationCenterState { locale, clock, weather, ..Default::default() };
    let note = |id: u32, title: &str, body: &str| shell_ui::popover::NotificationItemView {
        id, app_name: "微信".into(), title: title.into(), body: body.into(), relative_time: "5 分钟前".into(), ..Default::default()
    };
    let noted = NotificationCenterState { items: vec![note(1, "示例联系人", "明天上午的安排已经确认，请查看附件。"), note(2, "下载完成", "文件已保存到下载文件夹")], ..time.clone() };
    let menu = |items| PopoverContent::Menu { title: None, items };
    let panels = [
        ("logo", menu(build_apple_menu_items(locale, true))),
        ("window", menu(build_window_menu_items(locale, true, false))),
        ("workspace", menu(build_workspace_menu_items(locale, "Alt+Space", true, true))),
        ("network", PopoverContent::NetworkMenu(NetworkMenuState { cc: many.clone(), ..Default::default() })),
        ("battery", PopoverContent::Battery(BatteryPopoverState {
            locale, sample_ready: true, on_ac: true, percent: Some(94), full_mwh: Some(70000),
            design_mwh: Some(80000), capacity_mwh: Some(65800), cpu_mw: Some(12000), gpu_mw: Some(9000),
            rest_mw: 8000, total_mw: Some(29000), dc_in_mw: Some(29000), ..Default::default()
        })),
        ("control", PopoverContent::ControlCenter(cc)),
        ("controlmusic", PopoverContent::ControlCenter(music)),
        ("password", PopoverContent::ControlCenter(many.clone())),
        ("bluetooth", PopoverContent::ControlCenter(many)),
        ("clock", PopoverContent::NotificationCenter(time)),
        ("notes", PopoverContent::NotificationCenter(noted)),
    ];
    let gpu = Gpu::test_headless().expect("gpu");
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    let scale = 1.5;
    for (name, content) in panels {
        let (w, h) = compute_popover_size_dip(&content);
        for dark in [true, false] {
            let mut st = PopoverState::new(content.clone(), PopoverCallbacks::default());
            st.backdrop_luma = if dark { 0.08 } else { 0.95 };
            st.snap_open_settled();
            st.set_shadow_margin_dip(0.0);
            match name {
                "password" => {
                    st.open_cc_floating_sheet(shell_ui::ControlCenterSheetKind::Wifi, None);
                    st.snap_wifi_password_drawer_open("邻居的网络", "WPA2", "AES", "12345678", None);
                }
                "bluetooth" => st.open_cc_floating_sheet(shell_ui::ControlCenterSheetKind::Bluetooth, None),
                "logo" => st.open_submenu(7),
                _ => {}
            }
            let (w, h) = st.size_dip();
            let size = (w + PAD * 2.0, h + PAD * 2.0);
            let mut rt = Runtime::new(st, view, size, Env::new(dark, scale));
            rt.set_transparent(true);
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            let (pw, ph) = ((size.0 * scale) as u32, (size.1 * scale) as u32);
            let target = Offscreen::new(&gpu.device, pw, ph);
            macos_optical::render_runtime_to_offscreen(&mut renderer, &gpu.device, &gpu.queue, &target, &mut rt);
            let file = File::create(Path::new(&out).join(format!("p_{name}_{}.png", if dark { "dark" } else { "light" }))).unwrap();
            let mut enc = png::Encoder::new(BufWriter::new(file), pw, ph);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&target.read(&gpu.device)).unwrap();
            println!("{name} {w}x{h}");
        }
    }
}
