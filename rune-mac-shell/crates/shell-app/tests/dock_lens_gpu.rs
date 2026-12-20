//! Exercise D3D11 crop -> D3D12 import -> glass compositing without capturing a desktop.
use macos_optical::OpticalCompositor;
use rune::compose::{Compositor, Frame};
use rune::native_surface::windows::D3d11FrameBridge;
use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
use rune::{Env, NativeSurface, Runtime};
use shell_ui::{DOCK_WINDOW_HEIGHT_DIP, DockCallbacks, DockItemState, DockState, dock_view};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};

const WIDTH: u32 = 1120;
const HEIGHT: u32 = 320;

fn background(
    device: &ID3D11Device,
    dark: bool,
    stripe: bool,
    width: u32,
    height: u32,
) -> ID3D11Texture2D {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width + 80,
        Height: height + 40,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        ..Default::default()
    };
    let mut pixels = vec![0u8; (desc.Width * desc.Height * 4) as usize];
    for (i, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = i as u32 % desc.Width;
        let y = i as u32 / desc.Width;
        // The vertical stripe crosses both lips. The horizontal band stops
        // 34 px short of each lip and can reach it only through the lens.
        let vertical = (480..680).contains(&x);
        let horizontal = x >= 720 && (234..294).contains(&y);
        let inside = stripe && (vertical || horizontal);
        let value = if inside ^ dark { 12 } else { 248 };
        *pixel = [value, value, value, 255];
    }
    let data = D3D11_SUBRESOURCE_DATA {
        pSysMem: pixels.as_ptr().cast(),
        SysMemPitch: desc.Width * 4,
        SysMemSlicePitch: 0,
    };
    let mut texture = None;
    unsafe { device.CreateTexture2D(&desc, Some(&data), Some(&mut texture)) }.unwrap();
    texture.unwrap()
}

fn capture_device() -> (ID3D11Device, ID3D11DeviceContext) {
    let (mut device, mut context) = (None, None);
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
    }
    .unwrap();
    (device.unwrap(), context.unwrap())
}

#[test]
fn independent_gpu_crop_refracts_and_clears_on_next_frame() {
    let Some(gpu) = Gpu::test_headless() else {
        return;
    };
    let (device, context) = capture_device();
    let mut bridge = D3d11FrameBridge::new(&device).unwrap();
    let surface = NativeSurface::new();
    let mut comp = OpticalCompositor::new().with_lens_surface(surface.clone());
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    let target = Offscreen::new(&gpu.device, WIDTH, HEIGHT);
    let window = (560.0, DOCK_WINDOW_HEIGHT_DIP);
    let default_blur = shell_ui::dock::DEFAULT_DOCK_BLUR_PERCENT;
    for (name, dark, reduced, blur) in [
        ("light", false, false, default_blur),
        ("dark", true, false, default_blur),
        ("reduced", true, true, default_blur),
        ("medium", false, false, 50),
        ("clear", false, false, 0),
        ("strong", false, false, 100),
    ] {
        let items = (0..5)
            .map(|i| DockItemState::new(format!("item{i}"), "App"))
            .collect();
        let mut dock = DockState::new(items, DockCallbacks::default(), window);
        dock.set_pixel_scale(2.0);
        dock.dark = dark;
        dock.blur_percent = blur;
        dock.set_reduce_transparency(reduced);
        let mut rt = Runtime::new(dock, dock_view, window, Env::new(dark, 2.0));
        rt.set_transparent(true);
        rt.frame(0.0);
        let bounds = rt.state.current_resting_bounds();
        let top = (bounds.y * 2.0).round() as u32;
        let bottom = ((bounds.y + bounds.height) * 2.0).round() as u32;
        let mut render = || {
            renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            comp.render(&mut Frame {
                device: &gpu.device,
                queue: &gpu.queue,
                encoder: &mut encoder,
                target: &target.view,
                format: OFFSCREEN_FORMAT,
                size: (WIDTH, HEIGHT),
                dt: 0.0,
                update_ms: 0.0,
                rt: &mut rt,
                ui: &mut renderer,
            });
            target.copy(&mut encoder);
            renderer.submit(&gpu.queue, encoder);
            target.read(&gpu.device)
        };
        let before = render();
        let mut publish = |stripe, id| {
            let tex = background(&device, dark, stripe, WIDTH, HEIGHT);
            let shared = bridge
                .import_slice_rect(&context, &tex, 0, [20, 20, WIDTH, HEIGHT])
                .unwrap();
            surface.push_shared(shared, id).unwrap();
        };
        publish(true, 1);
        let marked = render();
        publish(false, 2);
        let clear = render();
        surface.clear();
        assert!(
            render() == before,
            "stale {name} frame after releasing the capture"
        );
        if let Some(dir) = std::env::var_os("DOCK_P0_VISUAL_DIR") {
            std::fs::write(
                std::path::PathBuf::from(dir).join(format!("gpu-{name}.rgba")),
                &marked,
            )
            .unwrap();
        }
        if reduced || blur == 0 {
            assert!(marked == clear);
            continue;
        }
        let contrast = |x: u32, row: u32| {
            let index = ((row * WIDTH + x) * 4 + 1) as usize;
            marked[index].abs_diff(clear[index])
        };
        // A blur alone fades toward the edge. Refraction reverses that gradient.
        for (lip, inner) in [(top + 2, top + 14), (bottom - 3, bottom - 15)] {
            let rim = contrast(770, lip);
            let body = contrast(770, inner);
            assert!(
                rim > body.saturating_add(30),
                "{name} at {lip}: missing refraction, rim={rim}, body={body}"
            );
        }
        // The crop has a hard step at x=460. Its transition must stay soft all
        // the way to both lips, including the first DIP of the highlight.
        for row in [top + 1, top + 5, top + 16, bottom - 2] {
            let outside = contrast(446, row);
            let boundary = contrast(460, row);
            let inside = contrast(484, row);
            assert!(
                outside > 5 && boundary >= outside + 15 && inside > boundary + 15,
                "{name} at {row}: expected a soft transition, got {outside}, {boundary}, {inside}"
            );
            let step = (450..470)
                .map(|x| contrast(x, row).abs_diff(contrast(x + 1, row)))
                .max()
                .unwrap();
            assert!(
                step < 20,
                "{name} at {row}: sharp desktop edge visible through glass, step={step}"
            );
        }
        assert_eq!(contrast(WIDTH / 2, (top + bottom) / 2), 0, "icon must stay sharp");
    }
}

#[test]
fn desktop_frame_reaches_all_center_cards_and_clears_on_release() {
    use shell_ui::{
        BatteryPopoverState, ControlCenterSheetKind, ImePopoverState, ImeProfileViewItem,
        NetworkMenuState, NetworkMenuTab, NotificationCenterState, NotificationItemView,
        PopoverCallbacks, PopoverContent, PopoverState, compute_popover_size_dip, popover_view,
    };
    let Some(gpu) = Gpu::test_headless() else {
        return;
    };
    let (device, context) = capture_device();
    let mut bridge = D3d11FrameBridge::new(&device).unwrap();
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    let surface = NativeSurface::new();
    let mut comp = OpticalCompositor::new().with_lens_surface(surface.clone());
    for (name, dark, reduced) in [
        ("light", false, false),
        ("dark", true, false),
        ("rt", true, true),
    ] {
        for panel in [
            "control",
            "notification",
            "wifi",
            "network-wifi",
            "network-wired",
            "battery",
            "ime",
            "frosted",
        ] {
            let (content, keys): (_, &[&str]) = match panel {
                "notification" | "frosted" => {
                    let items = (0..3)
                        .map(|id| NotificationItemView {
                            id,
                            app_name: "Calendar".into(),
                            title: format!("Meeting {id}"),
                            body: "Room 12".into(),
                            ..Default::default()
                        })
                        .collect();
                    (
                        PopoverContent::NotificationCenter(NotificationCenterState {
                            items,
                            frosted_cards: panel == "frosted",
                            ..Default::default()
                        }),
                        &["nc-card-0-0", "nc-card-0-1", "nc-card-0-2", "nc-edit-widgets"],
                    )
                }
                "wifi" => (
                    PopoverContent::ControlCenter(Default::default()),
                    &["cc-floating-sheet"],
                ),
                "network-wifi" => (
                    PopoverContent::NetworkMenu(NetworkMenuState {
                        active_tab: NetworkMenuTab::Wifi,
                        cc: Default::default(),
                    }),
                    &["cc-floating-sheet"],
                ),
                "network-wired" => (
                    PopoverContent::NetworkMenu(NetworkMenuState {
                        active_tab: NetworkMenuTab::Wired,
                        cc: Default::default(),
                    }),
                    &["cc-floating-sheet"],
                ),
                "battery" => (
                    PopoverContent::Battery(BatteryPopoverState {
                        sample_ready: true,
                        present: true,
                        percent: Some(74),
                        ..Default::default()
                    }),
                    &["battery-floating-sheet"],
                ),
                "ime" => (
                    PopoverContent::Ime(ImePopoverState {
                        capsule_label: "中".to_string(),
                        active_profile_name: "微软拼音".to_string(),
                        active_language_label: "中文(简体)".to_string(),
                        is_cjk_ime: true,
                        native_mode: true,
                        native_punctuation: true,
                        profiles: vec![
                            ImeProfileViewItem {
                                id: "tsf:0804:ms".to_string(),
                                name: "微软拼音".to_string(),
                                language_label: "中文(简体)".to_string(),
                                short_code: "中".to_string(),
                                is_active: true,
                                is_ime: true,
                            },
                            ImeProfileViewItem {
                                id: "kbd:0409".to_string(),
                                name: "English (US)".to_string(),
                                language_label: "English (US)".to_string(),
                                short_code: "EN".to_string(),
                                is_active: false,
                                is_ime: false,
                            },
                        ],
                        ..Default::default()
                    }),
                    &["ime-floating-sheet"],
                ),
                _ => (
                    PopoverContent::ControlCenter(Default::default()),
                    &[
                        "cc-connectivity-card",
                        "cc-media-card",
                        "cc-modes",
                        "cc-tools",
                        "cc-sound-card",
                    ],
                ),
            };
            let card_size = compute_popover_size_dip(&content);
            let mut state = PopoverState::new(content, PopoverCallbacks::default());
            state.dark = dark;
            state.set_reduce_transparency(reduced);
            state.set_shadow_margin_dip(4.0);
            let size = state.window_size_dip();
            assert_eq!(size, (card_size.0 + 8., card_size.1 + 8.));
            state.snap_open_settled();
            if panel == "wifi" {
                state.snap_cc_floating_sheet_settled(ControlCenterSheetKind::Wifi);
            }
            let mut rt = Runtime::new(state, popover_view, size, Env::new(dark, 1.0));
            rt.set_transparent(true);
            rt.frame(0.0);
            let (w, h) = (size.0 as u32, size.1 as u32);
            let probe = matches!(
                panel,
                "control" | "notification" | "network-wifi" | "network-wired" | "battery" | "ime"
            )
            .then(|| rt.presented(keys[0]).unwrap().0);
            let target = Offscreen::new(&gpu.device, w, h);
            let mut render = || {
                renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
                let mut encoder = gpu.device.create_command_encoder(&Default::default());
                comp.render(&mut Frame {
                    device: &gpu.device,
                    queue: &gpu.queue,
                    encoder: &mut encoder,
                    target: &target.view,
                    format: OFFSCREEN_FORMAT,
                    size: (w, h),
                    dt: 0.0,
                    update_ms: 0.0,
                    rt: &mut rt,
                    ui: &mut renderer,
                });
                target.copy(&mut encoder);
                renderer.submit(&gpu.queue, encoder);
                target.read(&gpu.device)
            };
            let baseline = render();
            let mut publish = |black, id| {
                let texture = background(&device, black, false, w, h);
                let shared = bridge
                    .import_slice_rect(&context, &texture, 0, [20, 20, w, h])
                    .unwrap();
                surface.push_shared(shared, id).unwrap();
            };
            publish(false, 1);
            let light = render();
            assert!(
                render() == light,
                "{panel} {name} changed on an identical frame"
            );
            publish(true, 2);
            let shadow = render();
            if let Some(rect) = probe {
                let tex = background(&device, false, false, w, h);
                paint_bottom_stripe(&context, &tex, w, rect);
                let shared = bridge.import_slice_rect(&context, &tex, 0, [20, 20, w, h]).unwrap();
                surface.push_shared(shared, 3).unwrap();
                let striped = render();
                if reduced {
                    assert!(striped == light);
                } else {
                    assert_refracted_lip(&light, &striped, w, rect, panel);
                }
            }
            surface.clear();
            assert!(render() == baseline, "{panel} {name} retained an old frame");
            if let Some(dir) = std::env::var_os("DOCK_P0_VISUAL_DIR") {
                let path =
                    std::path::PathBuf::from(dir).join(format!("{panel}-{name}-{w}x{h}.rgba"));
                std::fs::write(path, if dark { &shadow } else { &light }).unwrap();
            }
            if reduced {
                assert!(
                    shadow == light,
                    "{panel} {name} unexpectedly sampled the desktop"
                );
                continue;
            }
            for &key in keys {
                let [x, y, width, height] = rt.presented(key).expect(key).0;
                let mut different = 0;
                for row in y as u32..((y + height) as u32).min(h) {
                    for col in x as u32..((x + width) as u32).min(w) {
                        let i = ((row * w + col) * 4 + 1) as usize;
                        different += usize::from(light[i].abs_diff(shadow[i]) > 16);
                    }
                }
                if panel == "frosted" && key.starts_with("nc-card-") {
                    assert_eq!(different, 0, "frosted notification sampled a desktop lens");
                    continue;
                }
                assert!(
                    different as f32 > width * height * 0.15,
                    "{panel} {name} {key} only changed {different} pixels"
                );
            }
        }
    }
}

// Put a dark band below the upper lip's local blur reach (`y + 24..y + 46`).
// With Dock's directional rim optics, the upper lip pulls the band inward while
// the nearby body (`y + 8`) remains mostly untouched.
fn paint_bottom_stripe(
    context: &ID3D11DeviceContext, texture: &ID3D11Texture2D, w: u32, rect: [f32; 4],
) {
    let top = 20 + (rect[1] + 24.0) as u32;
    let bottom = 20 + (rect[1] + rect[3].min(48.0)).max(rect[1] + 28.0) as u32;
    let band = vec![0xff0c0c0c_u32; (w * (bottom - top)) as usize];
    let dest = D3D11_BOX { left: 20, top, front: 0, right: 20 + w, bottom, back: 1 };
    unsafe { context.UpdateSubresource(texture, 0, Some(&dest), band.as_ptr().cast(), w * 4, 0) };
}

fn assert_refracted_lip(light: &[u8], striped: &[u8], w: u32, rect: [f32; 4], panel: &str) {
    let x = (rect[0] + rect[2] * 0.5) as u32;
    let delta = |offset: u32| {
        let i = (((rect[1] as u32 + offset) * w + x) * 4 + 1) as usize;
        light[i].abs_diff(striped[i])
    };
    let lip = (0..4).map(delta).max().unwrap();
    let body = delta(8);
    assert!(lip > 20 && lip > body.saturating_add(12),
        "{panel}: expected displaced stripe at lip, measured {lip} vs body {body}");
}

fn solid_background(device: &ID3D11Device, rgb: [u8; 3], width: u32, height: u32) -> ID3D11Texture2D {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        ..Default::default()
    };
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    for px in pixels.as_chunks_mut::<4>().0 {
        *px = [rgb[2], rgb[1], rgb[0], 255];
    }
    let data = D3D11_SUBRESOURCE_DATA {
        pSysMem: pixels.as_ptr().cast(),
        SysMemPitch: width * 4,
        SysMemSlicePitch: 0,
    };
    let mut texture = None;
    unsafe { device.CreateTexture2D(&desc, Some(&data), Some(&mut texture)) }.unwrap();
    texture.unwrap()
}

#[test]
fn tinted_light_dock_matches_macos_luminance_and_removes_grey_border() {
    let Some(gpu) = Gpu::test_headless() else {
        return;
    };
    let (device, context) = capture_device();
    let mut bridge = D3d11FrameBridge::new(&device).unwrap();
    let surface = NativeSurface::new();
    let mut comp = OpticalCompositor::new().with_lens_surface(surface.clone());
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    let target = Offscreen::new(&gpu.device, WIDTH, HEIGHT);
    let window = (560.0, DOCK_WINDOW_HEIGHT_DIP);

    let items = (0..5)
        .map(|i| DockItemState::new(format!("item{i}"), "App"))
        .collect();
    let mut dock = DockState::new(items, DockCallbacks::default(), window);
    dock.set_pixel_scale(2.0);
    dock.dark = false;
    dock.glass_tinted = true;
    dock.blur_percent = shell_ui::dock::DEFAULT_DOCK_BLUR_PERCENT;
    let mut rt = Runtime::new(dock, dock_view, window, Env::new(false, 2.0));
    rt.set_transparent(true);
    rt.frame(0.0);
    let bounds = rt.state.current_resting_bounds();
    // Sample inside the clean top glass band (above icon shadows) at the pill's horizontal center.
    let sample_x = ((bounds.x + bounds.width * 0.5) * 2.0).round() as u32;
    let top = (bounds.y * 2.0).round() as u32;
    let body_y = top + 6;

    for (id, bg_val, expected) in [(1u64, 255u8, 225u8), (2u64, 244u8, 218u8)] {
        let tex = solid_background(&device, [bg_val, bg_val, bg_val], WIDTH, HEIGHT);
        let shared = bridge
            .import_slice_rect(&context, &tex, 0, [0, 0, WIDTH, HEIGHT])
            .unwrap();
        surface.push_shared(shared, id).unwrap();
        renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        comp.render(&mut Frame {
            device: &gpu.device,
            queue: &gpu.queue,
            encoder: &mut encoder,
            target: &target.view,
            format: OFFSCREEN_FORMAT,
            size: (WIDTH, HEIGHT),
            dt: 0.0,
            update_ms: 0.0,
            rt: &mut rt,
            ui: &mut renderer,
        });
        target.copy(&mut encoder);
        renderer.submit(&gpu.queue, encoder);
        let rgba = target.read(&gpu.device);
        let sample_g = |y: u32| -> u8 { rgba[((y * WIDTH + sample_x) * 4 + 1) as usize] };
        let body_g = sample_g(body_y);
        assert!(
            body_g.abs_diff(expected) <= 2,
            "bg #{bg_val:02X}: expected macOS Dock tint ~#{expected:02X}, got #{body_g:02X}"
        );
        // Verify no dark grey inner border ring near the top bevel shoulder.
        let shoulder_g = sample_g(top + 4);
        assert!(
            shoulder_g + 4 >= body_g,
            "bg #{bg_val:02X}: unexpected dark grey border at top bezel: shoulder={shoulder_g}, body={body_g}"
        );
    }
}

/// Generates a realistic bright white webpage/document window with crisp dark typography bars,
/// a blue header strip, and colorful UI buttons so bezel refraction over white pages is testable.
fn white_webpage_background(device: &ID3D11Device, width: u32, height: u32) -> ID3D11Texture2D {
    let mut bgra = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let (mut r, mut g, mut b) = (252u8, 252u8, 254u8);
            if y < 56 {
                // Crisp blue-tinted top browser toolbar + dark URL pill
                (r, g, b) = (232, 240, 254);
                if (16..42).contains(&y) && (32..width.saturating_sub(28)).contains(&x) {
                    (r, g, b) = (45, 110, 235);
                }
            } else if (84..128).contains(&y) && (26..width.saturating_sub(36)).contains(&x) {
                // Vivid coral/pink hero banner block
                (r, g, b) = (235, 76, 128);
            } else if (152..172).contains(&y) && (26..width.saturating_sub(60)).contains(&x) {
                // Dark bold heading
                (r, g, b) = (28, 32, 42);
            } else if y >= 186 && (y % 26) < 8 && (26..width.saturating_sub(32)).contains(&x) {
                // Dark paragraph lines with occasional blue links
                if ((x / 52) + (y / 26)) % 4 == 1 {
                    (r, g, b) = (22, 118, 245);
                } else {
                    (r, g, b) = (52, 58, 70);
                }
            }
            if (240..286).contains(&y) && (width / 2..width.saturating_sub(24)).contains(&x) {
                // Emerald/teal UI card on the white page
                (r, g, b) = (28, 186, 148);
            }
            let i = ((y * width + x) * 4) as usize;
            bgra[i] = b;
            bgra[i + 1] = g;
            bgra[i + 2] = r;
            bgra[i + 3] = 255;
        }
    }
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let init = D3D11_SUBRESOURCE_DATA {
        pSysMem: bgra.as_ptr().cast(),
        SysMemPitch: width * 4,
        SysMemSlicePitch: 0,
    };
    let mut tex = None;
    unsafe { device.CreateTexture2D(&desc, Some(&init), Some(&mut tex)) }.unwrap();
    tex.unwrap()
}

/// Generates a vibrant Blue -> Teal/Green -> Rose-Pink gradient desktop with crisp horizontal
/// glass-refraction accent bars so real 3D Snell bezel bending is clearly visible in visual tests.
fn gradient_refraction_background(device: &ID3D11Device, width: u32, height: u32) -> ID3D11Texture2D {
    let mut bgra = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        let fy = y as f32 / (height.saturating_sub(1).max(1)) as f32;
        for x in 0..width {
            let fx = x as f32 / (width.saturating_sub(1).max(1)) as f32;
            let t = (fx * 0.42 + fy * 0.58).clamp(0.0, 1.0);
            let (mut r, mut g, mut b) = if t < 0.38 {
                let u = t / 0.38;
                (
                    36.0 * (1.0 - u) + 34.0 * u,
                    132.0 * (1.0 - u) + 214.0 * u,
                    255.0 * (1.0 - u) + 182.0 * u,
                )
            } else if t < 0.70 {
                let u = (t - 0.38) / 0.32;
                (
                    34.0 * (1.0 - u) + 168.0 * u,
                    214.0 * (1.0 - u) + 216.0 * u,
                    182.0 * (1.0 - u) + 174.0 * u,
                )
            } else {
                let u = (t - 0.70) / 0.30;
                (
                    168.0 * (1.0 - u) + 255.0 * u,
                    216.0 * (1.0 - u) + 102.0 * u,
                    174.0 * (1.0 - u) + 188.0 * u,
                )
            };
            // Radial pink bloom in bottom-left for lush macOS wallpaper depth
            let dx = fx - 0.18;
            let dy = fy - 0.85;
            let bloom = (1.0 - (dx * dx + dy * dy).sqrt() / 0.65).clamp(0.0, 1.0);
            r = r * (1.0 - bloom * 0.55) + 255.0 * (bloom * 0.55);
            g = g * (1.0 - bloom * 0.55) + 92.0 * (bloom * 0.55);
            b = b * (1.0 - bloom * 0.55) + 178.0 * (bloom * 0.55);

            // Crisp bright/dark geometric bands across the desktop so Snell lens refraction along
            // curved card rims visibly bends real structure behind the glass.
            if (y % 72) < 8 {
                r = (r + 58.0).min(255.0);
                g = (g + 58.0).min(255.0);
                b = (b + 58.0).min(255.0);
            } else if ((x + y / 2) % 96) < 6 {
                r *= 0.45;
                g *= 0.45;
                b *= 0.45;
            }

            let i = ((y * width + x) * 4) as usize;
            bgra[i] = b.round().clamp(0.0, 255.0) as u8;
            bgra[i + 1] = g.round().clamp(0.0, 255.0) as u8;
            bgra[i + 2] = r.round().clamp(0.0, 255.0) as u8;
            bgra[i + 3] = 255;
        }
    }
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let init = D3D11_SUBRESOURCE_DATA {
        pSysMem: bgra.as_ptr().cast(),
        SysMemPitch: width * 4,
        SysMemSlicePitch: 0,
    };
    let mut tex = None;
    unsafe { device.CreateTexture2D(&desc, Some(&init), Some(&mut tex)) }.unwrap();
    tex.unwrap()
}
