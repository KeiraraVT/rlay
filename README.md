# rlay — Clay.h for Rust

**High-performance, zero-allocation-per-frame immediate-mode UI layout library.**

Faithful Rust port of [clay](https://github.com/nicbarker/clay) v0.14 by Nic Barker — a production-ready layout engine used in games, tools, and applications for fast, data-driven UI without retained state.

## Features

- **Zero dependencies** in the core (renderers are feature-gated)
- **Zero allocations per frame** — memory is pre-sized at startup, no malloc/realloc during layout
- **Immediate-mode API** — declare UI declaratively, layout computes each frame
- **Sync and async renderers** — pluggable rendering backends (raylib, imgui, macroquad, softbuffer, terminal)
- **Full clay.h feature parity** — sizing (fit/grow/percent/fixed), floating, scrolling, text wrapping with measure cache, transitions, debug view
- **Performance** — SIMD-accelerated hashing on x86_64, tight layout loops, minimal overhead

## Project Layout

```
rlay/
├── Dev/rlay/              ← Active development crate
│   ├── src/
│   │   ├── lib.rs         (crate root with documentation)
│   │   ├── rlay_clay_port.rs (core port — ~9300 lines)
│   │   └── renderers/
│   │       ├── mod.rs     (trait definitions)
│   │       ├── macroquad.rs
│   │       ├── softbuffer.rs
│   │       ├── terminal.rs
│   │       └── [raylib.rs, imgui.rs — stubs in Cargo.toml]
│   ├── examples/
│   │   ├── terminal_demo.rs
│   │   ├── macroquad_demo.rs
│   │   ├── softbuffer_demo.rs
│   │   └── [raylib_demo.rs, imgui_demo.rs — pending]
│   └── Cargo.toml
├── Prod/rlay/             ← Last verified-green release snapshot
├── .agentwork/            ← Architecture docs, work inventory, trial logs
└── README.md              (this file)
```

## Building and Testing

The toolchain lives at `C:\.Code\.Environments\Rust` (Cargo and RustUp).

**Run all tests (including doctests):**

```powershell
$env:CARGO_HOME='C:\.Code\.Environments\Rust\Cargo'; $env:RUSTUP_HOME='C:\.Code\.Environments\Rust\RustUp'
& 'C:\.Code\.Environments\Rust\Cargo\bin\cargo.exe' test --manifest-path 'Dev\rlay\Cargo.toml'
```

**Run doctests only:**

```powershell
$env:CARGO_HOME='C:\.Code\.Environments\Rust\Cargo'; $env:RUSTUP_HOME='C:\.Code\.Environments\Rust\RustUp'
& 'C:\.Code\.Environments\Rust\Cargo\bin\cargo.exe' test --doc --manifest-path 'Dev\rlay\Cargo.toml'
```

**Build with specific features:**

```powershell
$env:CARGO_HOME='C:\.Code\.Environments\Rust\Cargo'; $env:RUSTUP_HOME='C:\.Code\.Environments\Rust\RustUp'
& 'C:\.Code\.Environments\Rust\Cargo\bin\cargo.exe' build --features debug_view,renderer_terminal --manifest-path 'Dev\rlay\Cargo.toml'
```

## Feature Matrix

| Feature | Purpose | Example |
|---------|---------|---------|
| *(none)* | Core layout only | No UI rendering; layout queries and debug data only |
| `debug_view` | Interactive debug visualization (enable to see element tree, sizing, warnings) | Toggleable overlay showing layout structure |
| `no_simd` | Disable SIMD hashing; use scalar fallback | For platforms without SSE2 or explicit testing |
| `renderer_raylib` | raylib graphics backend (immediate-mode 2D) | Desktop 2D games, 60+ FPS rendering |
| `renderer_imgui` | Dear ImGui integration | Dockable tool windows, immediate-mode diagnostics |
| `renderer_macroquad` | macroquad game framework | Cross-platform (Web, mobile, desktop) UI |
| `renderer_softbuffer` | Pure-software CPU rasterizer (no GPU) | Minimal dependencies, all platforms |
| `renderer_terminal` | Crossterm terminal backend | TUI applications, text-based UIs |

**Common combinations:**

- **Core only** (no rendering, layout & queries): `cargo build`
- **Terminal demo**: `cargo build --example terminal_demo --features renderer_terminal`
- **Macroquad demo**: `cargo build --example macroquad_demo --features renderer_macroquad`
- **With debug view**: Add `--features debug_view` to any of the above

## Examples

All examples are located in `Dev/rlay/examples/`:

| Example | Command | Features |
|---------|---------|----------|
| `terminal_demo` | `cargo run --example terminal_demo --features renderer_terminal` | Terminal rendering, mouse/keyboard input, scrolling |
| `macroquad_demo` | `cargo run --example macroquad_demo --features renderer_macroquad` | Cross-platform graphics, window resizing |
| `softbuffer_demo` | `cargo run --example softbuffer_demo --features renderer_softbuffer` | CPU rasterizer (no GPU) |
| `raylib_demo` | `cargo run --example raylib_demo --features renderer_raylib,debug_view` | Raylib graphics (pending implementation) |
| `imgui_demo` | `cargo run --example imgui_demo --features renderer_imgui` | Dear ImGui backend (pending implementation) |

## Quick Start

```rust
use rlay::rlay_clay_port::*;

// 1. Initialize context once at startup
let mut ctx = ClayContext::initialize(10000, 10000, 1000);

// 2. Set up text measurement
ctx.set_measure_text_function(|text, font_size| {
    (text.len() as f32 * 8.0, font_size)
});

// 3. Per-frame: set layout dimensions and input
ctx.set_layout_dimensions(Dimensions { width: 1280.0, height: 720.0 });
ctx.set_pointer_state(PointerData {
    position: Vector2 { x: 100.0, y: 50.0 },
    is_pressed: false,
});
ctx.update_scroll_containers(false, Vector2::default(), 0.0);

// 4. Build UI and get render commands
let commands = ctx.layout(0.016, |frame| {
    frame.with(
        ElementDeclaration::default()
            .layout(LayoutConfig {
                sizing: Sizing {
                    width: SizingAxis::Grow(SizingMinMax::default()),
                    height: SizingAxis::Grow(SizingMinMax::default()),
                },
                padding: Padding { left: 16, right: 16, top: 16, bottom: 16 },
                ..Default::default()
            })
            .background_color(Color { r: 240.0, g: 240.0, b: 240.0, a: 255.0 }),
        |frame| {
            frame.text("Hello, rlay!", TextElementConfig {
                font_size: 32.0,
                text_color: Color { r: 0.0, g: 0.0, b: 0.0, a: 255.0 },
            });
        },
    );
});

// 5. Render (example: terminal)
// let mut renderer = TerminalClayRenderer::new();
// renderer.render(commands)?;
```

## Architecture

The crate is structured to mirror clay.h's organization:

- **Core** (`rlay_clay_port`): Types, layout engine, text cache, debug view — ~9300 lines
- **Renderers** (`renderers`): Trait definitions + feature-gated implementations
- **Builder API**: Rust-idiomatic element declaration and frame DSL

See `.agentwork/ARCHITECTURE.md` for the porting contract and unit breakdown.

## Differences from clay.h

| Aspect | clay.h | rlay |
|--------|--------|------|
| Contexts | Global, thread-local | Owned values, passed explicitly |
| Memory | Dynamic arenas (malloc/realloc) | Pre-sized `Vec`s, zero per-frame alloc |
| Render data | C union | Rust enum |
| Strings | Raw ptr + len | Frame-scoped `&'frame str` |
| User data | `void *` | `usize` token |
| Macros | `CLAY()`, `CLAY_TEXT()` | Method-chained builders + closure DSL |

## Performance Characteristics

- **Startup**: `O(1)` — allocation only at `ClayContext::initialize`
- **Per-frame**: `O(n)` where n = element count; no hidden allocations
- **Memory**: Fixed at initialization; overflow → error, not reallocation
- **Hashing**: SIMD (SSE2+) on x86_64 by default; scalar fallback on other platforms

## Testing

All code paths are covered by unit and integration tests:

```powershell
cargo test --manifest-path 'Dev\rlay\Cargo.toml'
```

Doctests verify the quick-start code and API examples:

```powershell
cargo test --doc --manifest-path 'Dev\rlay\Cargo.toml'
```

## Credits

Ported from [clay](https://github.com/nicbarker/clay) v0.14 by [Nic Barker](https://github.com/nicbarker).

Original clay.h is licensed under the Zlib license; this port preserves the same license.

## License

Zlib — see LICENSE file for details.
