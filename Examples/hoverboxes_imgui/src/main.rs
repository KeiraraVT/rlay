//! Standalone windowed Dear ImGui demo for `rlay`'s `renderer_imgui` feature â€” adapted from the
//! raylib hoverboxes template (`Examples/hoverboxes_raylib/src/main.rs`, the user-approved design):
//! a 720x620 undecorated window with a fully custom chrome (no OS title bar â€” the title bar,
//! minimize/close buttons, and drag behavior are all drawn and handled through the clay UI itself).
//!
//! Layout spec: 56px custom draggable title bar with hover-highlighting "BtnMinimize"/"BtnClose"
//! buttons; a 40px custom status bar reporting the hovered box index and fps; between them, three
//! muted backdrop slabs sit behind a floating semi-transparent glass panel (so the translucency
//! visibly reads) holding a 4x3 grid of 12 distinctly-colored rounded boxes. Each box idles at
//! 28x28 and grows to 56x56 when hovered, centered inside a fixed 56x56 cell with 72px gaps, so
//! growth never nudges neighbors.
//!
//! Opens a real winit window (via `glium`'s `SimpleWindowBuilder`, which bundles a compatible
//! winit backend for `imgui-winit-support`/`imgui-glium-renderer` 0.12), drives one
//! [`rlay::rlay_clay_port::ClayContext`] layout pass per frame, and draws the resulting render
//! commands onto imgui's background draw list via [`rlay::renderers::imgui::ImguiClayRenderer`].
//!
//! Set `RLAY_DEMO_AUTO=1` to run non-interactively: the mouse position is overridden with a
//! scripted sweep across the 12 box centers, one line is printed per box as it's hovered, and the
//! process exits on its own after ~8 seconds (useful for CI / automated smoke runs, since no real
//! human is there to click the window closed).

use rlay::renderers::ClayRenderer;
use rlay::renderers::imgui::{ImguiClayRenderer, measure_text_imgui};
use rlay::rlay_clay_port::*;

use std::time::Instant;

use glium::Surface;
use imgui::{Context, FontConfig, FontSource};
use imgui_glium_renderer::Renderer;
use imgui_winit_support::winit::dpi::LogicalSize;
use imgui_winit_support::winit::event::{ElementState, Event, MouseButton, WindowEvent};
use imgui_winit_support::winit::event_loop::EventLoop;
use imgui_winit_support::winit::window::WindowBuilder;
use imgui_winit_support::{HiDpiMode, WinitPlatform};

/// Window size in physical pixels (matches the raylib template: 720x620 undecorated).
const WINDOW_W: u32 = 720;
const WINDOW_H: u32 = 620;
const TITLE_H: f32 = 56.0;
const STATUS_H: f32 = 40.0;

/// Number of hover boxes in the 4x3 grid.
const BOX_COUNT: usize = 12;
/// Grid layout: 4 columns x 3 rows.
const GRID_COLS: usize = 4;
const GRID_ROWS: usize = 3;

/// Idle / hovered side length (pixels) of each colored box; the cell each box lives in is fixed
/// at `CELL_SIZE` regardless of hover state, so growth never moves neighbors.
const IDLE_SIZE: f32 = 28.0;
const HOVER_SIZE: f32 = 56.0;
const CELL_SIZE: f32 = 56.0;
const CELL_GAP: u16 = 72;

/// Total auto-mode run time before the process exits on its own.
const AUTO_DURATION_SECS: f32 = 8.0;

/// 12 visually distinct colors, one per grid cell (the raylib template's `Color::rgba(, 255.0)` shorthand
/// converted to explicit `Color::rgba(..., 255.0)` per this port's "explicit alpha everywhere"
/// convention).
const BOX_COLORS: [Color; BOX_COUNT] = [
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

/// Builds this frame's clay layout tree: dark root, top-to-bottom title bar / body / status bar --
/// mirrors the raylib template's tree 1:1 (see its module docs for the full layout spec).
fn build_layout<'frame>(
    frame: &mut LayoutFrame<'frame, 'frame>,
    hovered: Option<usize>,
    over_min: bool,
    over_close: bool,
    status_text: &'frame str,
) {
    frame.with(
        ElementDeclaration::new()
            .layout(LayoutConfig {
                sizing: Sizing::new(SizingAxis::grow(), SizingAxis::grow()),
                layout_direction: LayoutDirection::TopToBottom,
                ..Default::default()
            })
            .background_color(Color::rgba(16.0, 16.0, 20.0, 255.0)),
        |frame| {
            // ---- Custom title bar: draggable, with min/close buttons ----
            frame.with(
                ElementDeclaration::new()
                    .layout(LayoutConfig {
                        sizing: Sizing::new(SizingAxis::grow(), SizingAxis::fixed(TITLE_H)),
                        padding: Padding::hv(16, 0),
                        child_gap: 12,
                        layout_direction: LayoutDirection::LeftToRight,
                        child_alignment: ChildAlignment { x: LayoutAlignmentX::Left, y: LayoutAlignmentY::Center },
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
                        "imgui renderer",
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
                                child_alignment: ChildAlignment { x: LayoutAlignmentX::Center, y: LayoutAlignmentY::Center },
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
                                child_alignment: ChildAlignment { x: LayoutAlignmentX::Center, y: LayoutAlignmentY::Center },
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

            // ---- Body: backdrop shapes in normal flow; the translucent grid panel FLOATS
            // centered above them so its alpha visibly blends over content. ----
            frame.with_id(
                id("Body"),
                ElementDeclaration::new().layout(LayoutConfig {
                    sizing: Sizing::new(SizingAxis::grow(), SizingAxis::grow()),
                    child_gap: 24,
                    child_alignment: ChildAlignment { x: LayoutAlignmentX::Center, y: LayoutAlignmentY::Center },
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
                                child_alignment: ChildAlignment { x: LayoutAlignmentX::Center, y: LayoutAlignmentY::Center },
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
                            for row in 0..GRID_ROWS {
                                frame.with(
                                    ElementDeclaration::new().layout(LayoutConfig {
                                        child_gap: CELL_GAP,
                                        layout_direction: LayoutDirection::LeftToRight,
                                        child_alignment: ChildAlignment { x: LayoutAlignmentX::Center, y: LayoutAlignmentY::Center },
                                        ..Default::default()
                                    }),
                                    |frame| {
                                        for col in 0..GRID_COLS {
                                            let i = row * GRID_COLS + col;
                                            let size = if hovered == Some(i) { HOVER_SIZE } else { IDLE_SIZE };
                                            // Fixed 56x56 cell, centered child -- guarantees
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

            // ---- Custom status bar ----
            frame.with(
                ElementDeclaration::new()
                    .layout(LayoutConfig {
                        sizing: Sizing::new(SizingAxis::grow(), SizingAxis::fixed(STATUS_H)),
                        padding: Padding::hv(16, 0),
                        child_gap: 12,
                        layout_direction: LayoutDirection::LeftToRight,
                        child_alignment: ChildAlignment { x: LayoutAlignmentX::Left, y: LayoutAlignmentY::Center },
                    })
                    .background_color(Color::rgba(24.0, 26.0, 32.0, 255.0)),
                |frame| {
                    frame.text(
                        status_text,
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
}

fn main() {
    let auto_mode = std::env::var("RLAY_DEMO_AUTO").as_deref() == Ok("1");

    // ---------------------------------------------------------------------------------------
    // 1. Winit + glium window/GL context setup: 720x620, undecorated -- the title bar,
    //    minimize/close buttons, and status bar are all drawn and handled by the clay layout
    //    above, not the OS window chrome.
    // ---------------------------------------------------------------------------------------
    let event_loop = EventLoop::new().expect("failed to create winit event loop");
    let window_builder = WindowBuilder::new()
        .with_title("rlay hoverboxes")
        .with_inner_size(LogicalSize::new(WINDOW_W as f64, WINDOW_H as f64))
        .with_decorations(false);
    let (window, display) = glium::backend::glutin::SimpleWindowBuilder::new()
        .set_window_builder(window_builder)
        .build(&event_loop);

    // ---------------------------------------------------------------------------------------
    // 2. Imgui context + winit platform glue + font atlas.
    // ---------------------------------------------------------------------------------------
    let mut imgui_ctx = Context::create();
    imgui_ctx.set_ini_filename(None::<std::path::PathBuf>);

    let mut platform = WinitPlatform::init(&mut imgui_ctx);
    platform.attach_window(imgui_ctx.io_mut(), &window, HiDpiMode::Default);

    let hidpi_factor = platform.hidpi_factor();
    let font_size = (48.0 * hidpi_factor) as f32;

    // Crisp text: load a native system font at high resolution (TextElementConfig::font_size
    // stays small -- 15..24px -- so a ~48px atlas keeps glyphs crisp). Tries per-OS font paths so
    // the example runs on Windows/macOS/Linux; falls back to imgui's built-in font if none found.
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
    let font_bytes = FONT_CANDIDATES.iter().find_map(|path| std::fs::read(path).ok());
    match &font_bytes {
        // `imgui::FontAtlas::add_font` copies `data` into its own atlas-owned buffer immediately
        // (see imgui-rs's `add_font_internal`), so `font_bytes` need not outlive this call.
        Some(bytes) => {
            imgui_ctx.fonts().add_font(&[FontSource::TtfData {
                data: bytes,
                size_pixels: font_size,
                config: Some(FontConfig { size_pixels: font_size, ..FontConfig::default() }),
            }]);
        }
        None => {
            imgui_ctx.fonts().add_font(&[FontSource::DefaultFontData {
                config: Some(FontConfig { size_pixels: font_size, ..FontConfig::default() }),
            }]);
        }
    }
    imgui_ctx.io_mut().font_global_scale = (1.0 / hidpi_factor) as f32;

    // SAFETY(usize contract): handed to `measure_text_imgui`/`ImguiClayRenderer::with_font_atlas`
    // below. `imgui_ctx` is never moved after this point and no fonts are added/removed for the
    // rest of `main`, so the atlas stays alive and unmoved for as long as both are used -- see
    // their doc comments (`Dev/rlay/src/renderers/imgui.rs`) for the full contract.
    let font_atlas_ptr = imgui_ctx.fonts() as *const imgui::FontAtlas as usize;

    let mut imgui_renderer =
        Renderer::init(&mut imgui_ctx, &display).expect("failed to initialize imgui glium renderer");

    // ---------------------------------------------------------------------------------------
    // 3. rlay setup.
    // ---------------------------------------------------------------------------------------
    let mut clay_ctx =
        ClayContext::initialize(Dimensions::new(WINDOW_W as f32, WINDOW_H as f32), ErrorHandler::default());
    clay_ctx.set_measure_text_function(measure_text_imgui, font_atlas_ptr);

    // ---------------------------------------------------------------------------------------
    // 4. Auto-mode state: a scripted sweep across the 12 box centers, computed once the first
    //    frame's layout has actually placed them.
    // ---------------------------------------------------------------------------------------
    let mut auto_centers: Option<Vec<Vector2>> = None;
    let mut auto_last_index: Option<usize> = None;
    let start_time = Instant::now();
    let mut last_frame = Instant::now();
    // Previous frame's per-phase costs, displayed in the status bar.
    let mut profile_layout_us = 0.0f32;
    let mut profile_render_us = 0.0f32;

    // ---------------------------------------------------------------------------------------
    // 5. Custom-chrome interaction state: `over_min`/`over_close` are refreshed once per redraw
    //    (hit-tested against *last* frame's layout, same convention as the raylib template) and
    //    consulted by the raw MouseInput event below to drive drag/minimize/close.
    // ---------------------------------------------------------------------------------------
    let mut over_min = false;
    let mut over_close = false;
    let mut last_cursor_y = 0.0f64;
    let mut should_exit = false;

    event_loop
        .run(move |event, window_target| {
            match &event {
                Event::NewEvents(_) => {
                    let now = Instant::now();
                    imgui_ctx.io_mut().update_delta_time(now - last_frame);
                    last_frame = now;
                }

                Event::AboutToWait => {
                    platform
                        .prepare_frame(imgui_ctx.io_mut(), &window)
                        .expect("failed to prepare imgui frame");
                    window.request_redraw();

                    if should_exit || (auto_mode && start_time.elapsed().as_secs_f32() >= AUTO_DURATION_SECS) {
                        window_target.exit();
                    }
                }

                Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                    window_target.exit();
                }

                Event::WindowEvent { event: WindowEvent::Resized(new_size), .. } => {
                    if new_size.width > 0 && new_size.height > 0 {
                        display.resize((new_size.width, new_size.height));
                    }
                }

                Event::WindowEvent { event: WindowEvent::CursorMoved { position, .. }, .. } => {
                    last_cursor_y = position.y;
                }

                // Custom title-bar dragging + buttons: press in the top `TITLE_H` px (except over
                // the buttons) drags the OS window; release over BtnClose/BtnMinimize closes/
                // minimizes. Only meaningful when a real human drives the mouse -- auto mode
                // scripts clay's pointer state directly and never generates real OS mouse events.
                Event::WindowEvent {
                    event: WindowEvent::MouseInput { state, button: MouseButton::Left, .. },
                    ..
                } if !auto_mode => match state {
                    ElementState::Pressed => {
                        if last_cursor_y < TITLE_H as f64 && !over_min && !over_close {
                            let _ = window.drag_window();
                        }
                    }
                    ElementState::Released => {
                        if over_close {
                            should_exit = true;
                        } else if over_min {
                            window.set_minimized(true);
                        }
                    }
                },

                Event::WindowEvent { event: WindowEvent::RedrawRequested, .. } => {
                    // -----------------------------------------------------------------------
                    // Feed rlay from imgui's io (per rlay's imgui renderer wiring convention).
                    // -----------------------------------------------------------------------
                    let display_size = imgui_ctx.io().display_size;
                    let mut mouse_pos = imgui_ctx.io().mouse_pos;
                    let mouse_down0 = imgui_ctx.io().mouse_down[0];
                    let wheel = imgui_ctx.io().mouse_wheel;
                    let dt = imgui_ctx.io().delta_time.max(1.0 / 1000.0);

                    let elapsed = start_time.elapsed().as_secs_f32();
                    if auto_mode {
                        if let Some(centers) = &auto_centers {
                            let slot = AUTO_DURATION_SECS / BOX_COUNT as f32;
                            let idx = ((elapsed / slot) as usize).min(BOX_COUNT - 1);
                            mouse_pos = [centers[idx].x, centers[idx].y];
                        }
                    }

                    clay_ctx.set_layout_dimensions(Dimensions::new(display_size[0], display_size[1]));
                    // +0.5 samples the cursor at its pixel center, matching pixel-center rasterization
                    // (prevents 1px hover asymmetry on elements with fractional coordinates).
                    clay_ctx.set_pointer_state(Vector2::new(mouse_pos[0] + 0.5, mouse_pos[1] + 0.5), mouse_down0);
                    clay_ctx.update_scroll_containers(false, Vector2::new(0.0, wheel * 30.0), dt);

                    // Hover check pre-layout: reflects this frame's pointer position against last
                    // frame's placed element boxes (`set_pointer_state` above just ran the hit-test
                    // walk over the *previous* frame's layout tree).
                    let hovered = (0..BOX_COUNT).find(|i| clay_ctx.pointer_over(idi("HoverBox", *i as u32)));
                    over_min = clay_ctx.pointer_over(id("BtnMinimize"));
                    over_close = clay_ctx.pointer_over(id("BtnClose"));

                    let status_text = format!(
                        "Hovered box: {}    |    {:.0} fps    |    rlay layout {:.0}us    |    render {:.0}us",
                        hovered.map(|i| i.to_string()).unwrap_or_else(|| "none".to_string()),
                        imgui_ctx.io().framerate,
                        profile_layout_us,
                        profile_render_us,
                    );

                    let ui = imgui_ctx.new_frame();

                    // Per-phase profiling: rlay layout cost vs everything-render cost, shown in the
                    // status bar (one frame behind) to attribute any frame drops correctly.
                    let t_layout = Instant::now();
                    let commands =
                        clay_ctx.layout(dt, |frame| build_layout(frame, hovered, over_min, over_close, &status_text));
                    profile_layout_us = t_layout.elapsed().as_secs_f32() * 1e6;

                    let t_render = Instant::now();
                    // SAFETY: font_atlas_ptr contract upheld above.
                    let mut clay_renderer = unsafe { ImguiClayRenderer::with_font_atlas(ui, font_atlas_ptr) };
                    clay_renderer.render(commands).expect("ImguiClayRenderer::render is infallible");
                    profile_render_us = t_render.elapsed().as_secs_f32() * 1e6;

                    // `commands`'s (and thus `clay_ctx`'s mutable) borrow ends at the line above;
                    // `get_element_data` (an immutable borrow) is only valid from here on.
                    if auto_mode && auto_centers.is_none() {
                        let centers: Vec<Vector2> = (0..BOX_COUNT)
                            .map(|i| {
                                let data = clay_ctx.get_element_data(idi("HoverBox", i as u32));
                                Vector2::new(
                                    data.bounding_box.x + data.bounding_box.width / 2.0,
                                    data.bounding_box.y + data.bounding_box.height / 2.0,
                                )
                            })
                            .collect();
                        auto_centers = Some(centers);
                    }
                    if auto_mode && hovered != auto_last_index {
                        if let Some(i) = hovered {
                            let data = clay_ctx.get_element_data(idi("HoverBox", i as u32));
                            println!(
                                "[auto] box {i}: idle {IDLE_SIZE}x{IDLE_SIZE} -> hovered {:.0}x{:.0} at pos=({:.1},{:.1})",
                                data.bounding_box.width,
                                data.bounding_box.height,
                                data.bounding_box.x,
                                data.bounding_box.y,
                            );
                        }
                        auto_last_index = hovered;
                    }

                    platform.prepare_render(ui, &window);
                    let t_present = Instant::now();
                    let draw_data = imgui_ctx.render();

                    let mut target = display.draw();
                    target.clear_color_srgb(0.06, 0.06, 0.08, 1.0);
                    imgui_renderer.render(&mut target, draw_data).expect("imgui rendering failed");
                    target.finish().expect("failed to swap buffers");
                    // Fold GPU submit/present into the render bucket (draw-list build + GL render).
                    profile_render_us += t_present.elapsed().as_secs_f32() * 1e6;
                }

                _ => {}
            }

            platform.handle_event(imgui_ctx.io_mut(), &window, &event);
        })
        .expect("event loop exited with an error");
}
