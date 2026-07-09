# rlay API Reference

Rust port of [clay.h](https://github.com/nicbarker/clay) v0.14. Source of truth for everything
below: `Dev/rlay/src/rlay_clay_port.rs` (~9700 LOC, single core module, re-exported at crate root
via `pub use rlay_clay_port::*` in `src/lib.rs`), plus `src/renderers/*.rs`.

Everything public lives in `rlay::rlay_clay_port` and is re-exported as `rlay::*`.

---

## 1. Lifecycle

```rust
use rlay::rlay_clay_port::*;

// Startup — once
let mut ctx = ClayContext::initialize(Dimensions::new(1280.0, 720.0), ErrorHandler::default());
ctx.set_measure_text_function(measure_fn, 0);   // fn(ClayStringSlice, &TextElementConfig, usize) -> Dimensions
ctx.set_query_scroll_offset_function(scroll_fn, 0); // optional; only if external_scroll_handling is enabled

// Per frame, IN ORDER:
ctx.set_layout_dimensions(Dimensions::new(w, h));
ctx.set_pointer_state(Vector2::new(mx, my), left_button_down);
ctx.update_scroll_containers(enable_drag_scrolling, Vector2::new(0.0, wheel_delta), dt);
let commands: &[RenderCommand] = ctx.layout(dt, |frame| {
    // declare the tree with `frame.with(...)` / `frame.text(...)`
});
// renderer.render(commands)?;

// Post-frame queries (any time; typically after commands consumed)
let data = ctx.get_element_data(id("SomeId"));   // .bounding_box, .found
let ptr = ctx.get_pointer_state();               // .position, .state
```

### `ClayContext` — construction & config

| Signature | clay.h | Notes |
|---|---|---|
| `ClayContext::initialize(layout_dimensions: Dimensions, error_handler: ErrorHandler) -> ClayContext` | `Clay_Initialize` | Allocates every internal `Vec` to its final fixed capacity up front (`DEFAULT_MAX_ELEMENT_COUNT = 8192`, `DEFAULT_MAX_MEASURE_TEXT_CACHE_WORD_COUNT = 16384`). No global/thread-local state — you own and thread the context yourself. |
| `ctx.min_memory_size(&self) -> u32` | `Clay_MinMemorySize` | Documented estimate of bytes the equivalent C arena would need; informational only (rlay itself doesn't use an arena — see "Differences from clay.h" below). |
| `ctx.set_measure_text_function(f: fn(ClayStringSlice, &TextElementConfig, usize) -> Dimensions, user_data: usize)` | `Clay_SetMeasureTextFunction` | REQUIRED before any layout with text, or `ErrorType::TextMeasurementFunctionNotProvided` fires. |
| `ctx.set_query_scroll_offset_function(f: fn(u32, usize) -> Vector2, user_data: usize)` | `Clay_SetQueryScrollOffsetFunction` | Only consulted when external scroll handling is enabled. |
| `ctx.set_layout_dimensions(dimensions: Dimensions)` | `Clay_SetLayoutDimensions` | Call every frame before `layout()`. |
| `ctx.get_layout_dimensions(&self) -> Dimensions` | `Clay_GetLayoutDimensions` | |
| `ctx.set_pointer_state(position: Vector2, is_pointer_down: bool)` | `Clay_SetPointerState` | Call every frame before `layout()`. Drives hover/hit-testing for THIS frame and invokes any `on_hover` handlers whose element was hit (deferred until after the hit-test DFS completes). |
| `ctx.get_pointer_state(&self) -> PointerData` | `Clay_GetPointerState` | `.position`, `.state: PointerDataInteractionState`. |
| `ctx.update_scroll_containers(enable_drag_scrolling: bool, scroll_delta: Vector2, delta_time: f32)` | `Clay_UpdateScrollContainers` | Call every frame before `layout()`. Applies momentum/drag scrolling to all registered scroll containers. |
| `ctx.get_scroll_offset(&self) -> Vector2` | `Clay_GetScrollOffset` | |
| `ctx.set_debug_mode_enabled(enabled: bool)` / `ctx.is_debug_mode_enabled(&self) -> bool` | `Clay_SetDebugModeEnabled` / `Clay_IsDebugModeEnabled` | Requires `debug_view` feature to actually render the overlay. |
| `ctx.set_culling_enabled(enabled: bool)` | `Clay_SetCullingEnabled` | Internally stores `disable_culling = !enabled`. When enabled (default), elements fully outside the viewport are skipped. |
| `ctx.set_external_scroll_handling_enabled(enabled: bool)` | `Clay_SetExternalScrollHandlingEnabled` | When enabled, clay stops auto-updating scroll offsets — you must supply them via `set_query_scroll_offset_function`. |
| `ctx.get_max_element_count(&self) -> i32` / `ctx.set_max_element_count(n: i32)` | `Clay_GetMaxElementCount` / `Clay_SetMaxElementCount` | |
| `ctx.get_max_measure_text_cache_word_count(&self) -> i32` / `ctx.set_max_measure_text_cache_word_count(n: i32)` | `Clay_Get/SetMaxMeasureTextCacheWordCount` | |
| `ctx.reset_measure_text_cache(&mut self)` | `Clay_ResetMeasureTextCache` | Call when fonts/text-rendering parameters change. |

### Frame entry point

| Signature | Notes |
|---|---|
| `ctx.layout<'frame>(&'frame mut self, delta_time: f32, build: impl FnOnce(&mut LayoutFrame<'frame,'frame>)) -> &'frame [RenderCommand]` | Wraps `begin_layout()` → `build(&mut frame)` → `end_layout(delta_time)`. Returned commands borrow `ctx` — nothing else can touch `ctx` until they're dropped/consumed. |
| `ctx.begin_layout(&mut self)` | Low-level equivalent of `Clay_BeginLayout`, if you want to drive open/close manually instead of `layout()`. |
| `ctx.end_layout(&mut self, delta_time: f32) -> &[RenderCommand]` | Low-level equivalent of `Clay_EndLayout`. |

**Important — text lifetime.** `LayoutFrame::text(s: &'frame str, ...)` requires `s` to outlive the
whole `layout()` call. Build any `format!()` strings into a local buffer *before* calling
`ctx.layout(...)`, not inside the closure (the temporary would be dropped too early / not live long
enough to satisfy `'frame`).

---

## 2. Building layouts

### `LayoutFrame<'ctx, 'frame>` (inside the `layout()` closure)

| Signature | clay.h equivalent | Notes |
|---|---|---|
| `frame.with(&mut self, declaration: ElementDeclaration, children: impl FnOnce(&mut LayoutFrame))` | `CLAY_AUTO_ID(decl) { children }` | Auto-generated id. Guaranteed `close_element()` even on early return/panic (RAII guard), under `panic = "unwind"`. |
| `frame.with_id(&mut self, id: ElementId, declaration: ElementDeclaration, children: impl FnOnce(&mut LayoutFrame))` | `CLAY(id, decl) { children }` | Explicit id. |
| `frame.text(&mut self, s: &'frame str, config: TextElementConfig)` | `CLAY_TEXT(text, config)` | Text elements have no children. |
| `frame.hovered(&self) -> bool` | `Clay_Hovered` | True if the **currently open** element was hovered per the hit-test just computed this frame (based on last frame's rendered layout — see §4 one-frame-lag note). |
| `frame.pointer_over(&self, element_id: ElementId) -> bool` | `Clay_PointerOver` | Hit-test an arbitrary element id. |
| `frame.id_local(&self, label: &str) -> ElementId` | `CLAY_ID_LOCAL` | Hashes `label` seeded with the currently-open element's id — same label under different parents yields different ids. |
| `frame.idi_local(&self, label: &str, index: u32) -> ElementId` | `CLAY_IDI_LOCAL` | Like `id_local` plus a numeric index (for loops). |

### Free ID functions

| Signature | clay.h |
|---|---|
| `id(label: &str) -> ElementId` | `CLAY_ID`/`CLAY_SID` — hash with seed 0 |
| `idi(label: &str, index: u32) -> ElementId` | `CLAY_IDI`/`CLAY_SIDI` — hash label+index, seed 0 |

Plus context methods: `ctx.get_element_id(id_string: &str) -> ElementId`, `ctx.get_element_id_with_index(id_string: &str, index: u32) -> ElementId`, `ctx.get_open_element_id(&self) -> u32`.

### `ElementDeclaration` — chainable builder

All setters are `#[inline] pub const fn`, take/return `Self` by value (type is `Copy`), chain freely:

```rust
ElementDeclaration::new()
    .layout(LayoutConfig { .. })
    .background_color(Color::rgb(40.0, 40.0, 45.0))
    .corner_radius(CornerRadius::all(8.0))
    .border(BorderElementConfig { color, width: BorderWidth::all(1) })
    .floating(FloatingElementConfig { .. })
    .clip(ClipElementConfig { .. })
    .custom(CustomElementConfig { custom_data: 0 })
    .aspect_ratio(AspectRatioElementConfig { aspect_ratio: 16.0/9.0 })
    .image(ImageElementConfig { image_data: 0 })
    .transition(TransitionElementConfig { .. })
    .user_data(0)
```

| Setter | Field type |
|---|---|
| `.layout(LayoutConfig)` | `layout: LayoutConfig` |
| `.background_color(Color)` | `background_color: Color` |
| `.overlay_color(Color)` | `overlay_color: Color` |
| `.corner_radius(CornerRadius)` | `corner_radius: CornerRadius` |
| `.aspect_ratio(AspectRatioElementConfig)` | `aspect_ratio: AspectRatioElementConfig` |
| `.image(ImageElementConfig)` | `image: ImageElementConfig` |
| `.floating(FloatingElementConfig)` | `floating: FloatingElementConfig` |
| `.custom(CustomElementConfig)` | `custom: CustomElementConfig` |
| `.clip(ClipElementConfig)` | `clip: ClipElementConfig` |
| `.border(BorderElementConfig)` | `border: BorderElementConfig` |
| `.transition(TransitionElementConfig)` | `transition: TransitionElementConfig` |
| `.user_data(usize)` | `user_data: usize` |

`ElementDeclaration::new()` == `Self::default()`, i.e. all-zero equivalent of C's `{0}`.

### `LayoutConfig` — every field

| Field | Type | Default / notes |
|---|---|---|
| `sizing` | `Sizing { width: SizingAxis, height: SizingAxis }` | `Fit(min=0,max=0)` each axis |
| `padding` | `Padding { left, right, top, bottom: u16 }` | 0 |
| `child_gap` | `u16` | gap between children along the layout axis |
| `child_alignment` | `ChildAlignment { x: LayoutAlignmentX, y: LayoutAlignmentY }` | `Left, Top` |
| `layout_direction` | `LayoutDirection` | `LeftToRight` |

`LayoutConfig::default()` is bit-for-bit `CLAY_LAYOUT_DEFAULT`.

### `Sizing` / `SizingAxis`

```rust
pub struct Sizing { pub width: SizingAxis, pub height: SizingAxis }
Sizing::new(width: SizingAxis, height: SizingAxis) -> Self
```

`SizingAxis` (C union+tag collapsed into one enum):

| Variant | Ctor | clay.h macro |
|---|---|---|
| `Fit(SizingMinMax)` | `SizingAxis::fit(min: f32, max: f32)` | `CLAY_SIZING_FIT(min,max)` |
| `Grow(SizingMinMax)` | `SizingAxis::grow()` (unconstrained) / `SizingAxis::grow_minmax(min,max)` | `CLAY_SIZING_GROW()` / `(min,max)` |
| `Percent(f32)` | `SizingAxis::percent(p)` | `CLAY_SIZING_PERCENT(p)` — expects `0.0..=1.0` |
| `Fixed(f32)` | `SizingAxis::fixed(px)` | `CLAY_SIZING_FIXED(px)` |

`SizingMinMax { min: f32, max: f32 }`. Default `SizingAxis` is `Fit(min=0, max=0)`; `max == 0` on
`Fit`/`Grow` is clay's "no max was set" sentinel — the layout engine substitutes `f32::MAX` when it
reads `.max == 0.0`, but this raw value is *not* pre-substituted in the struct itself.

### `Padding`, `ChildAlignment`, `CornerRadius`, `BorderWidth`

| Type | Ctors | Fields |
|---|---|---|
| `Padding` | `Padding::all(p: u16)`, `Padding::hv(horizontal: u16, vertical: u16)` | `left, right, top, bottom: u16` |
| `ChildAlignment` | struct literal only | `x: LayoutAlignmentX`, `y: LayoutAlignmentY` |
| `CornerRadius` | `CornerRadius::all(r: f32)` | `top_left, top_right, bottom_left, bottom_right: f32` |
| `BorderWidth` | `BorderWidth::all(w: u16)` (incl. `between_children`), `BorderWidth::outside(w: u16)` (`between_children = 0`) | `left, right, top, bottom, between_children: u16` |

`LayoutAlignmentX`: `Left` (default), `Right`, `Center`. `LayoutAlignmentY`: `Top` (default),
`Bottom`, `Center`. **No `SpaceBetween`** — use a `SizingAxis::grow()` spacer element instead.
`LayoutDirection`: `LeftToRight` (default), `TopToBottom`.

### `BorderElementConfig`

```rust
pub struct BorderElementConfig { pub color: Color, pub width: BorderWidth }
```
At least one `width` component must be `> 0` to emit a `Border` render command.
`between_children` draws lines between children (vertical for `LeftToRight`, horizontal for
`TopToBottom`) and emits its own `Rectangle` render commands (not a `Border` command).

### `TransitionElementConfig` and friends

| Type | Fields |
|---|---|
| `TransitionElementConfig` | `handler: Option<fn(&mut TransitionCallbackArguments) -> bool>`, `duration: f32`, `properties: TransitionProperty`, `interaction_handling: TransitionInteractionHandlingType`, `enter: TransitionEnterConfig`, `exit: TransitionExitConfig` |
| `TransitionEnterConfig` | `set_initial_state: Option<fn(target: TransitionData, props: TransitionProperty) -> TransitionData>`, `trigger: TransitionEnterTriggerType` |
| `TransitionExitConfig` | `set_final_state: Option<fn(initial: TransitionData, props: TransitionProperty) -> TransitionData>`, `trigger: TransitionExitTriggerType`, `sibling_ordering: ExitTransitionSiblingOrdering` |
| `TransitionCallbackArguments` | `transition_state: TransitionState`, `initial/current/target: TransitionData`, `elapsed_time: f32`, `duration: f32`, `properties: TransitionProperty` |
| `TransitionData` | `bounding_box: BoundingBox`, `background_color: Color`, `overlay_color: Color`, `border_color: Color`, `border_width: BorderWidth` |

Deviation from C: `TransitionCallbackArguments::current` is a **plain value**, not a live pointer
the handler mutates in place (C's `Clay_TransitionData *current`) — `handler` takes
`&mut TransitionCallbackArguments` instead, achieving the same mutation semantics safely.

`TransitionState`: `Idle` (default), `Entering`, `Transitioning`, `Exiting`.

`TransitionProperty` — bitflags newtype `struct TransitionProperty(pub u16)`:

| Const | Bits |
|---|---|
| `NONE` | 0 |
| `X` / `Y` | 1 / 2 |
| `POSITION` | `X \| Y` |
| `WIDTH` / `HEIGHT` | 4 / 8 |
| `DIMENSIONS` | `WIDTH \| HEIGHT` |
| `BOUNDING_BOX` | `POSITION \| DIMENSIONS` |
| `BACKGROUND_COLOR` | 16 |
| `OVERLAY_COLOR` | 32 |
| `CORNER_RADIUS` | 64 |
| `BORDER_COLOR` | 128 |
| `BORDER_WIDTH` | 256 |
| `BORDER` | `BORDER_COLOR \| BORDER_WIDTH` |

Ops: `contains(self, other) -> bool`, `BitOr`, `BitAnd`, `BitOrAssign` (`|=`). No `bitflags` crate
dependency.

`TransitionEnterTriggerType`: `SkipOnFirstParentFrame` (default), `TriggerOnFirstParentFrame`.
`TransitionExitTriggerType`: `SkipWhenParentExits` (default), `TriggerWhenParentExits`.
`TransitionInteractionHandlingType`: `DisableInteractionsWhileTransitioningPosition` (default),
`AllowInteractionsWhileTransitioningPosition`.
`ExitTransitionSiblingOrdering`: `UnderneathSiblings` (default), `NaturalOrder`, `AboveSiblings`.

### Aspect ratio / image / custom configs

| Type | Fields |
|---|---|
| `AspectRatioElementConfig` | `aspect_ratio: f32` (final width / final height) |
| `ImageElementConfig` | `image_data: usize` (opaque token; C's `void* imageData`) |
| `CustomElementConfig` | `custom_data: usize` (opaque token; generates `Custom` render commands) |

---

## 3. Floating elements

```rust
pub struct FloatingElementConfig {
    pub offset: Vector2,
    pub expand: Dimensions,
    pub parent_id: u32,
    pub z_index: i16,
    pub attach_points: FloatingAttachPoints,
    pub pointer_capture_mode: PointerCaptureMode,
    pub attach_to: FloatingAttachToElement,
    pub clip_to: FloatingClipToElement,
}
```

| Field | Type | Notes |
|---|---|---|
| `offset` | `Vector2` | Offset from the computed attach point |
| `expand` | `Dimensions` | Expands the outer floating box without affecting its children |
| `parent_id` | `u32` | Used only with `attach_to = ElementWithId` |
| `z_index` | `i16` | Floats sort ascending by z; also propagated to all children's render commands |
| `attach_points` | `FloatingAttachPoints { element, parent: FloatingAttachPointType }` | Which corner/edge of the floating element attaches to which corner/edge of the target |
| `pointer_capture_mode` | `PointerCaptureMode` | `Capture` (default) blocks hover/click to elements underneath; `Passthrough` lets them through |
| `attach_to` | `FloatingAttachToElement` | `None` (default, disables floating), `Parent`, `ElementWithId`, `Root` (absolute positioning relative to viewport) |
| `clip_to` | `FloatingClipToElement` | `None` (default) or `AttachedParent` (inherit the attached element's clip rect) |

`FloatingAttachPointType` (9 variants, default `LeftTop`): `LeftTop, LeftCenter, LeftBottom,
CenterTop, CenterCenter, CenterBottom, RightTop, RightCenter, RightBottom`.

Floats render **above** the normal tree, sorted ascending by `z_index`. Declare a `Parent`-attached
float **inside** the anchor element's children closure.

---

## 4. Scroll, clip, pointer/hover, debug mode

### Clip / scroll

```rust
pub struct ClipElementConfig { pub horizontal: bool, pub vertical: bool, pub child_offset: Vector2 }
```
Set `.clip(ClipElementConfig{ vertical: true, .. })` on an element to make it a scroll/clip
container. `child_offset` shifts all children (used by the scroll system to apply the current
scroll position) — normally left at `Vector2::default()` and driven by `update_scroll_containers`.

```rust
ctx.get_scroll_container_data(&self, id: ElementId) -> ScrollContainerData
```
```rust
pub struct ScrollContainerData {
    pub scroll_position: Vector2,
    pub scroll_container_dimensions: Dimensions,
    pub content_dimensions: Dimensions,
    pub config: ClipElementConfig,
    pub found: bool,
}
```
`found = false` on the first frame before the scroll container has been declared, or if `id` isn't
a scroll container.

### Pointer / hover — the one-frame-lag convention

**Hover/hit-test state reflects the LAST frame's rendered layout, not the frame currently being
built.** Call order per frame: `set_pointer_state()` (runs a hit-test DFS against the *previous*
frame's layout tree, populating `pointer_over_ids` and firing any matching `on_hover` handlers) →
then `ctx.layout(...)` builds *this* frame's tree, during which `frame.hovered()` /
`frame.pointer_over(id)` read the hit-test results computed in the `set_pointer_state()` call that
already ran. In other words: querying hover for an element you are declaring *right now* answers
"was the element with this id hovered based on where it was last frame".

| Signature | Notes |
|---|---|
| `ctx.set_pointer_state(position: Vector2, is_pointer_down: bool)` | Runs hit-test, populates `pointer_over_ids`, invokes matched `on_hover` handlers (deferred until after the DFS to satisfy the borrow checker — observably equivalent to C's inline invocation). |
| `ctx.get_pointer_state(&self) -> PointerData` | `{ position: Vector2, state: PointerDataInteractionState }` |
| `ctx.hovered(&self) -> bool` / `frame.hovered(&self) -> bool` | Is the *currently open* element hovered |
| `ctx.pointer_over(&self, id: ElementId) -> bool` / `frame.pointer_over(id)` | Is arbitrary `id` hovered |
| `ctx.get_pointer_over_ids(&self) -> &[ElementId]` | Raw list of every hovered element id this frame |
| `ctx.on_hover(&mut self, f: fn(&mut ClayContext, ElementId, PointerData, usize), user_data: usize)` | Registers `f` on the currently open element; call between open/close (e.g. inside a `with`/`with_id` children closure with access to the *parent* frame — practically: call it right after opening, before nesting further). Rust enhancement over C: the callback gets `&mut ClayContext`, so it can mutate context state (C reaches the context only via its implicit global). |

`PointerDataInteractionState`: `PressedThisFrame = 0`, `Pressed = 1`, `ReleasedThisFrame = 2`,
`Released = 3` (default).

`PointerCaptureMode` (see §3) interacts with hover: a `Capture`d float blocks `pointer_over`/hover
for elements underneath it; `Passthrough` lets the hit-test continue to them.

### Debug mode

| Signature | Notes |
|---|---|
| `ctx.set_debug_mode_enabled(bool)` / `ctx.is_debug_mode_enabled() -> bool` | Toggles the debug view. Rendering the overlay itself requires the crate's `debug_view` feature to be enabled at compile time — the flag is always settable regardless of the feature. |
| `ctx.set_culling_enabled(bool)` | Internally negates into `disable_culling`. |

---

## 5. Text

```rust
pub struct TextElementConfig {
    pub user_data: usize,
    pub text_color: Color,
    pub font_id: u16,
    pub font_size: u16,
    pub letter_spacing: u16,
    pub line_height: u16,
    pub wrap_mode: TextElementConfigWrapMode,
    pub text_alignment: TextAlignment,
}
```

`TextElementConfigWrapMode`: `Words` (default, breaks on whitespace), `Newlines` (only on `\n`),
`None` (no wrapping). `TextAlignment`: `Left` (default), `Center`, `Right`.

Declare with `frame.text(s: &'frame str, config: TextElementConfig)`. `font_id` is an opaque
token passed straight through to the measure function and render command — the debug view always
uses `font_id = 0` for its own internal text, so avoid colliding with that if you rely on it.

### Measure-function contract

```rust
fn(text: ClayStringSlice, config: &TextElementConfig, user_data: usize) -> Dimensions
```
Registered once via `ctx.set_measure_text_function(f, user_data)`. Required before any text is
laid out — a missing function raises `ErrorType::TextMeasurementFunctionNotProvided` and text
elements measure as zero-size. Results are cached internally (`measure_text_hash_map*`,
`measured_words*`); `ctx.reset_measure_text_cache()` invalidates the cache (e.g. after a font
change). `text.as_str()` (unsafe — raw-parts contract, see `ClayStringSlice` below) gives you the
substring to measure; return the pixel `Dimensions` it would occupy at `config.font_size` /
`config.letter_spacing` in your font.

---

## 6. Render commands

```rust
pub struct RenderCommand {
    pub bounding_box: BoundingBox,
    pub render_data: RenderData,
    pub user_data: usize,
    pub id: u32,
    pub z_index: i16,
}
```

Commands arrive from `ctx.layout(...)` / `ctx.end_layout(...)` **pre-sorted ascending by
`z_index`** — draw them in order as given; `z_index` is a hint for batching, not a re-sort signal.
Scissor and overlay-color commands are balanced, well-nested start/end pairs (treat like a stack).

`RenderCommandType` (also obtainable via `render_data.command_type() -> RenderCommandType`):
`None = 0, Rectangle = 1, Border = 2, Text = 3, Image = 4, ScissorStart = 5, ScissorEnd = 6,
OverlayColorStart = 7, OverlayColorEnd = 8, Custom = 9`.

`RenderData` variant → payload:

| Variant | Payload struct | Fields |
|---|---|---|
| `None` | — (default variant) | |
| `Rectangle` | `RectangleRenderData` | `background_color: Color`, `corner_radius: CornerRadius` |
| `Border` | `BorderRenderData` | `color: Color`, `corner_radius: CornerRadius`, `width: BorderWidth` |
| `Text` | `TextRenderData` | `string_contents: ClayStringSlice` (not null-terminated), `text_color: Color`, `font_id/font_size/letter_spacing/line_height: u16` |
| `Image` | `ImageRenderData` | `background_color: Color`, `corner_radius: CornerRadius`, `image_data: usize` (renderer-resolved token) |
| `ScissorStart(ClipRenderData)` / `ScissorEnd(ClipRenderData)` | `ClipRenderData` | `horizontal: bool`, `vertical: bool` |
| `OverlayColorStart(OverlayColorRenderData)` | `OverlayColorRenderData` | `color: Color` — apply `mix(elementColor, color.rgb, color.a)` to every subsequent draw until `OverlayColorEnd` |
| `OverlayColorEnd` | — (no payload) | |
| `Custom` | `CustomRenderData` | `background_color: Color`, `corner_radius: CornerRadius`, `custom_data: usize` |

Renderers should treat unrecognized `RenderCommandType` values as a no-op, not a panic (forward
compatibility).

`ctx.get_element_data(id: ElementId) -> ElementData { bounding_box: BoundingBox, found: bool }` —
query an element's final bounding box by id after layout.

---

## 7. Colors, IDs, geometry

```rust
pub struct Color { pub r: f32, pub g: f32, pub b: f32, pub a: f32 }        // default = transparent black
pub struct Dimensions { pub width: f32, pub height: f32 }
pub struct Vector2 { pub x: f32, pub y: f32 }
pub struct BoundingBox { pub x: f32, pub y: f32, pub width: f32, pub height: f32 }
```
Conventionally 0-255 per channel for `Color` (stored `f32` to allow fractional/interpolated
values), but interpretation is entirely up to the renderer — clay does not enforce a range.

| Ctor | Signature |
|---|---|
| `Color::new` / `Color::rgba` | `(r: f32, g: f32, b: f32, a: f32) -> Self` |
| `Color::rgb` | `(r, g, b) -> Self` with `a = 255.0` |
| `.with_alpha(self, a: f32) -> Self` | Returns a copy with alpha replaced |
| `Dimensions::new` | `(width: f32, height: f32) -> Self` |
| `Vector2::new` | `(x: f32, y: f32) -> Self` |

### IDs

```rust
pub struct ElementId { pub id: u32, pub offset: u32, pub base_id: u32, pub string_id: ClayString }
```

| Fn | Seed | Scope |
|---|---|---|
| `id(label: &str) -> ElementId` | 0 | free function, global |
| `idi(label: &str, index: u32) -> ElementId` | 0 + index | free function, global (loops) |
| `frame.id_local(label: &str) -> ElementId` | currently-open element's id | frame-scoped, avoids collisions across different parents reusing the same label |
| `frame.idi_local(label: &str, index: u32) -> ElementId` | currently-open element's id + index | frame-scoped + loop index |
| `ctx.get_element_id(id_string: &str) -> ElementId` | 0 | same as `id()`, as a method |
| `ctx.get_element_id_with_index(id_string: &str, index: u32) -> ElementId` | 0 + index | same as `idi()`, as a method |

### String types

| Type | Purpose | Key methods |
|---|---|---|
| `ClayString` | Non-owning `&str`-equivalent (raw parts: `chars: *const u8`, private `len: i32`, `statically_allocated: bool`) | `unsafe fn as_str(&self) -> &str`, `len(&self) -> i32`, `is_empty(&self) -> bool`, `const fn from_static(s: &'static str) -> Self`, `From<&str>`, `Default`, `PartialEq`/`Eq` (byte compare) |
| `ClayStringSlice` | Non-owning substring with a pointer back to its source string | `pub length: i32`, `pub chars: *const u8`, `pub base_chars: *const u8`, `unsafe fn as_str(&self) -> &str` |

Both hold raw pointers and intentionally do **not** implement `Send`/`Sync`; lifetime is managed by
the caller (typically the `'frame` layout-builder borrow). `as_str()` is `unsafe` — caller must
ensure the pointer is valid for `len`/`length` bytes of valid UTF-8 and outlives the returned `&str`.

### `CornerRadius`

See §2 (`CornerRadius::all(r: f32)`).

---

## 8. Renderer modules

Common contract (see `src/renderers/mod.rs` module docs): walk `&[RenderCommand]` once,
front-to-back; maintain your own clip/overlay stacks on Scissor/OverlayColor start/end pairs.

| Trait | Signature |
|---|---|
| `ClayRenderer` | `type Error; fn render(&mut self, commands: &[RenderCommand]) -> Result<(), Self::Error>;` |
| `AsyncClayRenderer` | `type Error; fn render<'a>(&'a mut self, commands: &'a [RenderCommand]) -> Pin<Box<dyn Future<Output = Result<(), Self::Error>> + 'a>>;` — dyn-compatible (object-safe) |
| `SyncAsAsync<R>(pub R)` | Adapts any `ClayRenderer` into `AsyncClayRenderer` via an already-`Ready` future |
| `debug_dump_commands(commands: &[RenderCommand], out: &mut dyn core::fmt::Write) -> core::fmt::Result` | Pretty-prints each command's type/id/z/bounds, one per line; no-std/no-alloc-friendly |

### raylib (`feature = "renderer_raylib"`, raylib 5.5+)

```rust
pub struct RaylibClayRenderer<'d, 'rl, 'res> { .. }
impl RaylibClayRenderer::new(draw: &'d mut RaylibDrawHandle<'rl>, fonts: &'res [WeakFont], textures: &'res [Texture2D]) -> Self
pub fn measure_text_raylib(text: ClayStringSlice, config: &TextElementConfig, font_table_ptr: usize) -> Dimensions
```
Minimal loop: build `fonts`/`textures` tables once; each frame, `ctx.set_measure_text_function(measure_text_raylib, &fonts as *const _ as usize)` (or a stable token), then after `let cmds = ctx.layout(...)`, `RaylibClayRenderer::new(&mut d, &fonts, &textures).render(cmds)?`. See `Dev/rlay/examples/raylib_demo.rs` for a full app.

### imgui (`feature = "renderer_imgui"`, imgui 0.12+)

```rust
pub struct ImguiClayRenderer<'ui> { .. }
impl ImguiClayRenderer::new(ui: &'ui Ui) -> Self
pub fn measure_text_imgui(text: ClayStringSlice, config: &TextElementConfig, user_data: usize) -> Dimensions
```
Draws onto imgui's background draw list. Font token convention: `atlas as *const imgui::FontAtlas as usize`. See `Dev/rlay/examples/imgui_demo.rs`.

### macroquad (`feature = "renderer_macroquad"`, macroquad 0.4+)

```rust
pub struct MacroquadClayRenderer<'a> { .. }
impl MacroquadClayRenderer::new(fonts: &'a [macroquad::text::Font], textures: &'a [macroquad::texture::Texture2D]) -> Self
pub fn measure_text_macroquad(..) -> Dimensions
```
See `Dev/rlay/examples/macroquad_demo.rs`.

### softbuffer (`feature = "renderer_softbuffer"`, softbuffer 0.4+ / winit 0.30+)

```rust
pub struct SoftbufferClayRenderer { .. }
impl SoftbufferClayRenderer::new(width: usize, height: usize) -> Self
pub fn width(&self) -> usize
pub fn height(&self) -> usize
pub fn framebuffer(&self) -> &[u32]
pub fn resize(&mut self, width: usize, height: usize)
pub fn measure_text_bitmap(text: ClayStringSlice, config: &TextElementConfig, _user_data: usize) -> Dimensions
```
CPU rasterizer — `render()` fills an internal `u32` ARGB framebuffer; blit `framebuffer()` into your
softbuffer/winit surface buffer yourself each frame. See `Dev/rlay/examples/softbuffer_demo.rs`.

### terminal (`feature = "renderer_terminal"`, crossterm 0.28+)

```rust
pub struct TerminalClayRenderer { .. }
impl TerminalClayRenderer::new() -> io::Result<Self>
impl TerminalClayRenderer::with_scale(..) -> ..
pub fn flush(&mut self, out: &mut impl Write) -> io::Result<()>
pub fn measure_text_terminal(..) -> Dimensions
```
Renders to terminal cells via crossterm; call `.flush(&mut stdout)` after `.render(commands)` to
actually write escape sequences. See `Dev/rlay/examples/terminal_demo.rs`.

---

## 9. Feature flags, gotchas

### Feature flags

| Feature | Purpose |
|---|---|
| `debug_view` | Built-in interactive debug visualization (layout info, element tree, sizing constraints, warnings) |
| `no_simd` | Disable SIMD hashing; scalar fallback even on x86_64 |
| `renderer_raylib` | raylib 5.5+ sync renderer |
| `renderer_imgui` | imgui 0.12+ sync renderer |
| `renderer_macroquad` | macroquad 0.4+ sync renderer |
| `renderer_softbuffer` | softbuffer 0.4+ / winit 0.30+ CPU rasterizer |
| `renderer_terminal` | crossterm 0.28+ terminal cell renderer |

### Gotchas / deviations from clay.h (grepped from source `NOTE(port)`/doc comments)

- **Contexts are values, not globals.** No `Clay_GetCurrentContext`/`Clay_SetCurrentContext`
  equivalent — you own a `ClayContext` and pass it around; there is no thread-local state.
- **Pre-allocated, fixed memory, no arena.** `initialize()` sizes every `Vec` up front; capacity is
  never grown at runtime — exceeding it is a reportable `ErrorType`, not a realloc.
- **`RenderData` is a real Rust enum**, not a C union — each variant carries its own payload struct,
  so it's impossible to read the wrong payload for a command type.
- **Text lifetime (`'frame`).** `LayoutFrame::text` takes `&'frame str`; build format strings
  *before* the `ctx.layout(...)` closure runs, not inside it.
- **`usize` user-data tokens** replace every C `void*` (`ElementDeclaration::user_data`,
  `ImageElementConfig::image_data`, `CustomElementConfig::custom_data`, `TextElementConfig::user_data`,
  measure/scroll/on_hover callback `user_data` params). Store your real pointer/handle in a
  side table and pass its index/key as the token.
- **`on_hover` handlers take `&mut ClayContext` as their first parameter** (enhancement over C,
  whose handlers reach the context only through its implicit global) — invocation is deferred until
  after `set_pointer_state`'s hit-test DFS completes, which is observably equivalent to C's inline
  invocation but avoids a borrow-checker conflict.
- **`TransitionCallbackArguments::current` is stored by value**, not as a live pointer the handler
  mutates in place (`handler` takes `&mut TransitionCallbackArguments` instead) — Rust has no safe
  analogue for a pass-by-value struct containing a live out-pointer.
- **One-frame hover/hit-test lag** (see §4): `frame.hovered()`/`pointer_over()` during layout
  construction reflect the hit test computed against *last* frame's tree by the
  `set_pointer_state()` call earlier in this frame, not the tree currently being built.
  `ClayContext::hovered`'s own doc note references this same convention.
  Also note: `hovered()`/`on_hover` are both suppressed (return `false`/no-op) once
  `boolean_warnings.max_elements_exceeded` has tripped for the frame.
  `LayoutElementTreeNode::parent_moved_this_framed` — a field name kept **verbatim including the
  original C typo** (rule: port weird names faithfully).
- **`ClayContext` fields are all `pub(crate)`** — there is no public struct-literal construction or
  direct field access; everything goes through the documented methods above.
- **`no_simd` correctness, not just speed.** SIMD hashing (SSE2 on x86_64, NEON on aarch64) is
  documented in-source as relying on both ISAs being part of their platform's guaranteed baseline
  ABI; `no_simd` forces the scalar fallback path unconditionally.
- **`lib.rs`'s doc example references `ClayContext::element_count`/`render_command_count` accessors
  that do not exist** in the current source (only `get_max_element_count`/`set_max_element_count`
  and their measure-text-cache-word-count counterparts do) — treat that part of the crate-level doc
  comment as aspirational/stale, not an API contract.
- **`SizingAxis` default sentinel:** `Fit(min=0.0, max=0.0)` — `max == 0.0` on `Fit`/`Grow` means
  "unconstrained" to the layout engine (substituted with `f32::MAX` internally), but this struct
  itself never performs that substitution — reading `.max` directly on a fresh/default value gives
  you the raw `0.0`, not `f32::MAX`.
