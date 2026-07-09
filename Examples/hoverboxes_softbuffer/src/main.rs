//! Standalone demo for the rlay crate's `renderer_softbuffer` backend: a 720x620 undecorated
//! window with a slim custom-chrome title bar (draggable, with hover-highlighting minimize/close
//! buttons), a 40px status bar, and a body holding muted decorative backdrop slabs behind a
//! FLOATING semi-transparent panel containing a 4x3 grid of colored boxes that expand on hover
//! without ever disturbing their neighbors (each box lives inside a fixed-size invisible cell).
//!
//! This mirrors the user-approved `hoverboxes_raylib` template's layout tree verbatim (same
//! element ids, sizes, and colors) while keeping this crate's winit 0.30 `ApplicationHandler` +
//! softbuffer surface wiring, the embedded-bitmap-font renderer, the BMP screenshot writer, and
//! the `RLAY_DEMO_AUTO` sweep machinery.
//!
//! Set `RLAY_DEMO_AUTO=1` to run a scripted, non-interactive sweep of the pointer across all 12
//! boxes (used for smoke-testing/screenshotting without a human at the mouse); otherwise the demo
//! is fully interactive: drag the title bar to move the window, custom minimize/close buttons,
//! F12 toggles clay's debug view.

use rlay::renderers::ClayRenderer;
use rlay::renderers::softbuffer::{SoftbufferClayRenderer, measure_text_bitmap};
use rlay::rlay_clay_port::*;

use std::fs;
use std::num::NonZeroU32;
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use std::time::Duration;

use winit::event::{ElementState, MouseButton, MouseScrollDelta, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

/// Initial/default window size in physical pixels (matches the raylib template's 720x620).
const DEFAULT_WIDTH: u32 = 720;
const DEFAULT_HEIGHT: u32 = 620;

/// Height (px) of the custom draggable title bar.
const TITLE_H: f32 = 56.0;
/// Height (px) of the custom status bar.
const STATUS_H: f32 = 40.0;

/// Number of colored boxes in the grid (4 columns x 3 rows).
const BOX_COUNT: usize = 12;
const GRID_COLS: usize = 4;
const GRID_ROWS: usize = 3;

/// Fixed invisible-cell size (px) each colored box is centered inside; this is what guarantees a
/// hovered box's expansion never shifts its neighbors.
const CELL_SIZE: f32 = 56.0;
/// Idle (non-hovered) box size (px).
const BOX_IDLE_SIZE: f32 = 28.0;
/// Hovered (expanded, 2x) box size (px).
const BOX_HOVER_SIZE: f32 = 56.0;
/// Gap (px) between cells, both within a row and between rows.
const CELL_GAP: u16 = 72;

/// 12 distinct, visually-separated colors for the grid boxes.
const BOX_COLORS: [Color; BOX_COUNT] = [
    Color::new(230.0, 60.0, 60.0, 255.0),   // red
    Color::new(240.0, 140.0, 40.0, 255.0),  // orange
    Color::new(230.0, 200.0, 40.0, 255.0),  // yellow
    Color::new(150.0, 220.0, 60.0, 255.0),  // lime
    Color::new(60.0, 190.0, 90.0, 255.0),   // green
    Color::new(40.0, 190.0, 170.0, 255.0),  // teal
    Color::new(60.0, 190.0, 230.0, 255.0),  // cyan
    Color::new(70.0, 120.0, 230.0, 255.0),  // blue
    Color::new(110.0, 80.0, 220.0, 255.0),  // indigo
    Color::new(170.0, 70.0, 220.0, 255.0),  // purple
    Color::new(230.0, 80.0, 170.0, 255.0),  // pink
    Color::new(150.0, 100.0, 60.0, 255.0),  // brown
];

/// How long (in simulated seconds) the auto-mode sweep parks the pointer over each box before
/// printing a status line and moving on.
const AUTO_HOLD_SECS: f32 = 0.5;

/// Idle refresh interval for the status bar (interactive mode): the event loop sleeps between
/// input events, waking this often to repaint the render-cost readout.
const STATUS_TICK: Duration = Duration::from_millis(500);

// =====================================================================================
// Tiny 24-bit BMP writer
// =====================================================================================

/// Writes `pixels` (row-major, top-left origin, `0x00RRGGBB` per pixel â€” matching
/// `SoftbufferClayRenderer::framebuffer`'s layout) to `path` as an uncompressed 24-bit BMP.
fn write_bmp(path: &Path, width: usize, height: usize, pixels: &[u32]) -> std::io::Result<()> {
    let row_size = (width * 3 + 3) & !3; // rows padded to a 4-byte boundary
    let pixel_data_size = row_size * height;
    let file_size = 14 + 40 + pixel_data_size;

    let mut buf = Vec::with_capacity(file_size);
    // BITMAPFILEHEADER (14 bytes)
    buf.extend_from_slice(b"BM");
    buf.extend_from_slice(&(file_size as u32).to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&54u32.to_le_bytes()); // pixel data offset (14 + 40)
    // BITMAPINFOHEADER (40 bytes)
    buf.extend_from_slice(&40u32.to_le_bytes());
    buf.extend_from_slice(&(width as i32).to_le_bytes());
    buf.extend_from_slice(&(height as i32).to_le_bytes()); // positive height => bottom-up rows
    buf.extend_from_slice(&1u16.to_le_bytes()); // color planes
    buf.extend_from_slice(&24u16.to_le_bytes()); // bits per pixel
    buf.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB, no compression
    buf.extend_from_slice(&(pixel_data_size as u32).to_le_bytes());
    buf.extend_from_slice(&2835i32.to_le_bytes()); // ~72 DPI
    buf.extend_from_slice(&2835i32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());

    // Pixel data: BMP rows run bottom-to-top, BGR byte order, padded to 4 bytes/row.
    for y in (0..height).rev() {
        let row_start = y * width;
        for x in 0..width {
            let p = pixels[row_start + x];
            let r = ((p >> 16) & 0xFF) as u8;
            let g = ((p >> 8) & 0xFF) as u8;
            let b = (p & 0xFF) as u8;
            buf.push(b);
            buf.push(g);
            buf.push(r);
        }
        for _ in 0..(row_size - width * 3) {
            buf.push(0);
        }
    }

    fs::write(path, buf)
}

// =====================================================================================
// Auto-mode scripted sweep state
// =====================================================================================

enum AutoState {
    /// Waiting for the first real layout pass so `HoverBox` element bounds exist to query.
    Idle,
    /// Pointer parked over `centers[index]`; `elapsed` accumulates simulated seconds until
    /// `AUTO_HOLD_SECS` is reached, at which point a status line is printed (and, for boxes 3/10,
    /// a screenshot is saved) before advancing to the next box.
    Sweeping { index: usize, elapsed: f32 },
    /// Sweep finished; the next redraw exits the event loop.
    Done,
}

// =====================================================================================
// App
// =====================================================================================

struct DemoApp {
    window: Option<Rc<Window>>,
    surface: Option<Surface<Rc<Window>, Rc<Window>>>,
    context: ClayContext,
    renderer: SoftbufferClayRenderer,
    width: u32,
    height: u32,
    mouse_position: Vector2,
    mouse_down: bool,
    pending_scroll: Vector2,
    debug_view_enabled: bool,
    last_frame: Instant,
    /// Frame time (seconds) of the most recently presented frame; shown in the status bar since
    /// this renderer has no fps counter of its own.
    last_frame_dt: f32,
    /// Wall-clock cost (seconds) of the most recent layout+rasterize+present pass. This is the
    /// number the status bar displays: with event-driven redraws, "time since last frame" is
    /// meaningless while idle, but render COST stays truthful.
    render_time_s: f32,

    auto_mode: bool,
    auto_state: AutoState,
    box_centers: [Vector2; BOX_COUNT],
    project_dir: &'static str,
}

impl DemoApp {
    fn new(auto_mode: bool) -> Self {
        let mut context = ClayContext::initialize(
            Dimensions::new(DEFAULT_WIDTH as f32, DEFAULT_HEIGHT as f32),
            ErrorHandler::default(),
        );
        context.set_measure_text_function(measure_text_bitmap, 0);

        DemoApp {
            window: None,
            surface: None,
            context,
            renderer: SoftbufferClayRenderer::new(DEFAULT_WIDTH as usize, DEFAULT_HEIGHT as usize),
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
            // Auto mode starts the pointer far off-canvas so the very first frame is the "idle"
            // (nothing hovered) frame we screenshot.
            mouse_position: if auto_mode { Vector2::new(-100.0, -100.0) } else { Vector2::default() },
            mouse_down: false,
            pending_scroll: Vector2::default(),
            debug_view_enabled: false,
            last_frame: Instant::now(),
            last_frame_dt: 1.0 / 60.0,
            render_time_s: 1.0 / 60.0,

            auto_mode,
            auto_state: AutoState::Idle,
            box_centers: [Vector2::default(); BOX_COUNT],
            project_dir: env!("CARGO_MANIFEST_DIR"),
        }
    }

    /// Declares the whole UI for one frame given the currently-hovered box index (if any) and
    /// whether the pointer is over the minimize/close buttons, then returns the render commands
    /// clay produced. This is the raylib `hoverboxes_raylib` template's layout tree transplanted
    /// verbatim: same element ids, sizes, and colors, adapted only to this renderer's API.
    ///
    /// `status_text` is built by the caller (not in here) and passed in by reference: the text
    /// element stores a raw pointer into it, valid only as long as the returned command slice is
    /// used, and a `String` built as a temporary inside this function would be dropped the moment
    /// it returns â€” before the caller gets a chance to render the commands.
    fn build_ui<'ctx>(
        context: &'ctx mut ClayContext,
        delta_time: f32,
        hovered: Option<usize>,
        over_min: bool,
        over_close: bool,
        status_text: &'ctx str,
    ) -> &'ctx [RenderCommand] {
        context.layout(delta_time, |frame| {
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
                    // ---- Custom title bar: draggable, with min/close buttons ----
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
                                "softbuffer renderer",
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

                    // ---- Body: backdrop shapes in normal flow; the translucent grid panel
                    // FLOATS centered above them so its alpha visibly blends over content.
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
                                    for row in 0..GRID_ROWS {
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
                                                for col in 0..GRID_COLS {
                                                    let i = row * GRID_COLS + col;
                                                    let size = if hovered == Some(i) { BOX_HOVER_SIZE } else { BOX_IDLE_SIZE };
                                                    // Fixed cell, centered child â€” guarantees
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
                                child_alignment: ChildAlignment {
                                    x: LayoutAlignmentX::Left,
                                    y: LayoutAlignmentY::Center,
                                },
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
        })
    }

    /// Runs one full frame: pointer/scroll state, hover detection, layout, rasterize, present â€”
    /// then (in auto mode) advances the scripted sweep. A no-op if the window/surface haven't
    /// been created yet.
    fn draw_and_present(&mut self, event_loop: &ActiveEventLoop) {
        let Some(window) = self.window.as_ref() else { return };
        let Some(surface) = self.surface.as_mut() else { return };

        let now = Instant::now();
        let delta_time = (now - self.last_frame).as_secs_f32().max(1.0 / 1000.0);
        self.last_frame = now;
        self.last_frame_dt = delta_time;

        // Feed the pointer position for *this* frame; `pointer_over` below reflects a hit test of
        // that position against last frame's laid-out bounds.
        // NOTE: +0.5 samples the cursor at its pixel CENTER. The rasterizer draws pixels whose
        // centers fall inside an element's (often fractional) bounding box, so hit-testing must
        // use the same convention â€” otherwise box edges feel 1px "sticky" on one side and shrink
        // 1px early on the other whenever a centered element lands on half-pixel coordinates.
        self.context.set_pointer_state(
            Vector2::new(self.mouse_position.x + 0.5, self.mouse_position.y + 0.5),
            self.mouse_down,
        );
        let hovered: Option<usize> = (0..BOX_COUNT).find(|i| self.context.pointer_over(idi("HoverBox", *i as u32)));
        let over_min = self.context.pointer_over(id("BtnMinimize"));
        let over_close = self.context.pointer_over(id("BtnClose"));

        self.context
            .update_scroll_containers(true, self.pending_scroll, delta_time);
        self.pending_scroll = Vector2::default();

        // Built here (not inside `build_ui`) and kept alive through the `render` call below: the
        // text element stores a raw pointer into this buffer for as long as `commands` is used.
        let status_text = format!(
            "Hovered box: {0}    |    render: {2:.2} ms ({1:.0} fps capable)",
            hovered.map(|i| i.to_string()).unwrap_or_else(|| "none".to_string()),
            1.0 / self.render_time_s.max(1e-6),
            self.render_time_s * 1000.0,
        );

        let commands = Self::build_ui(&mut self.context, delta_time, hovered, over_min, over_close, &status_text);
        let commands_len = commands.len();
        self.renderer.render(commands).expect("SoftbufferClayRenderer::render is infallible");

        let (Some(nz_width), Some(nz_height)) = (NonZeroU32::new(self.width), NonZeroU32::new(self.height)) else {
            return;
        };
        surface
            .resize(nz_width, nz_height)
            .expect("failed to resize softbuffer surface");
        let mut buffer = surface.buffer_mut().expect("failed to acquire softbuffer buffer");
        buffer.copy_from_slice(self.renderer.framebuffer());
        buffer.present().expect("failed to present softbuffer buffer");
        self.render_time_s = now.elapsed().as_secs_f32().max(1e-6);

        // Auto mode drives itself frame-to-frame; interactive mode redraws only on input events
        // (see `window_event`) — a CPU rasterizer shouldn't spin a continuous render loop, and
        // OS-native window dragging stays smooth when we're not fighting it with constant churn.
        if self.auto_mode {
            window.request_redraw();
        }

        if self.auto_mode {
            self.advance_auto_state(delta_time, hovered, commands_len, event_loop);
        }
    }

    /// Drives the scripted auto-mode sweep: captures the idle screenshot + box centers on the
    /// first frame, then parks the pointer over each box center in turn, printing one status line
    /// (and saving `hover_box3.bmp`/`hover_box10.bmp`) after `AUTO_HOLD_SECS` of dwell time, and
    /// finally exits the event loop.
    fn advance_auto_state(&mut self, delta_time: f32, hovered: Option<usize>, commands_len: usize, event_loop: &ActiveEventLoop) {
        match self.auto_state {
            AutoState::Idle => {
                let idle_path = Path::new(self.project_dir).join("idle.bmp");
                write_bmp(&idle_path, self.renderer.width(), self.renderer.height(), self.renderer.framebuffer())
                    .expect("failed to write idle.bmp");

                for i in 0..BOX_COUNT {
                    let data = self.context.get_element_data(idi("HoverBox", i as u32));
                    let bb = data.bounding_box;
                    self.box_centers[i] = Vector2::new(bb.x + bb.width / 2.0, bb.y + bb.height / 2.0);
                }

                self.mouse_position = self.box_centers[0];
                self.auto_state = AutoState::Sweeping { index: 0, elapsed: 0.0 };
            }

            AutoState::Sweeping { index, elapsed } => {
                let elapsed = elapsed + delta_time;
                if elapsed >= AUTO_HOLD_SECS {
                    let p = self.box_centers[index];
                    println!(
                        "box={index} pointer=({:.1},{:.1}) hovered={} commands={commands_len}",
                        p.x,
                        p.y,
                        hovered.map(|h| h.to_string()).unwrap_or_else(|| "none".to_string())
                    );

                    if index == 3 {
                        let path = Path::new(self.project_dir).join("hover_box3.bmp");
                        write_bmp(&path, self.renderer.width(), self.renderer.height(), self.renderer.framebuffer())
                            .expect("failed to write hover_box3.bmp");
                    }
                    if index == 10 {
                        let path = Path::new(self.project_dir).join("hover_box10.bmp");
                        write_bmp(&path, self.renderer.width(), self.renderer.height(), self.renderer.framebuffer())
                            .expect("failed to write hover_box10.bmp");
                    }

                    let next_index = index + 1;
                    if next_index >= BOX_COUNT {
                        self.auto_state = AutoState::Done;
                    } else {
                        self.mouse_position = self.box_centers[next_index];
                        self.auto_state = AutoState::Sweeping { index: next_index, elapsed: 0.0 };
                    }
                } else {
                    self.auto_state = AutoState::Sweeping { index, elapsed };
                }
            }

            AutoState::Done => {
                event_loop.exit();
            }
        }
    }

    fn handle_resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.width = width;
        self.height = height;
        self.context.set_layout_dimensions(Dimensions::new(width as f32, height as f32));
        self.renderer.resize(width as usize, height as usize);
    }
}

impl ApplicationHandler for DemoApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        let attributes = Window::default_attributes()
            .with_title("rlay hoverboxes demo")
            .with_inner_size(LogicalSize::new(DEFAULT_WIDTH, DEFAULT_HEIGHT))
            .with_decorations(false);
        let window = Rc::new(
            event_loop
                .create_window(attributes)
                .expect("failed to create window"),
        );

        let context = Context::new(window.clone()).expect("failed to create softbuffer context");
        let surface = Surface::new(&context, window.clone()).expect("failed to create softbuffer surface");

        // Auto mode drives frames continuously (Poll); interactive mode sleeps between input
        // events but wakes on a timer so the status bar (render cost readout) keeps refreshing
        // even when the mouse is idle.
        if self.auto_mode {
            event_loop.set_control_flow(ControlFlow::Poll);
        } else {
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + STATUS_TICK));
        }

        self.window = Some(window);
        self.surface = Some(surface);
    }

    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        // Periodic idle tick: refresh the status bar and re-arm the timer. Input events still
        // trigger immediate redraws via `window_event`; this only covers the idle case.
        if self.auto_mode {
            return;
        }
        if let StartCause::ResumeTimeReached { .. } = cause {
            if let Some(w) = &self.window {
                w.request_redraw();
            }
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + STATUS_TICK));
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, window_id: WindowId, event: WindowEvent) {
        let Some(window) = self.window.as_ref() else { return };
        if window.id() != window_id {
            return;
        }

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),

            WindowEvent::Resized(size) => self.handle_resize(size.width, size.height),

            WindowEvent::CursorMoved { position, .. } => {
                if !self.auto_mode {
                    self.mouse_position = Vector2::new(position.x as f32, position.y as f32);
                    // Hover state may change with the cursor — redraw on demand (no poll loop).
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
            }

            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                if !self.auto_mode {
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                    let was_down = self.mouse_down;
                    self.mouse_down = state == ElementState::Pressed;

                    // Custom title-bar buttons act on click release.
                    if was_down && state == ElementState::Released {
                        let over_min = self.context.pointer_over(id("BtnMinimize"));
                        let over_close = self.context.pointer_over(id("BtnClose"));
                        if over_close {
                            event_loop.exit();
                        } else if over_min {
                            window.set_minimized(true);
                        }
                    }

                    // Custom title-bar dragging: press anywhere in the top `TITLE_H` px (except
                    // the buttons) hands the move off to the OS's native drag loop.
                    if state == ElementState::Pressed {
                        let over_min = self.context.pointer_over(id("BtnMinimize"));
                        let over_close = self.context.pointer_over(id("BtnClose"));
                        if self.mouse_position.y < TITLE_H && !over_min && !over_close {
                            let _ = window.drag_window();
                        }
                    }
                }
            }

            WindowEvent::MouseWheel { delta, .. } => {
                if !self.auto_mode {
                    let (dx, dy) = match delta {
                        MouseScrollDelta::LineDelta(x, y) => (x * 24.0, y * 24.0),
                        MouseScrollDelta::PixelDelta(pos) => (pos.x as f32, pos.y as f32),
                    };
                    self.pending_scroll.x += dx;
                    self.pending_scroll.y += dy;
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
            }

            WindowEvent::KeyboardInput { event: key_event, .. } => {
                if !self.auto_mode
                    && key_event.state == ElementState::Pressed
                    && key_event.logical_key == Key::Named(NamedKey::F12)
                {
                    self.debug_view_enabled = !self.debug_view_enabled;
                    self.context.set_debug_mode_enabled(self.debug_view_enabled);
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
            }

            WindowEvent::RedrawRequested => self.draw_and_present(event_loop),

            _ => {}
        }
    }
}

fn main() {
    let auto_mode = std::env::var("RLAY_DEMO_AUTO").map(|v| v == "1").unwrap_or(false);

    let event_loop = EventLoop::new().expect("failed to create winit event loop");
    let mut app = DemoApp::new(auto_mode);
    event_loop.run_app(&mut app).expect("event loop exited with an error");
}
