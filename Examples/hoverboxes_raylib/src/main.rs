//! Standalone raylib demo for the `rlay` crate: a 4x3 grid of hover-reactive boxes inside a
//! fully custom-chrome window (no OS title bar â€” the title bar, minimize/close buttons and
//! drag behavior are all drawn and handled through the clay UI itself).
//!
//! Layout spec: 1200x1200 undecorated window; 1200x200 custom draggable title bar; 1200x200
//! custom status bar; the 800px middle holds a semi-transparent floating panel (over decorative
//! backdrop shapes, so the translucency visibly reads) containing the 4x3 grid. Each box idles
//! at 28x28 and grows to 56x56 when hovered, centered inside a fixed 56x56 cell with 72px gaps,
//! so growth never nudges neighbors.
//!
//! Set `RLAY_DEMO_AUTO=1` for a scripted, self-closing sweep across all 12 boxes (smoke tests /
//! screenshots); otherwise fully interactive: drag the title bar to move the window, custom
//! minimize/close buttons, ESC to quit, F12 toggles clay's debug view.

use std::env;
use std::time::Instant;

use raylib::color::Color as RlColor;
use raylib::prelude::*;
use rlay::renderers::raylib::{measure_text_raylib, RaylibClayRenderer};
use rlay::renderers::ClayRenderer;
use rlay::rlay_clay_port::{
    id, idi, ChildAlignment, ClayContext, Color, CornerRadius, Dimensions, ElementDeclaration,
    ErrorHandler, FloatingAttachPointType, FloatingAttachPoints, FloatingAttachToElement,
    FloatingElementConfig, LayoutAlignmentX, LayoutAlignmentY, LayoutConfig, LayoutDirection,
    Padding, Sizing, SizingAxis, TextAlignment, TextElementConfig, Vector2,
};

/// 12 visually distinct colors, one per grid cell.
const BOX_COLORS: [Color; 12] = [
    Color::rgba(230.0, 80.0, 80.0, 255.0),
    Color::rgba(230.0, 150.0, 60.0, 255.0),
    Color::rgba(230.0, 210.0, 60.0, 255.0),
    Color::rgba(150.0, 220.0, 70.0, 255.0),
    Color::rgba(70.0, 210.0, 110.0, 255.0),
    Color::rgba(60.0, 210.0, 190.0, 255.0),
    Color::rgba(60.0, 160.0, 230.0, 255.0),
    Color::rgba(90.0, 110.0, 230.0, 255.0),
    Color::rgba(150.0, 80.0, 230.0, 255.0),
    Color::rgba(210.0, 70.0, 210.0, 255.0),
    Color::rgba(230.0, 70.0, 150.0, 255.0),
    Color::rgba(210.0, 210.0, 210.0, 255.0),
];

const WINDOW_W: i32 = 720;
const WINDOW_H: i32 = 620;
const TITLE_H: f32 = 56.0;
const STATUS_H: f32 = 40.0;

const IDLE_SIZE: f32 = 28.0;
const HOVER_SIZE: f32 = 56.0;
const CELL_SIZE: f32 = 56.0;
const CELL_GAP: u16 = 72;

fn main() {
    let auto = env::var("RLAY_DEMO_AUTO").map(|v| v == "1").unwrap_or(false);

    let (mut rl, thread) = raylib::init()
        .size(WINDOW_W, WINDOW_H)
        .title("rlay hoverboxes")
        .undecorated()
        .build();
    rl.set_target_fps(if auto { 60 } else { 0 }); // uncapped when interactive: show off the fps

    // Crisp text: load a native system font at high resolution (the renderer scales per
    // TextElementConfig). Tries per-OS font paths so the example runs on Windows/macOS/Linux;
    // falls back to raylib's built-in font if none are found.
    const FONT_CANDIDATES: &[&str] = &[
        #[cfg(target_os = "windows")]
        r"C:\Windows\Fonts\segoeui.ttf",
        #[cfg(target_os = "macos")]
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        #[cfg(target_os = "macos")]
        "/System/Library/Fonts/Helvetica.ttc",
        #[cfg(target_os = "linux")]
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        #[cfg(target_os = "linux")]
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        #[cfg(target_os = "linux")]
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
    ];
    let system_font: WeakFont = FONT_CANDIDATES
        .iter()
        .find_map(|path| rl.load_font_ex(&thread, path, 96, None).ok())
        .map(|font| unsafe { font.make_weak() })
        .unwrap_or_else(|| rl.get_font_default());
    let font_table: Vec<WeakFont> = vec![system_font];
    let texture_table: Vec<Texture2D> = Vec::new();

    let mut ctx = ClayContext::initialize(
        Dimensions::new(WINDOW_W as f32, WINDOW_H as f32),
        ErrorHandler::default(),
    );
    // `font_table` must outlive every measure call; it lives for the whole loop below.
    ctx.set_measure_text_function(measure_text_raylib, &font_table as *const Vec<WeakFont> as usize);

    // ---- custom-chrome drag state ----
    // Dragging is anchored in SCREEN space: window-relative mouse coords lag one frame behind
    // `set_window_position`, and at uncapped fps that stale delta re-applies as a feedback loop
    // that flings the window across the screen. The OS cursor position has no such dependency.
    #[cfg(target_os = "windows")]
    fn cursor_screen_pos() -> (f32, f32) {
        #[repr(C)]
        struct Point {
            x: i32,
            y: i32,
        }
        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetCursorPos(p: *mut Point) -> i32;
        }
        let mut p = Point { x: 0, y: 0 };
        // SAFETY: Point matches Win32 POINT's layout; GetCursorPos only writes through the pointer.
        unsafe {
            GetCursorPos(&mut p);
        }
        (p.x as f32, p.y as f32)
    }
    #[cfg(not(target_os = "windows"))]
    fn cursor_screen_pos() -> (f32, f32) {
        (f32::NAN, f32::NAN) // non-Windows: fall back to relative drag below
    }
    let mut dragging = false;
    let mut grab_offset = (0.0f32, 0.0f32);
    let mut grab = raylib::math::Vector2::new(0.0, 0.0);

    // ---- auto-mode sweep state ----
    let mut idle_sizes: [(f32, f32); 12] = [(0.0, 0.0); 12];
    let mut centers: [(f32, f32); 12] = [(0.0, 0.0); 12];
    let mut settle_frames = 0u32;
    let mut phase = 0usize; // 0 = idle settle; 1..=12 = sweeping box (phase - 1)
    let mut box_timer = 0f32;
    let mut total_elapsed = 0f32;
    let mut printed = [false; 12];
    let mut shot3_done = false;
    let mut shot10_done = false;
    const HOLD_TIME: f32 = 0.4;

    let mut should_close = false;

    // ---- per-phase profiling (proves whether frame cost lives in rlay's layout or in GPU
    // rendering): rolling 120-frame window of each phase's wall time in microseconds ----
    let mut layout_us_hist = [0.0f32; 120];
    let mut render_us_hist = [0.0f32; 120];
    let mut hist_i = 0usize;
    let mut hist_filled = 1usize;

    while !rl.window_should_close() && !should_close {
        let dt = rl.get_frame_time();
        total_elapsed += dt;

        ctx.set_layout_dimensions(Dimensions::new(
            rl.get_screen_width() as f32,
            rl.get_screen_height() as f32,
        ));

        let (pointer_x, pointer_y, pointer_down) = if auto {
            if phase == 0 {
                (-1000.0, -1000.0, false)
            } else {
                let idx = phase - 1;
                (centers[idx].0, centers[idx].1, false)
            }
        } else {
            let m = rl.get_mouse_position();
            // +0.5 samples the cursor at its pixel center, matching how the GPU rasterizes
            // fractional bounding boxes (prevents 1px hover asymmetry on centered elements).
            (m.x + 0.5, m.y + 0.5, rl.is_mouse_button_down(MouseButton::MOUSE_BUTTON_LEFT))
        };
        ctx.set_pointer_state(Vector2::new(pointer_x, pointer_y), pointer_down);

        // Hit-testing reflects *last* frame's layout â€” read before `layout()` rebuilds the tree.
        let hovered = (0..12usize).find(|i| ctx.pointer_over(idi("HoverBox", *i as u32)));
        let over_min = ctx.pointer_over(id("BtnMinimize"));
        let over_close = ctx.pointer_over(id("BtnClose"));

        // Custom title-bar buttons: act on click release.
        if !auto && rl.is_mouse_button_released(MouseButton::MOUSE_BUTTON_LEFT) {
            if over_close {
                should_close = true;
            } else if over_min {
                rl.minimize_window();
            }
        }

        // Custom title-bar dragging: press anywhere in the top 200px (except the buttons),
        // then move the window by the mouse delta while held.
        if !auto {
            let m = rl.get_mouse_position();
            if rl.is_mouse_button_pressed(MouseButton::MOUSE_BUTTON_LEFT)
                && m.y < TITLE_H
                && !over_min
                && !over_close
            {
                dragging = true;
                grab = m;
                let (sx, sy) = cursor_screen_pos();
                let pos = rl.get_window_position();
                grab_offset = (sx - pos.x, sy - pos.y);
            }
            if !rl.is_mouse_button_down(MouseButton::MOUSE_BUTTON_LEFT) {
                dragging = false;
            }
            if dragging {
                let (sx, sy) = cursor_screen_pos();
                if sx.is_nan() {
                    // Non-Windows fallback: window-relative delta (may jitter at high fps).
                    let pos = rl.get_window_position();
                    let dx = m.x - grab.x;
                    let dy = m.y - grab.y;
                    if dx != 0.0 || dy != 0.0 {
                        rl.set_window_position((pos.x + dx) as i32, (pos.y + dy) as i32);
                    }
                } else {
                    // Screen-space anchor: window follows the OS cursor exactly, no feedback loop.
                    rl.set_window_position((sx - grab_offset.0) as i32, (sy - grab_offset.1) as i32);
                }
            }
        }

        let wheel = if auto { 0.0 } else { rl.get_mouse_wheel_move() };
        ctx.update_scroll_containers(true, Vector2::new(0.0, wheel * 30.0), dt);

        if !auto && rl.is_key_pressed(KeyboardKey::KEY_F12) {
            let enabled = ctx.is_debug_mode_enabled();
            ctx.set_debug_mode_enabled(!enabled);
        }

        // Rolling stats from the PREVIOUS frames (this frame's numbers land in the buffers below).
        let n = hist_filled.min(120);
        let (mut lay_avg, mut lay_max, mut ren_avg, mut ren_max) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for k in 0..n {
            lay_avg += layout_us_hist[k];
            ren_avg += render_us_hist[k];
            lay_max = lay_max.max(layout_us_hist[k]);
            ren_max = ren_max.max(render_us_hist[k]);
        }
        lay_avg /= n as f32;
        ren_avg /= n as f32;

        let status_text = format!(
            "Hovered: {}  |  {} fps  |  rlay layout {:.0}us (max {:.0})  |  render {:.0}us (max {:.0})",
            hovered.map(|i| i.to_string()).unwrap_or_else(|| "none".to_string()),
            rl.get_fps(),
            lay_avg,
            lay_max,
            ren_avg,
            ren_max,
        );

        let t_layout = Instant::now();
        let commands = ctx.layout(dt, |frame| {
            // Root: full-window dark background, top-to-bottom: title bar / body / status bar.
            frame.with(
                ElementDeclaration::new()
                    .layout(LayoutConfig {
                        sizing: Sizing::new(SizingAxis::grow(), SizingAxis::grow()),
                        layout_direction: LayoutDirection::TopToBottom,
                        ..Default::default()
                    })
                    .background_color(Color::rgba(16.0, 16.0, 20.0, 255.0)),
                |frame| {
                    // ---- Custom title bar: 1200x200, draggable, with min/close buttons ----
                    frame.with(
                        ElementDeclaration::new()
                            .layout(LayoutConfig {
                                sizing: Sizing::new(SizingAxis::grow(), SizingAxis::fixed(TITLE_H)),
                                padding: Padding::hv(16, 0),
                                child_gap: 12,
                                layout_direction: LayoutDirection::LeftToRight,
                                child_alignment: ChildAlignment {
                                    x: LayoutAlignmentX::Left,
                                    y: LayoutAlignmentY::Center,
                                },
                            })
                            .background_color(Color::rgba(30.0, 32.0, 40.0, 255.0)),
                        |frame| {
                            frame.text(
                                "rlay hoverboxes",
                                TextElementConfig {
                                    font_size: 24,
                                    text_color: Color::rgba(240.0, 240.0, 245.0, 255.0),
                                    text_alignment: TextAlignment::Left,
                                    ..Default::default()
                                },
                            );
                            frame.text(
                                "raylib renderer",
                                TextElementConfig {
                                    font_size: 15,
                                    text_color: Color::rgba(130.0, 135.0, 150.0, 255.0),
                                    ..Default::default()
                                },
                            );
                            // Spacer pushes the window buttons to the right edge.
                            frame.with(
                                ElementDeclaration::new().layout(LayoutConfig {
                                    sizing: Sizing::new(SizingAxis::grow(), SizingAxis::fixed(1.0)),
                                    ..Default::default()
                                }),
                                |_| {},
                            );
                            // Minimize button.
                            frame.with_id(
                                id("BtnMinimize"),
                                ElementDeclaration::new()
                                    .layout(LayoutConfig {
                                        sizing: Sizing::new(SizingAxis::fixed(40.0), SizingAxis::fixed(30.0)),
                                        child_alignment: ChildAlignment {
                                            x: LayoutAlignmentX::Center,
                                            y: LayoutAlignmentY::Center,
                                        },
                                        ..Default::default()
                                    })
                                    .background_color(if over_min {
                                        Color::rgba(60.0, 64.0, 78.0, 255.0)
                                    } else {
                                        Color::rgba(42.0, 45.0, 56.0, 255.0)
                                    })
                                    .corner_radius(CornerRadius::all(6.0)),
                                |frame| {
                                    frame.text(
                                        "-",
                                        TextElementConfig {
                                            font_size: 20,
                                            text_color: Color::rgba(220.0, 220.0, 228.0, 255.0),
                                            ..Default::default()
                                        },
                                    );
                                },
                            );
                            // Close button.
                            frame.with_id(
                                id("BtnClose"),
                                ElementDeclaration::new()
                                    .layout(LayoutConfig {
                                        sizing: Sizing::new(SizingAxis::fixed(40.0), SizingAxis::fixed(30.0)),
                                        child_alignment: ChildAlignment {
                                            x: LayoutAlignmentX::Center,
                                            y: LayoutAlignmentY::Center,
                                        },
                                        ..Default::default()
                                    })
                                    .background_color(if over_close {
                                        Color::rgba(214.0, 68.0, 76.0, 255.0)
                                    } else {
                                        Color::rgba(42.0, 45.0, 56.0, 255.0)
                                    })
                                    .corner_radius(CornerRadius::all(6.0)),
                                |frame| {
                                    frame.text(
                                        "x",
                                        TextElementConfig {
                                            font_size: 18,
                                            text_color: Color::rgba(235.0, 235.0, 240.0, 255.0),
                                            ..Default::default()
                                        },
                                    );
                                },
                            );
                        },
                    );

                    // ---- Body (1200x800): backdrop shapes in normal flow; the translucent grid
                    // panel FLOATS centered above them so its alpha visibly blends over content.
                    frame.with_id(
                        id("Body"),
                        ElementDeclaration::new().layout(LayoutConfig {
                            sizing: Sizing::new(SizingAxis::grow(), SizingAxis::grow()),
                            child_gap: 24,
                            child_alignment: ChildAlignment {
                                x: LayoutAlignmentX::Center,
                                y: LayoutAlignmentY::Center,
                            },
                            ..Default::default()
                        }),
                        |frame| {
                            // Decorative backdrop: three big colored rounded slabs the panel overlaps.
                            for (i, (w, h, color)) in [
                                (140.0, 340.0, Color::rgba(110.0, 54.0, 38.0, 255.0)),
                                (170.0, 270.0, Color::rgba(40.0, 88.0, 72.0, 255.0)),
                                (140.0, 380.0, Color::rgba(52.0, 58.0, 110.0, 255.0)),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                frame.with_id(
                                    idi("Backdrop", i as u32),
                                    ElementDeclaration::new()
                                        .layout(LayoutConfig {
                                            sizing: Sizing::new(SizingAxis::fixed(w), SizingAxis::fixed(h)),
                                            ..Default::default()
                                        })
                                        .background_color(color)
                                        .corner_radius(CornerRadius::all(16.0)),
                                    |_| {},
                                );
                            }

                            // Semi-transparent panel with the 4x3 grid, floating centered over the body.
                            frame.with_id(
                                id("GridPanel"),
                                ElementDeclaration::new()
                                    .layout(LayoutConfig {
                                        padding: Padding::all(36),
                                        child_gap: CELL_GAP,
                                        layout_direction: LayoutDirection::TopToBottom,
                                        child_alignment: ChildAlignment {
                                            x: LayoutAlignmentX::Center,
                                            y: LayoutAlignmentY::Center,
                                        },
                                        ..Default::default()
                                    })
                                    .background_color(Color::rgba(16.0, 17.0, 24.0, 150.0))
                                    .corner_radius(CornerRadius::all(14.0))
                                    .floating(FloatingElementConfig {
                                        attach_to: FloatingAttachToElement::Parent,
                                        attach_points: FloatingAttachPoints {
                                            element: FloatingAttachPointType::CenterCenter,
                                            parent: FloatingAttachPointType::CenterCenter,
                                        },
                                        ..Default::default()
                                    }),
                                |frame| {
                                    for row in 0..3usize {
                                        frame.with(
                                            ElementDeclaration::new().layout(LayoutConfig {
                                                child_gap: CELL_GAP,
                                                layout_direction: LayoutDirection::LeftToRight,
                                                child_alignment: ChildAlignment {
                                                    x: LayoutAlignmentX::Center,
                                                    y: LayoutAlignmentY::Center,
                                                },
                                                ..Default::default()
                                            }),
                                            |frame| {
                                                for col in 0..4usize {
                                                    let i = row * 4 + col;
                                                    let size = if hovered == Some(i) { HOVER_SIZE } else { IDLE_SIZE };
                                                    // Fixed 56x56 cell, centered child â€” guarantees
                                                    // neighbors never move when a box expands.
                                                    frame.with(
                                                        ElementDeclaration::new().layout(LayoutConfig {
                                                            sizing: Sizing::new(
                                                                SizingAxis::fixed(CELL_SIZE),
                                                                SizingAxis::fixed(CELL_SIZE),
                                                            ),
                                                            child_alignment: ChildAlignment {
                                                                x: LayoutAlignmentX::Center,
                                                                y: LayoutAlignmentY::Center,
                                                            },
                                                            ..Default::default()
                                                        }),
                                                        |frame| {
                                                            frame.with_id(
                                                                idi("HoverBox", i as u32),
                                                                ElementDeclaration::new()
                                                                    .layout(LayoutConfig {
                                                                        sizing: Sizing::new(
                                                                            SizingAxis::fixed(size),
                                                                            SizingAxis::fixed(size),
                                                                        ),
                                                                        ..Default::default()
                                                                    })
                                                                    .background_color(BOX_COLORS[i])
                                                                    .corner_radius(CornerRadius::all(8.0)),
                                                                |_| {},
                                                            );
                                                        },
                                                    );
                                                }
                                            },
                                        );
                                    }
                                },
                            );
                        },
                    );

                    // ---- Custom status bar: 1200x200 ----
                    frame.with(
                        ElementDeclaration::new()
                            .layout(LayoutConfig {
                                sizing: Sizing::new(SizingAxis::grow(), SizingAxis::fixed(STATUS_H)),
                                padding: Padding::hv(16, 0),
                                child_gap: 12,
                                layout_direction: LayoutDirection::LeftToRight,
                                child_alignment: ChildAlignment {
                                    x: LayoutAlignmentX::Left,
                                    y: LayoutAlignmentY::Center,
                                },
                            })
                            .background_color(Color::rgba(24.0, 26.0, 32.0, 255.0)),
                        |frame| {
                            frame.text(
                                &status_text,
                                TextElementConfig {
                                    font_size: 17,
                                    text_color: Color::rgba(210.0, 212.0, 220.0, 255.0),
                                    text_alignment: TextAlignment::Left,
                                    ..Default::default()
                                },
                            );
                        },
                    );
                },
            );
        });

        let layout_us = t_layout.elapsed().as_secs_f32() * 1e6;

        let t_render = Instant::now();
        {
            let mut d = rl.begin_drawing(&thread);
            d.clear_background(RlColor::new(16, 16, 20, 255));
            let mut renderer = RaylibClayRenderer::new(&mut d, &font_table, &texture_table);
            renderer.render(commands).expect("raylib rendering is infallible");
        }
        let render_us = t_render.elapsed().as_secs_f32() * 1e6;
        layout_us_hist[hist_i] = layout_us;
        render_us_hist[hist_i] = render_us;
        hist_i = (hist_i + 1) % 120;
        hist_filled = (hist_filled + 1).min(120);

        if auto {
            match phase {
                0 => {
                    settle_frames += 1;
                    if settle_frames >= 5 {
                        for i in 0..12usize {
                            let data = ctx.get_element_data(idi("HoverBox", i as u32));
                            idle_sizes[i] = (data.bounding_box.width, data.bounding_box.height);
                            centers[i] = (
                                data.bounding_box.x + data.bounding_box.width / 2.0,
                                data.bounding_box.y + data.bounding_box.height / 2.0,
                            );
                        }
                        rl.take_screenshot(&thread, "idle.png");
                        phase = 1;
                        box_timer = 0.0;
                    }
                }
                _ => {
                    let idx = phase - 1;
                    box_timer += dt;

                    if !printed[idx] {
                        let data = ctx.get_element_data(idi("HoverBox", idx as u32));
                        println!(
                            "box={} pointer=({:.1},{:.1}) hovered={:?} idle_size=({:.1},{:.1}) hovered_size=({:.1},{:.1})",
                            idx,
                            centers[idx].0,
                            centers[idx].1,
                            hovered,
                            idle_sizes[idx].0,
                            idle_sizes[idx].1,
                            data.bounding_box.width,
                            data.bounding_box.height,
                        );
                        if idx == 3 {
                            let n2 = ctx.get_element_data(idi("HoverBox", 2));
                            let n4 = ctx.get_element_data(idi("HoverBox", 4));
                            println!(
                                "  neighbor box=2 bbox=(x={:.1} y={:.1} w={:.1} h={:.1})",
                                n2.bounding_box.x, n2.bounding_box.y, n2.bounding_box.width, n2.bounding_box.height
                            );
                            println!(
                                "  neighbor box=4 bbox=(x={:.1} y={:.1} w={:.1} h={:.1})",
                                n4.bounding_box.x, n4.bounding_box.y, n4.bounding_box.width, n4.bounding_box.height
                            );
                        }
                        printed[idx] = true;
                    }

                    if idx == 3 && box_timer > 0.2 && !shot3_done {
                        rl.take_screenshot(&thread, "hover_box3.png");
                        shot3_done = true;
                    }
                    if idx == 10 && box_timer > 0.2 && !shot10_done {
                        rl.take_screenshot(&thread, "hover_box10.png");
                        shot10_done = true;
                    }

                    if box_timer >= HOLD_TIME {
                        box_timer = 0.0;
                        phase += 1;
                    }
                }
            }

            if phase >= 13 || total_elapsed >= 10.0 {
                break;
            }
        }
    }

    if auto {
        let n = hist_filled.min(120);
        let (mut la, mut lm, mut ra, mut rm) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for k in 0..n {
            la += layout_us_hist[k];
            ra += render_us_hist[k];
            lm = lm.max(layout_us_hist[k]);
            rm = rm.max(render_us_hist[k]);
        }
        println!(
            "profile (last {} frames, hover sweep active): rlay layout avg {:.0}us max {:.0}us | render avg {:.0}us max {:.0}us",
            n,
            la / n as f32,
            lm,
            ra / n as f32,
            rm,
        );
    }
}
