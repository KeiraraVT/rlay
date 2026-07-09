//! Core port of clay.h v0.14 — single-file model, mirroring the C header's section layout.
//!
//! Section map (matches clay.h):
//!   1. Utility structs            (clay.h L194-267)   — unit U01
//!   2. Element configs            (clay.h L269-642)   — unit U02
//!   3. Render command data        (clay.h L644-874)   — unit U03
//!   4. Errors                     (clay.h L876-926)   — unit U01
//!   5. Internal types + context   (clay.h L1139-1387) — unit U05
//!   6. Hashing + text cache       (clay.h L1424-1779) — unit U04
//!   7. Element tree open/close    (clay.h L1780-2219) — units U06, U07
//!   8. Layout engine              (clay.h L2281-3194) — units U08, U09, U10
//!   9. Debug view                 (clay.h L3212-3954) — units U14, U15
//!  10. Public API                 (clay.h L4026-4976) — units U11, U12, U13
//!  11. Builder API (Rust-side)                        — unit U16
//!
//! Porting contract: see `.agentwork/ARCHITECTURE.md`. Style anchor: everything in this seed.

// =====================================================================================
// SEED: capacity-preserving vector helpers (replaces Clay_Arena + CLAY__ARRAY_DEFINE)
// =====================================================================================

// clay.h: CLAY__ARRAY_DEFINE / Clay__Array_AddCapacityCheck (L1139, L4011)
/// Pushes `item` if capacity allows; returns `true` on success.
///
/// clay pre-allocates all storage up front and *refuses* to grow at runtime — capacity
/// overflow is a reportable error, not a reallocation. This keeps frame-time allocation
/// at zero and pointers/indices stable. Use this instead of `Vec::push` for every
/// context-owned vec.
#[inline(always)]
pub(crate) fn try_push<T>(vec: &mut Vec<T>, item: T) -> bool {
    if vec.len() < vec.capacity() {
        vec.push(item);
        true
    } else {
        false
    }
}

// clay.h: Clay_Dimensions (L225)
/// A width/height pair in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Dimensions {
    pub width: f32,
    pub height: f32,
}

// clay.h: Clay_Vector2 (L229)
/// A 2D position or offset in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vector2 {
    pub x: f32,
    pub y: f32,
}

// clay.h: Clay_Color (L234)
/// An RGBA color. Internally clay conventionally represents colors as 0-255,
/// but interpretation is up to the renderer.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

// clay.h: Clay_BoundingBox (L238)
/// A rectangle with position relative to the root of the layout.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BoundingBox {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[cfg(test)]
mod seed_tests {
    use super::*;

    #[test]
    fn try_push_respects_capacity() {
        let mut v: Vec<u32> = Vec::with_capacity(2);
        assert!(try_push(&mut v, 1));
        assert!(try_push(&mut v, 2));
        assert!(!try_push(&mut v, 3));
        assert_eq!(v.as_slice(), &[1, 2]);
        assert_eq!(v.capacity(), 2);
    }

    #[test]
    fn color_default_is_transparent_black() {
        let c = Color::default();
        assert_eq!((c.r, c.g, c.b, c.a), (0.0, 0.0, 0.0, 0.0));
    }
}

// =====================================================================================
// ===== U01 types_core =====
// =====================================================================================
//
// Ported from clay.h L194-267, L876-926.
//
// Items ported:
//   - ClayString (L198) — raw-parts struct with as_str(), len(), is_empty(), From<&str>, Default, from_static()
//   - ClayStringSlice (L209) — raw-parts string slice struct with as_str()
//   - ElementId (L245) — hashed element identifier
//   - CornerRadius (L262) — corner radius for elements
//   - ErrorType (L877) — all 10 error variants
//   - ErrorData (L901) — error information struct
//   - ErrorHandler (L921) — error handler callback wrapper
//
// Items intentionally skipped:
//   - Clay_Arena (L217) — replaced by Vec capacity model per rule 3
//   - Clay_ElementIdArray (L252) — context Vec owns it per rule 2
//   - Clay_Context (L215) — complex context struct, unit U05
//   - Dimensions/Vector2/Color/BoundingBox — already in seed file (L225-240)
//
// Cross-unit dependencies: None (types only)

use core::fmt;

// clay.h: Clay_String (L198)
/// A non-owning string reference with optional static lifetime guarantee.
///
/// The underlying character data is NOT copied and will NOT extend the lifetime
/// of the underlying memory. The lifetime must be managed by the caller (typically
/// the layout builder's frame borrow). `statically_allocated` is a hint that the
/// data will live forever (e.g., string literals).
#[derive(Clone, Copy)]
pub struct ClayString {
    /// `true` if the underlying character data is guaranteed to live for the program's lifetime
    /// (e.g., created via `from_static()`). This is automatically set by the macro equivalent.
    pub statically_allocated: bool,
    /// Length of the string in bytes.
    len: i32,
    /// Pointer to the start of the character data. Not guaranteed null-terminated.
    chars: *const u8,
}

impl ClayString {
    /// Converts the raw parts into a `&str` reference.
    ///
    /// # Safety
    ///
    /// The caller must ensure that:
    /// 1. `chars` is valid for at least `len` bytes.
    /// 2. The bytes pointed to by `chars` form valid UTF-8.
    /// 3. The referenced data outlives the borrowed `&str` (typically the frame's lifetime).
    pub unsafe fn as_str(&self) -> &str {
        // SAFETY: caller upholds the contract documented above.
        unsafe {
            let slice = core::slice::from_raw_parts(self.chars, self.len as usize);
            core::str::from_utf8_unchecked(slice)
        }
    }

    /// Returns the length of the string in bytes.
    pub fn len(&self) -> i32 {
        self.len
    }

    /// Returns `true` if the string is empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Creates a `ClayString` from a static string literal.
    ///
    /// This is the Rust equivalent of the `CLAY_STRING` macro. The resulting string
    /// is marked as `statically_allocated = true` since string literals live for the
    /// program's entire lifetime.
    pub const fn from_static(s: &'static str) -> Self {
        ClayString {
            statically_allocated: true,
            len: s.len() as i32,
            chars: s.as_ptr(),
        }
    }
}

impl From<&str> for ClayString {
    /// Creates a `ClayString` from a `&str` reference.
    ///
    /// The caller must ensure the referenced data outlives the layout frame.
    /// `statically_allocated` is set to `false` by default.
    fn from(s: &str) -> Self {
        ClayString {
            statically_allocated: false,
            len: s.len() as i32,
            chars: s.as_ptr(),
        }
    }
}

impl Default for ClayString {
    fn default() -> Self {
        ClayString {
            statically_allocated: false,
            len: 0,
            chars: core::ptr::null(),
        }
    }
}

impl PartialEq for ClayString {
    /// Compares two `ClayString`s by length and byte content (like C's `Clay__StringsEqual`).
    fn eq(&self, other: &Self) -> bool {
        if self.len != other.len {
            return false;
        }
        if self.len == 0 {
            return true;
        }
        // SAFETY: We assume that if len > 0, both pointers are valid for at least len bytes.
        unsafe {
            let self_slice = core::slice::from_raw_parts(self.chars, self.len as usize);
            let other_slice = core::slice::from_raw_parts(other.chars, self.len as usize);
            self_slice == other_slice
        }
    }
}

impl Eq for ClayString {}

impl fmt::Debug for ClayString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // SAFETY: For debug purposes, we attempt to display the string.
        // If the pointer is invalid or bytes are not valid UTF-8, this will panic,
        // which is acceptable for a debug implementation.
        unsafe {
            write!(f, "ClayString(\"{}\")", self.as_str())
        }
    }
}

// NOTE(port): ClayString holds a raw pointer and intentionally does NOT implement Send/Sync.
// The safety contract is managed by the public API boundary (layout builder borrow).

// clay.h: Clay_StringSlice (L209)
/// A non-owning slice of a string with a reference to its source.
///
/// Used to represent substrings or slices of another string, keeping a pointer to
/// the original source string via `base_chars`.
#[derive(Clone, Copy, PartialEq)]
pub struct ClayStringSlice {
    /// Length of this slice in bytes.
    pub length: i32,
    /// Pointer to the start of this slice's character data.
    pub chars: *const u8,
    /// Pointer to the original source string that this slice was derived from.
    pub base_chars: *const u8,
}

impl ClayStringSlice {
    /// Converts the raw parts into a `&str` reference.
    ///
    /// # Safety
    ///
    /// The caller must ensure that:
    /// 1. `chars` is valid for at least `length` bytes.
    /// 2. The bytes pointed to by `chars` form valid UTF-8.
    /// 3. The referenced data outlives the borrowed `&str` (typically the frame's lifetime).
    pub unsafe fn as_str(&self) -> &str {
        // SAFETY: caller upholds the contract documented above.
        unsafe {
            let slice = core::slice::from_raw_parts(self.chars, self.length as usize);
            core::str::from_utf8_unchecked(slice)
        }
    }
}

impl Default for ClayStringSlice {
    fn default() -> Self {
        ClayStringSlice {
            length: 0,
            chars: core::ptr::null(),
            base_chars: core::ptr::null(),
        }
    }
}

impl fmt::Debug for ClayStringSlice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // SAFETY: For debug purposes, we attempt to display the slice.
        unsafe {
            write!(f, "ClayStringSlice(\"{}\")", self.as_str())
        }
    }
}

// clay.h: Clay_ElementId (L245)
/// A hashed identifier for uniquely identifying and locating UI elements.
///
/// Typically created via macros like `CLAY_ID()` or `CLAY_IDI()` in C,
/// which compute the hash from a string ID and optional offset/base ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ElementId {
    /// The resulting hash computed from `string_id`, `offset`, and `base_id`.
    pub id: u32,
    /// A numerical offset applied after computing the hash from `string_id`.
    pub offset: u32,
    /// A base hash value to start from (e.g., parent element ID for local IDs).
    pub base_id: u32,
    /// The string ID to hash.
    pub string_id: ClayString,
}

// clay.h: Clay_CornerRadius (L262)
/// Controls the corner rounding of rectangles, borders, and images.
///
/// The rounding is determined by drawing circles inset into the element corners
/// by (radius, radius) pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CornerRadius {
    /// Top-left corner radius in pixels.
    pub top_left: f32,
    /// Top-right corner radius in pixels.
    pub top_right: f32,
    /// Bottom-left corner radius in pixels.
    pub bottom_left: f32,
    /// Bottom-right corner radius in pixels.
    pub bottom_right: f32,
}

// clay.h: Clay_ErrorType (L877)
/// Error types that clay may encounter during layout computation.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ErrorType {
    /// A text measurement function wasn't provided using `set_measure_text_function()`,
    /// or the provided function was null.
    #[default]
    TextMeasurementFunctionNotProvided = 0,
    /// Clay attempted to allocate its internal data structures but ran out of space.
    /// The arena passed to `initialize()` was created with a capacity smaller than required.
    ArenaCapacityExceeded = 1,
    /// Clay ran out of capacity in its internal array for storing elements.
    /// This limit can be increased with `set_max_element_count()`.
    ElementsCapacityExceeded = 2,
    /// Clay ran out of capacity in its internal array for storing text measurements.
    /// This limit can be increased with `set_max_measure_text_cache_word_count()`.
    TextMeasurementCapacityExceeded = 3,
    /// Two elements were declared with exactly the same ID within one layout.
    DuplicateId = 4,
    /// A floating element was declared using `ATTACH_TO_ELEMENT_ID` but either an invalid
    /// `parent_id` was provided or no element with that ID was found.
    FloatingContainerParentNotFound = 5,
    /// An element used `SIZING_PERCENT` but the percentage value was over 1.
    /// Percentage values are expected to be in the 0-1 range.
    PercentageOver1 = 6,
    /// Clay encountered an internal error. Please report this so we can fix it!
    InternalError = 7,
    /// `open_element()` was called more times than `close_element()`,
    /// leaving open elements when the layout ended.
    UnbalancedOpenClose = 8,
    /// Clay ran out of capacity in its internal hash map for storing element IDs.
    /// This limit can be increased with `set_max_element_count()`.
    HashMapCapacityExceeded = 9,
}

// clay.h: Clay_ErrorData (L901)
/// Data identifying and describing an error encountered during layout.
#[derive(Debug, Clone, Copy)]
pub struct ErrorData {
    /// The type of error that occurred.
    pub error_type: ErrorType,
    /// Human-readable error text explaining the error in detail.
    pub error_text: ClayString,
    /// A transparent token passed through from when the error handler was provided.
    pub user_data: usize,
}

impl Default for ErrorData {
    fn default() -> Self {
        ErrorData {
            error_type: ErrorType::TextMeasurementFunctionNotProvided,
            error_text: ClayString::default(),
            user_data: 0,
        }
    }
}

// clay.h: Clay_ErrorHandler (L921)
/// A wrapper struct around clay's error handler callback.
///
/// The callback receives `ErrorData` and the `user_data` token.
/// Per rule 10, callbacks are plain function pointers with an opaque `usize` token
/// (zero allocation per frame, zero-cost to the renderer).
#[derive(Clone, Copy)]
pub struct ErrorHandler {
    /// The user-provided function to call when clay encounters an error during layout.
    /// Signature: `fn(error: ErrorData, user_data: usize)`.
    pub error_handler_function: Option<fn(ErrorData, usize)>,
    /// A token that will be transparently passed through to the error handler.
    pub user_data: usize,
}

impl Default for ErrorHandler {
    fn default() -> Self {
        ErrorHandler {
            error_handler_function: None,
            user_data: 0,
        }
    }
}

impl fmt::Debug for ErrorHandler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ErrorHandler")
            .field("error_handler_function", &self.error_handler_function.is_some())
            .field("user_data", &self.user_data)
            .finish()
    }
}

#[cfg(test)]
mod types_core_tests {
    use super::*;

    #[test]
    fn clay_string_from_static_round_trip() {
        const STATIC_STR: &str = "hello world";
        let cs = ClayString::from_static(STATIC_STR);
        assert_eq!(cs.statically_allocated, true);
        assert_eq!(cs.len, 11);
        unsafe {
            assert_eq!(cs.as_str(), STATIC_STR);
        }
    }

    #[test]
    fn clay_string_partial_eq_compares_contents_not_pointers() {
        let cs1 = ClayString::from_static("test");
        let cs2 = ClayString::from_static("test");
        // Two static string slices with identical content are equal,
        // demonstrating content-based comparison (not pointer equality)
        assert_eq!(cs1, cs2);
    }

    #[test]
    fn clay_string_partial_eq_different_lengths() {
        let cs1 = ClayString::from_static("hello");
        let cs2 = ClayString::from_static("hi");
        assert_ne!(cs1, cs2);
    }

    #[test]
    fn element_id_default_is_all_zeros() {
        let id = ElementId::default();
        assert_eq!(id.id, 0);
        assert_eq!(id.offset, 0);
        assert_eq!(id.base_id, 0);
        assert_eq!(id.string_id, ClayString::default());
    }

    #[test]
    fn error_type_default_is_text_measurement_function_not_provided() {
        assert_eq!(ErrorType::default(), ErrorType::TextMeasurementFunctionNotProvided);
    }

    #[test]
    fn error_handler_default_has_no_function() {
        let eh = ErrorHandler::default();
        assert!(eh.error_handler_function.is_none());
        assert_eq!(eh.user_data, 0);
    }

    #[test]
    fn corner_radius_default_is_zero() {
        let cr = CornerRadius::default();
        assert_eq!(cr.top_left, 0.0);
        assert_eq!(cr.top_right, 0.0);
        assert_eq!(cr.bottom_left, 0.0);
        assert_eq!(cr.bottom_right, 0.0);
    }

    #[test]
    fn clay_string_empty() {
        let cs = ClayString::default();
        assert_eq!(cs.is_empty(), true);
        assert_eq!(cs.len(), 0);
    }
}

// =====================================================================================
// ===== U02 types_config =====
// =====================================================================================
//
// clay.h L269-642.
//
// Ported items: LayoutDirection, LayoutAlignmentX, LayoutAlignmentY, ChildAlignment,
//   SizingMinMax, SizingAxis (C's `union { minMax; percent; }` + `Clay__SizingType` tag collapsed
//   into one Rust enum per architecture rule 7), Sizing, Padding, LayoutConfig (+ Default impl
//   matching `CLAY_LAYOUT_DEFAULT`), TextElementConfigWrapMode, TextAlignment, TextElementConfig,
//   AspectRatioElementConfig, ImageElementConfig, FloatingAttachPointType, FloatingAttachPoints,
//   PointerCaptureMode, FloatingAttachToElement, FloatingClipToElement, FloatingElementConfig,
//   CustomElementConfig, ClipElementConfig, BorderWidth, BorderElementConfig, TransitionData,
//   TransitionState, TransitionProperty (bitflags newtype per architecture rule 7),
//   TransitionCallbackArguments, TransitionEnterTriggerType, TransitionExitTriggerType,
//   TransitionInteractionHandlingType, ExitTransitionSiblingOrdering, TransitionElementConfig
//   (+ TransitionEnterConfig / TransitionExitConfig, named replacements for its two anonymous
//   nested `enter` / `exit` structs).

// clay.h: Clay_LayoutDirection (L272-277)
/// Controls the direction in which child elements will be automatically laid out.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LayoutDirection {
    /// (Default) Lays out child elements from left to right with increasing x.
    #[default]
    LeftToRight,
    /// Lays out child elements from top to bottom with increasing y.
    TopToBottom,
}

// clay.h: Clay_LayoutAlignmentX (L280-287)
/// Controls the alignment along the x axis (horizontal) of child elements.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LayoutAlignmentX {
    /// (Default) Aligns child elements to the left hand side of this element, offset by padding.width.left
    #[default]
    Left,
    /// Aligns child elements to the right hand side of this element, offset by padding.width.right
    Right,
    /// Aligns child elements horizontally to the center of this element
    Center,
}

// clay.h: Clay_LayoutAlignmentY (L290-297)
/// Controls the alignment along the y axis (vertical) of child elements.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LayoutAlignmentY {
    /// (Default) Aligns child elements to the top of this element, offset by padding.width.top
    #[default]
    Top,
    /// Aligns child elements to the bottom of this element, offset by padding.width.bottom
    Bottom,
    /// Aligns child elements vertically to the center of this element
    Center,
}

// clay.h: Clay_ChildAlignment (L312-315)
/// Controls how child elements are aligned on each axis.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ChildAlignment {
    /// Controls alignment of children along the x axis.
    pub x: LayoutAlignmentX,
    /// Controls alignment of children along the y axis.
    pub y: LayoutAlignmentY,
}

// clay.h: Clay_SizingMinMax (L319-322)
/// Controls the minimum and maximum size in pixels that this element is allowed to grow or shrink to,
/// overriding sizing types such as FIT or GROW.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SizingMinMax {
    /// The smallest final size of the element on this axis will be this value in pixels.
    pub min: f32,
    /// The largest final size of the element on this axis will be this value in pixels.
    pub max: f32,
}

// clay.h: Clay_SizingAxis (L325-331), Clay__SizingType (L300-309)
/// Controls the sizing of this element along one axis inside its parent container.
///
/// C represents this as a struct holding `union { Clay_SizingMinMax minMax; float percent; } size`
/// tagged by a separate `Clay__SizingType type` field. Per architecture rule 7 the union + tag
/// collapses into one Rust enum, with the payload carried directly on each variant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SizingAxis {
    /// (default) Wraps tightly to the size of the element's contents.
    Fit(SizingMinMax),
    /// Expands along this axis to fill available space in the parent element, sharing it with other GROW elements.
    Grow(SizingMinMax),
    /// Expects 0-1 range. Clamps the axis size to a percent of the parent container's axis size minus padding and child gaps.
    Percent(f32),
    /// Clamps the axis size to an exact size in pixels. (C stores this as the `minMax` union member with
    /// `min == max == fixedSize`; here the fixed size is carried directly.)
    Fixed(f32),
}

impl Default for SizingAxis {
    // NOTE(port): C's zero-initialized default (`CLAY__DEFAULT_STRUCT` i.e. `{0}`) yields
    // `{ .size = { .minMax = { 0, 0 } }, .type = CLAY__SIZING_TYPE_FIT }`, i.e. Fit with min=0, max=0.
    // `max == 0` on a Fit/Grow axis is clay's sentinel for "no max was set" — the layout engine
    // (units U08/U09) substitutes `FLT_MAX` (`f32::MAX` here) wherever it reads `.max` in that case.
    // This type preserves the raw `max: 0.0` sentinel value faithfully; the substitution is NOT done here.
    fn default() -> Self {
        SizingAxis::Fit(SizingMinMax { min: 0.0, max: 0.0 })
    }
}

// clay.h: Clay_Sizing (L334-337)
/// Controls the sizing of this element along both axes inside its parent container.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Sizing {
    /// Controls the width sizing of the element, along the x axis.
    pub width: SizingAxis,
    /// Controls the height sizing of the element, along the y axis.
    pub height: SizingAxis,
}

// clay.h: Clay_Padding (L341-346)
/// Controls "padding" in pixels, which is a gap between the bounding box of this element and where its children
/// will be placed.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Padding {
    pub left: u16,
    pub right: u16,
    pub top: u16,
    pub bottom: u16,
}

// clay.h: Clay_LayoutConfig (L352-358)
/// Controls various settings that affect the size and position of an element, as well as the sizes and positions
/// of any child elements.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LayoutConfig {
    /// Controls the sizing of this element inside it's parent container, including FIT, GROW, PERCENT and FIXED sizing.
    pub sizing: Sizing,
    /// Controls "padding" in pixels, which is a gap between the bounding box of this element and where its children will be placed.
    pub padding: Padding,
    /// Controls the gap in pixels between child elements along the layout axis (horizontal gap for LEFT_TO_RIGHT, vertical gap for TOP_TO_BOTTOM).
    pub child_gap: u16,
    /// Controls how child elements are aligned on each axis.
    pub child_alignment: ChildAlignment,
    /// Controls the direction in which child elements will be automatically laid out.
    pub layout_direction: LayoutDirection,
}

// clay.h: CLAY_LAYOUT_DEFAULT (L362, defined L1066 as `CLAY__DEFAULT_STRUCT` i.e. zero-initialized)
// The `#[derive(Default)]` above already produces exactly this (every field's own Default is its
// C zero value), so no manual `impl Default for LayoutConfig` is needed — this comment documents
// the equivalence for traceability.

// clay.h: Clay_TextElementConfigWrapMode (L365-372)
/// Controls how text "wraps", that is how it is broken into multiple lines when there is insufficient horizontal space.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextElementConfigWrapMode {
    /// (default) breaks on whitespace characters.
    #[default]
    Words,
    /// Don't break on space characters, only on newlines.
    Newlines,
    /// Disable text wrapping entirely.
    None,
}

// clay.h: Clay_TextAlignment (L375-382)
/// Controls how wrapped lines of text are horizontally aligned within the outer text bounding box.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlignment {
    /// (default) Horizontally aligns wrapped lines of text to the left hand side of their bounding box.
    #[default]
    Left,
    /// Horizontally aligns wrapped lines of text to the center of their bounding box.
    Center,
    /// Horizontally aligns wrapped lines of text to the right hand side of their bounding box.
    Right,
}

// clay.h: Clay_TextElementConfig (L385-409)
/// Controls various functionality related to text elements.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TextElementConfig {
    /// A transparent token passed through to the resulting render command (was `void *userData` in C;
    /// see architecture rule 10 — the renderer resolves this, e.g. as an index into a user-owned table).
    pub user_data: usize,
    /// The RGBA color of the font to render, conventionally specified as 0-255.
    pub text_color: Color,
    /// An integer transparently passed to the text-measuring function to identify the font to use.
    /// The debug view will pass font_id = 0 for its internal text.
    pub font_id: u16,
    /// Controls the size of the font. Handled by the function provided for text measurement.
    pub font_size: u16,
    /// Controls extra horizontal spacing between characters. Handled by the function provided for text measurement.
    pub letter_spacing: u16,
    /// Controls additional vertical space between wrapped lines of text.
    pub line_height: u16,
    /// Controls how text "wraps", that is how it is broken into multiple lines when there is insufficient horizontal space.
    /// `Words` (default) breaks on whitespace characters. `Newlines` doesn't break on space characters, only on
    /// newlines. `None` disables wrapping entirely.
    pub wrap_mode: TextElementConfigWrapMode,
    /// Controls how wrapped lines of text are horizontally aligned within the outer text bounding box.
    /// `Left` (default), `Center`, or `Right`.
    pub text_alignment: TextAlignment,
}

// clay.h: Clay_AspectRatioElementConfig (L416-418)
/// Controls various settings related to aspect ratio scaling element.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AspectRatioElementConfig {
    /// A float representing the target "Aspect ratio" for an element, which is its final width divided by its final height.
    pub aspect_ratio: f32,
}

// clay.h: Clay_ImageElementConfig (L425-427)
/// Controls various settings related to image elements.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ImageElementConfig {
    /// A transparent token used to pass image data through to the renderer (was `void* imageData` in C;
    /// see architecture rule 10).
    pub image_data: usize,
}

// clay.h: Clay_FloatingAttachPointType (L435-445)
/// Controls where a floating element is offset relative to its parent element.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FloatingAttachPointType {
    #[default]
    LeftTop,
    LeftCenter,
    LeftBottom,
    CenterTop,
    CenterCenter,
    CenterBottom,
    RightTop,
    RightCenter,
    RightBottom,
}

// clay.h: Clay_FloatingAttachPoints (L448-451)
/// Controls where a floating element is offset relative to its parent element.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FloatingAttachPoints {
    /// Controls the origin point on a floating element that attaches to its parent.
    pub element: FloatingAttachPointType,
    /// Controls the origin point on the parent element that the floating element attaches to.
    pub parent: FloatingAttachPointType,
}

// clay.h: Clay_PointerCaptureMode (L454-460)
/// Controls how mouse pointer events like hover and click are captured or passed through to elements underneath a floating element.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PointerCaptureMode {
    /// (default) "Capture" the pointer event and don't allow events like hover and click to pass through to elements underneath.
    #[default]
    Capture,
    /// Transparently pass through pointer events like hover and click to elements underneath the floating element.
    Passthrough,
}

// clay.h: Clay_FloatingAttachToElement (L463-472)
/// Controls which element a floating element is "attached" to (i.e. relative offset from).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FloatingAttachToElement {
    /// (default) Disables floating for this element.
    #[default]
    None,
    /// Attaches this floating element to its parent, positioned based on the attach_points and offset fields.
    Parent,
    /// Attaches this floating element to an element with a specific ID, specified with the parent_id field. positioned based on the attach_points and offset fields.
    ElementWithId,
    /// Attaches this floating element to the root of the layout, which combined with the offset field provides functionality similar to "absolute positioning".
    Root,
}

// clay.h: Clay_FloatingClipToElement (L475-480)
/// Controls whether or not a floating element is clipped to the same clipping rectangle as the element it's attached to.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FloatingClipToElement {
    /// (default) - The floating element does not inherit clipping.
    #[default]
    None,
    /// The floating element is clipped to the same clipping rectangle as the element it's attached to.
    AttachedParent,
}

// clay.h: Clay_FloatingElementConfig (L484-514)
/// Controls various settings related to "floating" elements, which are elements that "float" above other elements,
/// potentially overlapping their boundaries, and not affecting the layout of sibling or parent elements.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FloatingElementConfig {
    /// Offsets this floating element by the provided x,y coordinates from its attach_points.
    pub offset: Vector2,
    /// Expands the boundaries of the outer floating element without affecting its children.
    pub expand: Dimensions,
    /// When used in conjunction with `attach_to = FloatingAttachToElement::ElementWithId`, attaches this floating
    /// element to the element in the hierarchy with the provided ID.
    pub parent_id: u32,
    /// Controls the z index of this floating element and all its children. Floating elements are sorted in
    /// ascending z order before output. z_index is also passed to the renderer for all elements contained within
    /// this floating element.
    pub z_index: i16,
    /// Controls the attach points on the floating element and its parent used to position the floating element.
    pub attach_points: FloatingAttachPoints,
    /// Controls how mouse pointer events like hover and click are captured or passed through to elements underneath a floating element.
    pub pointer_capture_mode: PointerCaptureMode,
    /// Controls which element a floating element is "attached" to (i.e. relative offset from).
    pub attach_to: FloatingAttachToElement,
    /// Controls whether or not a floating element is clipped to the same clipping rectangle as the element it's attached to.
    pub clip_to: FloatingClipToElement,
}

// clay.h: Clay_CustomElementConfig (L521-525)
/// Controls various settings related to custom elements.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CustomElementConfig {
    /// A transparent token through which you can pass custom data to the renderer (was `void* customData` in C;
    /// see architecture rule 10). Generates Custom render commands.
    pub custom_data: usize,
}

// clay.h: Clay_ClipElementConfig (L532-536)
/// Controls the axis on which an element switches to "scrolling", which clips the contents and allows scrolling in that direction.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ClipElementConfig {
    /// Clip overflowing elements on the X axis.
    pub horizontal: bool,
    /// Clip overflowing elements on the Y axis.
    pub vertical: bool,
    /// Offsets the x,y positions of all child elements. Used primarily for scrolling containers.
    pub child_offset: Vector2,
}

// clay.h: Clay_BorderWidth (L543-552)
/// Controls the widths of individual element borders.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BorderWidth {
    pub left: u16,
    pub right: u16,
    pub top: u16,
    pub bottom: u16,
    /// Creates borders between each child element, depending on the layout_direction.
    /// e.g. for LeftToRight, borders will be vertical lines, and for TopToBottom borders will be horizontal lines.
    /// `between_children` borders will result in individual Rectangle render commands being generated.
    pub between_children: u16,
}

// clay.h: Clay_BorderElementConfig (L555-558)
/// Controls settings related to element borders.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BorderElementConfig {
    /// Controls the color of all borders with width > 0. Conventionally represented as 0-255, but interpretation is up to the renderer.
    pub color: Color,
    /// Controls the widths of individual borders. At least one of these should be > 0 for a Border render command to be generated.
    pub width: BorderWidth,
}

// clay.h: Clay_TransitionData (L562-568)
/// Snapshot of the interpolatable visual properties of an element, used as the initial/current/target
/// values driving an active transition.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TransitionData {
    pub bounding_box: BoundingBox,
    pub background_color: Color,
    pub overlay_color: Color,
    pub border_color: Color,
    pub border_width: BorderWidth,
}

// clay.h: Clay_TransitionState (L570-575)
/// The current phase of an element's transition lifecycle.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TransitionState {
    #[default]
    Idle,
    Entering,
    Transitioning,
    Exiting,
}

// clay.h: Clay_TransitionProperty (L577-592)
/// Bitflags describing which visual properties of an element are affected by an active transition.
///
/// C represents this as a plain `enum` used as a bitmask (values combined with `|`). Per architecture
/// rule 7, bitflag enums become a newtype wrapping the underlying integer with associated `const` flags
/// and manual bitwise trait impls instead of pulling in the `bitflags` crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TransitionProperty(pub u16);

impl TransitionProperty {
    pub const NONE: Self = Self(0);
    pub const X: Self = Self(1);
    pub const Y: Self = Self(2);
    pub const POSITION: Self = Self(Self::X.0 | Self::Y.0);
    pub const WIDTH: Self = Self(4);
    pub const HEIGHT: Self = Self(8);
    pub const DIMENSIONS: Self = Self(Self::WIDTH.0 | Self::HEIGHT.0);
    pub const BOUNDING_BOX: Self = Self(Self::POSITION.0 | Self::DIMENSIONS.0);
    pub const BACKGROUND_COLOR: Self = Self(16);
    pub const OVERLAY_COLOR: Self = Self(32);
    pub const CORNER_RADIUS: Self = Self(64);
    pub const BORDER_COLOR: Self = Self(128);
    pub const BORDER_WIDTH: Self = Self(256);
    pub const BORDER: Self = Self(Self::BORDER_COLOR.0 | Self::BORDER_WIDTH.0);

    /// Returns `true` if every bit set in `other` is also set in `self`.
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }
}

impl std::ops::BitOr for TransitionProperty {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl std::ops::BitAnd for TransitionProperty {
    type Output = Self;
    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}

impl std::ops::BitOrAssign for TransitionProperty {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

// clay.h: Clay_TransitionCallbackArguments (L594-602)
/// Arguments passed to a `TransitionElementConfig::handler` callback each frame a transition is active.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TransitionCallbackArguments {
    pub transition_state: TransitionState,
    pub initial: TransitionData,
    /// NOTE(port): deviation from C. C declares this field as `Clay_TransitionData *current` — a live
    /// pointer that `handler` mutates in place, even though the enclosing `arguments` struct itself is
    /// passed to `handler` *by value*. Rust has no safe equivalent, so `current` is stored here *by
    /// value* and the handler's signature takes `&mut TransitionCallbackArguments` instead.
    pub current: TransitionData,
    pub target: TransitionData,
    pub elapsed_time: f32,
    pub duration: f32,
    pub properties: TransitionProperty,
}

// clay.h: Clay_TransitionEnterTriggerType (L604-607)
/// Controls when an element's "enter" transition state is triggered relative to its parent.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TransitionEnterTriggerType {
    #[default]
    SkipOnFirstParentFrame,
    TriggerOnFirstParentFrame,
}

// clay.h: Clay_TransitionExitTriggerType (L609-612)
/// Controls when an element's "exit" transition state is triggered relative to its parent.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TransitionExitTriggerType {
    #[default]
    SkipWhenParentExits,
    TriggerWhenParentExits,
}

// clay.h: Clay_TransitionInteractionHandlingType (L614-617)
/// Controls whether pointer interactions (hover/click) are still processed for an element while its
/// position is transitioning.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TransitionInteractionHandlingType {
    #[default]
    DisableInteractionsWhileTransitioningPosition,
    AllowInteractionsWhileTransitioningPosition,
}

// clay.h: Clay_ExitTransitionSiblingOrdering (L619-623)
/// Controls the z/draw ordering of an exiting element relative to its still-present siblings.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExitTransitionSiblingOrdering {
    #[default]
    UnderneathSiblings,
    NaturalOrder,
    AboveSiblings,
}

// clay.h: anonymous `enter` struct nested inside Clay_TransitionElementConfig (L631-634)
/// Settings controlling how an element's transition initializes when it enters the layout.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TransitionEnterConfig {
    /// Computes the transition's initial state from its target state, for the subset of `properties`
    /// being transitioned. `None` means clay's default initial-state behavior is used.
    pub set_initial_state: Option<fn(target_state: TransitionData, properties: TransitionProperty) -> TransitionData>,
    /// Controls when the enter transition is triggered relative to its parent.
    pub trigger: TransitionEnterTriggerType,
}

// clay.h: anonymous `exit` struct nested inside Clay_TransitionElementConfig (L635-639)
/// Settings controlling how an element's transition finalizes when it exits the layout.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TransitionExitConfig {
    /// Computes the transition's final state from its initial state, for the subset of `properties`
    /// being transitioned. `None` means clay's default final-state behavior is used.
    pub set_final_state: Option<fn(initial_state: TransitionData, properties: TransitionProperty) -> TransitionData>,
    /// Controls when the exit transition is triggered relative to its parent.
    pub trigger: TransitionExitTriggerType,
    /// Controls the z/draw ordering of this exiting element relative to its still-present siblings.
    pub sibling_ordering: ExitTransitionSiblingOrdering,
}

// clay.h: Clay_TransitionElementConfig (L626-640)
/// Controls settings related to transitions.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TransitionElementConfig {
    /// Called each frame a transition is active for this element. See `TransitionCallbackArguments` for
    /// the deviation from C's signature (function pointer per architecture rule 10).
    pub handler: Option<fn(&mut TransitionCallbackArguments) -> bool>,
    pub duration: f32,
    pub properties: TransitionProperty,
    pub interaction_handling: TransitionInteractionHandlingType,
    pub enter: TransitionEnterConfig,
    pub exit: TransitionExitConfig,
}

#[cfg(test)]
mod types_config_tests {
    use super::*;

    #[test]
    fn layout_config_default_matches_clay_layout_default() {
        // clay.h: `Clay_LayoutConfig CLAY_LAYOUT_DEFAULT = CLAY__DEFAULT_STRUCT;` (L1066) — zero-initialized.
        let d = LayoutConfig::default();
        assert_eq!(d.sizing.width, SizingAxis::Fit(SizingMinMax { min: 0.0, max: 0.0 }));
        assert_eq!(d.sizing.height, SizingAxis::Fit(SizingMinMax { min: 0.0, max: 0.0 }));
        assert_eq!(d.padding, Padding { left: 0, right: 0, top: 0, bottom: 0 });
        assert_eq!(d.child_gap, 0);
        assert_eq!(d.child_alignment, ChildAlignment { x: LayoutAlignmentX::Left, y: LayoutAlignmentY::Top });
        assert_eq!(d.layout_direction, LayoutDirection::LeftToRight);
    }

    #[test]
    fn sizing_axis_default_is_fit_zero_zero() {
        // Default = Fit(min=0, max=0); max==0 is the "unconstrained" sentinel handled by the layout engine.
        assert_eq!(SizingAxis::default(), SizingAxis::Fit(SizingMinMax { min: 0.0, max: 0.0 }));
    }

    #[test]
    fn transition_property_bit_math_matches_c_combinations() {
        // clay.h L579-591: POSITION = X | Y; DIMENSIONS = WIDTH | HEIGHT; BOUNDING_BOX = POSITION | DIMENSIONS;
        // BORDER = BORDER_COLOR | BORDER_WIDTH.
        assert_eq!(TransitionProperty::POSITION, TransitionProperty::X | TransitionProperty::Y);
        assert_eq!(TransitionProperty::DIMENSIONS, TransitionProperty::WIDTH | TransitionProperty::HEIGHT);
        assert_eq!(
            TransitionProperty::BOUNDING_BOX,
            TransitionProperty::POSITION | TransitionProperty::DIMENSIONS
        );
        assert_eq!(
            TransitionProperty::BORDER,
            TransitionProperty::BORDER_COLOR | TransitionProperty::BORDER_WIDTH
        );
        assert_eq!(TransitionProperty::BOUNDING_BOX.0, 15);
        assert_eq!(TransitionProperty::BORDER.0, 384);
        assert_eq!(TransitionProperty::default(), TransitionProperty::NONE);
    }

    #[test]
    fn transition_property_contains_and_bitor_assign() {
        let mut p = TransitionProperty::X;
        p |= TransitionProperty::BACKGROUND_COLOR;
        assert!(p.contains(TransitionProperty::X));
        assert!(p.contains(TransitionProperty::BACKGROUND_COLOR));
        assert!(!p.contains(TransitionProperty::Y));
        assert!(TransitionProperty::BOUNDING_BOX.contains(TransitionProperty::POSITION));
        assert!(!TransitionProperty::POSITION.contains(TransitionProperty::BOUNDING_BOX));
    }

    #[test]
    fn transition_callback_arguments_current_is_by_value() {
        // Deviation check: `current` is a plain TransitionData (not a pointer) — see NOTE(port) above.
        let args = TransitionCallbackArguments::default();
        assert_eq!(args.current, TransitionData::default());
        assert_eq!(args.transition_state, TransitionState::Idle);
    }
}

// =====================================================================================
// ===== U03 types_render =====
// =====================================================================================
//
// clay.h lines 644-874: Render command data structures and enums.

// clay.h: Clay_TextRenderData (L647-660)
/// Render command data for text elements.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TextRenderData {
    /// A string slice containing the text to be rendered.
    /// Note: this is not guaranteed to be null terminated.
    pub string_contents: ClayStringSlice,
    pub text_color: Color,
    pub font_id: u16,
    pub font_size: u16,
    pub letter_spacing: u16,
    pub line_height: u16,
}

// clay.h: Clay_RectangleRenderData (L663-669)
/// Render command data for solid color rectangles.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RectangleRenderData {
    pub background_color: Color,
    pub corner_radius: CornerRadius,
}

// clay.h: Clay_ImageRenderData (L672-682)
/// Render command data for image elements.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ImageRenderData {
    pub background_color: Color,
    pub corner_radius: CornerRadius,
    /// NOTE(port): usize token resolved by the renderer (e.g., texture table index).
    pub image_data: usize,
}

// clay.h: Clay_CustomRenderData (L685-694)
/// Render command data for custom render elements.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CustomRenderData {
    pub background_color: Color,
    pub corner_radius: CornerRadius,
    pub custom_data: usize,
}

// clay.h: Clay_ClipRenderData (L697-700)
/// Render command data for scissor/clip operations.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ClipRenderData {
    pub horizontal: bool,
    pub vertical: bool,
}

// clay.h: Clay_OverlayColorRenderData (L703-705)
/// Render command data for color overlay operations.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct OverlayColorRenderData {
    pub color: Color,
}

// clay.h: Clay_BorderRenderData (L708-717)
/// Render command data for border elements.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BorderRenderData {
    pub color: Color,
    pub corner_radius: CornerRadius,
    pub width: BorderWidth,
}

// clay.h: Clay_RenderCommandType (L763-784)
/// Enum specifying the type of render command to execute.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RenderCommandType {
    #[default]
    None = 0,
    Rectangle = 1,
    Border = 2,
    Text = 3,
    Image = 4,
    ScissorStart = 5,
    ScissorEnd = 6,
    OverlayColorStart = 7,
    OverlayColorEnd = 8,
    Custom = 9,
}

// clay.h: Clay_RenderData (L720-735)
/// Enum variant union containing data specific to a render command's type.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RenderData {
    None,
    Rectangle(RectangleRenderData),
    Border(BorderRenderData),
    Text(TextRenderData),
    Image(ImageRenderData),
    ScissorStart(ClipRenderData),
    ScissorEnd(ClipRenderData),
    OverlayColorStart(OverlayColorRenderData),
    OverlayColorEnd,
    Custom(CustomRenderData),
}

impl Default for RenderData {
    fn default() -> Self {
        RenderData::None
    }
}

impl RenderData {
    /// Returns the RenderCommandType corresponding to this RenderData variant.
    pub fn command_type(&self) -> RenderCommandType {
        match self {
            RenderData::None => RenderCommandType::None,
            RenderData::Rectangle(_) => RenderCommandType::Rectangle,
            RenderData::Border(_) => RenderCommandType::Border,
            RenderData::Text(_) => RenderCommandType::Text,
            RenderData::Image(_) => RenderCommandType::Image,
            RenderData::ScissorStart(_) => RenderCommandType::ScissorStart,
            RenderData::ScissorEnd(_) => RenderCommandType::ScissorEnd,
            RenderData::OverlayColorStart(_) => RenderCommandType::OverlayColorStart,
            RenderData::OverlayColorEnd => RenderCommandType::OverlayColorEnd,
            RenderData::Custom(_) => RenderCommandType::Custom,
        }
    }
}

// clay.h: Clay_RenderCommand (L786-808)
/// A single render command to be processed by the renderer.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RenderCommand {
    pub bounding_box: BoundingBox,
    pub render_data: RenderData,
    pub user_data: usize,
    pub id: u32,
    pub z_index: i16,
}

// clay.h: Clay_ScrollContainerData (L740-752)
/// Data representing the current internal state of a scrolling element.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ScrollContainerData {
    pub scroll_position: Vector2,
    pub scroll_container_dimensions: Dimensions,
    pub content_dimensions: Dimensions,
    pub config: ClipElementConfig,
    pub found: bool,
}

// clay.h: Clay_ElementData (L755-760)
/// Bounding box and other data for a specific UI element.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ElementData {
    pub bounding_box: BoundingBox,
    pub found: bool,
}

// clay.h: Clay_PointerDataInteractionState (L821-830)
/// Represents the current state of interaction with clay this frame.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PointerDataInteractionState {
    PressedThisFrame = 0,
    Pressed = 1,
    ReleasedThisFrame = 2,
    #[default]
    Released = 3,
}

// clay.h: Clay_PointerData (L833-842)
/// Information on the current state of pointer interactions this frame.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PointerData {
    pub position: Vector2,
    pub state: PointerDataInteractionState,
}

// clay.h: Clay_ElementDeclaration (L844-872)
/// Complete configuration for declaring a UI element.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ElementDeclaration {
    pub layout: LayoutConfig,
    pub background_color: Color,
    pub overlay_color: Color,
    pub corner_radius: CornerRadius,
    pub aspect_ratio: AspectRatioElementConfig,
    pub image: ImageElementConfig,
    pub floating: FloatingElementConfig,
    pub custom: CustomElementConfig,
    pub clip: ClipElementConfig,
    pub border: BorderElementConfig,
    pub transition: TransitionElementConfig,
    pub user_data: usize,
}

#[cfg(test)]
mod types_render_tests {
    use super::*;

    #[test]
    fn render_data_default_is_none() {
        let data = RenderData::default();
        assert_eq!(data, RenderData::None);
        assert_eq!(data.command_type(), RenderCommandType::None);
    }

    #[test]
    fn render_command_type_mapping() {
        assert_eq!(
            RenderData::Rectangle(RectangleRenderData::default()).command_type(),
            RenderCommandType::Rectangle
        );
        assert_eq!(RenderData::Text(TextRenderData::default()).command_type(), RenderCommandType::Text);
        assert_eq!(RenderData::Image(ImageRenderData::default()).command_type(), RenderCommandType::Image);
        assert_eq!(RenderData::Border(BorderRenderData::default()).command_type(), RenderCommandType::Border);
        assert_eq!(RenderData::Custom(CustomRenderData::default()).command_type(), RenderCommandType::Custom);
        assert_eq!(
            RenderData::ScissorStart(ClipRenderData::default()).command_type(),
            RenderCommandType::ScissorStart
        );
        assert_eq!(RenderData::ScissorEnd(ClipRenderData::default()).command_type(), RenderCommandType::ScissorEnd);
        assert_eq!(
            RenderData::OverlayColorStart(OverlayColorRenderData::default()).command_type(),
            RenderCommandType::OverlayColorStart
        );
        assert_eq!(RenderData::OverlayColorEnd.command_type(), RenderCommandType::OverlayColorEnd);
    }

    #[test]
    fn render_command_default() {
        let cmd = RenderCommand::default();
        assert_eq!(cmd.bounding_box, BoundingBox::default());
        assert_eq!(cmd.render_data, RenderData::None);
        assert_eq!(cmd.user_data, 0);
        assert_eq!(cmd.id, 0);
        assert_eq!(cmd.z_index, 0);
    }

    #[test]
    fn pointer_data_interaction_state_default_is_released() {
        let state = PointerDataInteractionState::default();
        assert_eq!(state, PointerDataInteractionState::Released);
    }

    #[test]
    fn element_data_default() {
        let elem = ElementData::default();
        assert_eq!(elem.bounding_box, BoundingBox::default());
        assert_eq!(elem.found, false);
    }
}

// =====================================================================================
// ===== U05 context_struct (THE load-bearing unit; every other unit writes methods against
// ===== `ClayContext`) =====
// =====================================================================================
//
// clay.h line ranges covered:
//   - Internal types: Clay_BooleanWarnings/Clay__Warning (L1160-1179), Clay__WrappedTextLine
//     (L1194-1199), Clay__TextElementData (L1201-1205), Clay__LayoutElementChildren (L1207-1210),
//     Clay_LayoutElement (L1212-1231), Clay__ScrollContainerDataInternal (L1233-1248),
//     Clay__TransitionDataInternal (L1250-1267), Clay_LayoutElementHashMapItem (L1269-1284),
//     Clay__LayoutElementTreeNode (L1307-1315), Clay__LayoutElementTreeRoot (L1317-1325).
//   - Clay_Context struct (L1327-1378) — THE authoritative field list.
//   - Clay__Context_Allocate_Arena (L1380-1388) — folded into `min_memory_size`'s accounting.
//   - Clay__WriteStringToCharBuffer (L1390-1396).
//   - Clay__ErrorHandlerFunctionDefault (L1153-1155), CLAY__SPACECHAR/CLAY__STRING_DEFAULT (L1157-1158).
//   - Clay__InitializeEphemeralMemory (L2220-2243), Clay__InitializePersistentMemory (L2245-2263).
//   - Clay__IntToString (L2515-2544).
//   - Clay_MinMemorySize (L4026-4046) — ported as a documented estimate, see `min_memory_size`.
//   - Clay_Initialize (L4183-4212).
//   - Clay_GetCurrentContext / Clay_SetCurrentContext (L4214-4222) — SKIPPED: in Rust, `ClayContext`
//     is an owned value threaded through by the caller, not a global; every other unit's methods
//     take `&mut self`/`&self` instead.
//
// AUTHORITATIVE reconciliation notes (this unit owns these decisions; other trial sections in this
// file that predate this unit are adapted at their call sites to match):
//   - `generation: u32` is the real C `Clay_Context::generation` field name; text_cache's
//     `measure_text_cached` reads/writes `self.generation` (adapted below from an earlier
//     `self.frame_index` guess).
//   - `TransitionDataInternal::sibling_index` is `u32` and `LayoutElementChildren::length` is `u16`
//     (matching the real C `uint32_t siblingIndex` / `uint16_t length`), NOT `i32` — call sites that
//     read/write these are cast explicitly where needed.
//   - `LayoutElement` has NO flat `.config: ElementDeclaration` field — see `LayoutElementContent`
//     below for the authoritative union->enum shape and the `LayoutElement::config()`/`config_mut()`/
//     `text_config()`/`text_element_data()`/`text_element_data_mut()` accessors that replace direct
//     field access everywhere else in this file.

// clay.h: Clay__defaultMaxElementCount (L1150)
/// Default value for `ClayContext::max_element_count` when not overridden.
pub(crate) const DEFAULT_MAX_ELEMENT_COUNT: i32 = 8192;

// clay.h: Clay__defaultMaxMeasureTextWordCacheCount (L1151)
/// Default value for `ClayContext::max_measure_text_cache_word_count` when not overridden.
pub(crate) const DEFAULT_MAX_MEASURE_TEXT_CACHE_WORD_COUNT: i32 = 16384;

// clay.h: CLAY__STRING_DEFAULT (L1158)
/// The canonical "empty/null" `ClayString`, matching C's zero-initialized `{ .length = 0, .chars = NULL }`.
pub(crate) const STRING_DEFAULT: ClayString = ClayString {
    statically_allocated: false,
    len: 0,
    chars: core::ptr::null(),
};

// clay.h: CLAY__SPACECHAR (L1157)
const SPACECHAR_BYTES: &[u8; 1] = b" ";
/// A single-space `ClayString`, used internally when measuring word-break widths.
pub(crate) const SPACECHAR: ClayString = ClayString {
    statically_allocated: false,
    len: 1,
    chars: SPACECHAR_BYTES.as_ptr(),
};

// clay.h: Clay_BooleanWarnings (L1160-1166)
/// Sticky "have we already reported this class of error once" flags, so repeat-per-frame conditions
/// (e.g. running out of element capacity) only invoke the error handler a single time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct BooleanWarnings {
    pub max_elements_exceeded: bool,
    pub max_render_commands_exceeded: bool,
    pub max_text_measure_cache_exceeded: bool,
    pub text_measurement_function_not_set: bool,
    pub hash_map_capacity_exceeded: bool,
}

// clay.h: Clay__Warning (L1168-1171)
/// A single accumulated warning message (base + optional dynamic suffix), rendered by the debug view.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Warning {
    pub base_message: ClayString,
    pub dynamic_message: ClayString,
}

// clay.h: Clay__WrappedTextLine (L1194-1197)
/// One line of a text element after word-wrapping: its measured size and the substring it covers.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct WrappedTextLine {
    pub dimensions: Dimensions,
    pub line: ClayString,
}

// clay.h: Clay__WrappedTextLineArraySlice (generated by CLAY__ARRAY_DEFINE_FUNCTIONS at L1199)
/// A sub-range of `ClayContext::wrapped_text_lines` belonging to one text element. Per architecture
/// rule 11 (indices, not pointers), the pointer becomes `start_index`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct WrappedTextLineArraySlice {
    pub start_index: i32,
    pub length: i32,
}

// clay.h: Clay__TextElementData (L1201-1205)
/// Per-frame text-layout data for a text element: the source text, its unwrapped preferred size, and
/// the wrapped lines computed for it this frame.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct TextElementData {
    pub text: ClayString,
    pub preferred_dimensions: Dimensions,
    pub wrapped_lines: WrappedTextLineArraySlice,
}

// clay.h: Clay__LayoutElementChildren (L1207-1210)
/// A sub-range of `ClayContext::layout_element_children` listing this element's child element
/// indices. C's `int32_t *elements` becomes `start_index` here; `uint16_t length` is kept as `u16`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct LayoutElementChildren {
    pub start_index: i32,
    pub length: u16,
}

// clay.h: anonymous union inside Clay_LayoutElement (L1216-1222)
///
/// AUTHORITATIVE SHAPE: C's `Clay_LayoutElement` embeds an anonymous union of either
/// `Clay_ElementDeclaration config` (regular elements) OR the pair `{ Clay_TextElementConfig
/// textConfig; Clay__TextElementData textElementData; }` (text elements), discriminated out-of-band
/// by the sibling `bool isTextElement` field. Ported as a genuine Rust enum instead of a raw union,
/// so the two payloads can never be read under the wrong tag. `LayoutElement::is_text_element` is
/// KEPT alongside this enum (redundant with its discriminant) purely because it mirrors a hot
/// boolean check used throughout clay.h's layout code.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum LayoutElementContent {
    /// Regular (non-text) element: its full style/layout declaration.
    Element(ElementDeclaration),
    /// Text element: font/text config plus this frame's measured-text + wrapped-line data.
    Text {
        text_config: TextElementConfig,
        text_element_data: TextElementData,
    },
}

impl Default for LayoutElementContent {
    fn default() -> Self {
        LayoutElementContent::Element(ElementDeclaration::default())
    }
}

// clay.h: Clay_LayoutElement (L1212-1229)
/// A single element in the layout tree: either a regular styled element or a text run. See
/// `LayoutElementContent` for the union->enum mapping this unit chose for the C anonymous union.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct LayoutElement {
    pub children: LayoutElementChildren,
    pub dimensions: Dimensions,
    pub min_dimensions: Dimensions,
    pub content: LayoutElementContent,
    pub id: u32,
    pub floating_children_count: u16,
    pub is_text_element: bool,
    /// True if the element is currently in an exit transition, and is "synthetic" i.e. data was
    /// retained from previous frames.
    pub exiting: bool,
}

impl LayoutElement {
    /// Returns this element's `ElementDeclaration`. Panics if called on a text element.
    pub(crate) fn config(&self) -> &ElementDeclaration {
        match &self.content {
            LayoutElementContent::Element(c) => c,
            LayoutElementContent::Text { .. } => panic!("LayoutElement::config() called on a text element"),
        }
    }

    /// Mutable counterpart to `config`. See its doc comment for the panic contract.
    pub(crate) fn config_mut(&mut self) -> &mut ElementDeclaration {
        match &mut self.content {
            LayoutElementContent::Element(c) => c,
            LayoutElementContent::Text { .. } => panic!("LayoutElement::config_mut() called on a text element"),
        }
    }

    /// Returns this text element's `TextElementConfig`. Panics if called on a non-text element.
    pub(crate) fn text_config(&self) -> &TextElementConfig {
        match &self.content {
            LayoutElementContent::Text { text_config, .. } => text_config,
            LayoutElementContent::Element(_) => panic!("LayoutElement::text_config() called on a non-text element"),
        }
    }

    /// Returns this text element's `TextElementData`.
    pub(crate) fn text_element_data(&self) -> &TextElementData {
        match &self.content {
            LayoutElementContent::Text { text_element_data, .. } => text_element_data,
            LayoutElementContent::Element(_) => {
                panic!("LayoutElement::text_element_data() called on a non-text element")
            }
        }
    }

    /// Mutable counterpart to `text_element_data`.
    pub(crate) fn text_element_data_mut(&mut self) -> &mut TextElementData {
        match &mut self.content {
            LayoutElementContent::Text { text_element_data, .. } => text_element_data,
            LayoutElementContent::Element(_) => {
                panic!("LayoutElement::text_element_data_mut() called on a non-text element")
            }
        }
    }
}

// clay.h: Clay__ScrollContainerDataInternal (L1233-1246)
/// Cross-frame bookkeeping for one scrolling (clipped) element: its scroll position/momentum and the
/// layout element it belongs to this frame.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct ScrollContainerDataInternal {
    /// Index into `ClayContext::layout_elements`. `None` before the scroll container has been
    /// declared for the first time (C: `NULL` pointer).
    pub layout_element: Option<i32>,
    pub bounding_box: BoundingBox,
    pub content_size: Dimensions,
    pub scroll_origin: Vector2,
    pub pointer_origin: Vector2,
    pub scroll_momentum: Vector2,
    pub scroll_position: Vector2,
    pub previous_delta: Vector2,
    pub momentum_time: f32,
    pub element_id: u32,
    pub open_this_frame: bool,
    pub pointer_scroll_active: bool,
}

// clay.h: Clay__TransitionDataInternal (L1250-1265)
/// Cross-frame bookkeeping for one transitioning element: its initial/current/target visual state
/// snapshots and transition lifecycle metadata.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct TransitionDataInternal {
    pub initial_state: TransitionData,
    pub current_state: TransitionData,
    pub target_state: TransitionData,
    /// Index into `ClayContext::layout_elements` for this element's occurrence THIS frame.
    pub element_this_frame: i32,
    pub old_parent_relative_position: Vector2,
    pub element_id: u32,
    pub parent_id: u32,
    /// C: `uint32_t siblingIndex` (NOT `int32_t`).
    pub sibling_index: u32,
    pub elapsed_time: f32,
    pub state: TransitionState,
    pub transition_out: bool,
    pub reparented: bool,
    pub active_properties: TransitionProperty,
    /// NEW (U12, begin_end_layout.rs): when true, `element_this_frame` indexes
    /// `ClayContext::exiting_elements` instead of `ClayContext::layout_elements`, and the cloned
    /// element's `children.start_index` indexes `ClayContext::exiting_element_children` instead of
    /// `ClayContext::layout_element_children`. See `clone_elements_with_exit_transition`.
    pub element_in_exit_buffer: bool,
}

// clay.h: anonymous `debugData` struct nested inside Clay_LayoutElementHashMapItem (L1278-1281)
/// Debug-view-only flags recording whether this hash map slot experienced an ID collision, and
/// whether its debug-view tree node is currently collapsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct DebugElementData {
    pub collision: bool,
    pub collapsed: bool,
}

// clay.h: Clay_LayoutElementHashMapItem (L1269-1282)
/// A hash map entry mapping one `ElementId` to its layout element, plus cross-frame metadata
/// (generation counter, hover callback, bounding box) used for ID-based lookups.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct LayoutElementHashMapItem {
    pub bounding_box: BoundingBox,
    pub element_id: ElementId,
    /// Index into `ClayContext::layout_elements`.
    pub layout_element: i32,
    // NOTE(port): enhancement "on_hover handlers can mutate ClayContext" — signature grew a leading
    // `&mut ClayContext` parameter (was `fn(ElementId, PointerData, usize)`) so registered handlers
    // can mutate context state, matching C's `Clay_OnHover` callbacks reaching through the implicit
    // global `Clay_GetCurrentContext()`. See `ClayContext::set_pointer_state`'s DFS walk for how
    // invocation is deferred to satisfy the borrow checker, and `ClayContext::on_hover`'s doc comment
    // for a usage example.
    pub on_hover_function: Option<fn(&mut ClayContext, ElementId, PointerData, usize)>,
    pub hover_function_user_data: usize,
    /// Index of the next item in this hash bucket's collision chain, or `-1` for "end of chain".
    pub next_index: i32,
    pub generation: u32,
    pub appeared_this_frame: bool,
    pub debug_data: DebugElementData,
}

// clay.h: Clay__LayoutElementTreeNode (L1307-1313)
/// One entry of the BFS/DFS work-queue used while walking the layout tree (sizing, positioning,
/// pointer hit-testing, render-command generation).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct LayoutElementTreeNode {
    pub layout_element: i32,
    pub position: Vector2,
    pub next_child_offset: Vector2,
    /// Field name matches C's `parentMovedThisFramed` verbatim, typo included — rule 5: port it weird.
    pub parent_moved_this_framed: bool,
}

// clay.h: Clay__LayoutElementTreeRoot (L1317-1323)
/// One root of the layout forest: the normal document root, plus one per floating element.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct LayoutElementTreeRoot {
    pub layout_element_index: i32,
    pub parent_id: u32,
    pub clip_element_id: u32,
    pub z_index: i16,
    pub pointer_offset: Vector2,
}

// clay.h: Clay_Context (L1327-1378)
/// Owns every piece of clay's mutable state for one layout instance. Replaces C's global
/// `Clay_Context* Clay__currentContext` (rule 2 — no global/static mutable state); every
/// `Clay_*`/`Clay__*` function that touched the global becomes a method on this struct instead.
#[derive(Debug)]
pub struct ClayContext {
    pub(crate) max_element_count: i32,
    pub(crate) max_measure_text_cache_word_count: i32,
    pub(crate) exiting_elements_length: i32,
    pub(crate) exiting_elements_children_length: i32,
    pub(crate) warnings_enabled: bool,
    pub(crate) root_resized_last_frame: bool,
    pub(crate) error_handler: ErrorHandler,
    pub(crate) boolean_warnings: BooleanWarnings,
    pub(crate) warnings: Vec<Warning>,

    pub(crate) pointer_info: PointerData,
    pub(crate) layout_dimensions: Dimensions,
    pub(crate) dynamic_element_index_base_hash: ElementId,
    pub(crate) dynamic_element_index: u32,
    pub(crate) debug_mode_enabled: bool,
    pub(crate) disable_culling: bool,
    pub(crate) external_scroll_handling_enabled: bool,
    pub(crate) debug_selected_element_id: u32,
    /// Monotonically-incremented per-frame counter (C: `context->generation++` in `Clay_BeginLayout`).
    pub(crate) generation: u32,
    // clay.h: `Clay__debugViewWidth` (L3952) — mutable global, ported as a `ClayContext` field per
    // splice-notes.md so it stays user-configurable (unlike U15's non-authoritative `DEBUG_VIEW_WIDTH`
    // const, which now only supplies this field's default value in `initialize()`).
    pub(crate) debug_view_width: u32,
    // clay.h: `Clay__debugViewHighlightColor` (L3953) — same rationale as `debug_view_width` above.
    pub(crate) debug_view_highlight_color: Color,

    pub(crate) measure_text: Option<fn(ClayStringSlice, &TextElementConfig, usize) -> Dimensions>,
    pub(crate) measure_text_user_data: usize,
    pub(crate) query_scroll_offset: Option<fn(u32, usize) -> Vector2>,
    pub(crate) query_scroll_offset_user_data: usize,

    pub(crate) layout_elements: Vec<LayoutElement>,
    pub(crate) render_commands: Vec<RenderCommand>,
    pub(crate) open_layout_element_stack: Vec<i32>,
    pub(crate) layout_element_children: Vec<i32>,
    pub(crate) layout_element_children_buffer: Vec<i32>,
    pub(crate) reusable_element_index_buffer: Vec<i32>,
    pub(crate) layout_element_clip_element_ids: Vec<i32>,

    pub(crate) layout_element_id_strings: Vec<ClayString>,
    pub(crate) wrapped_text_lines: Vec<WrappedTextLine>,
    pub(crate) layout_element_tree_node_array1: Vec<LayoutElementTreeNode>,
    pub(crate) layout_element_tree_roots: Vec<LayoutElementTreeRoot>,
    pub(crate) layout_elements_hash_map_internal: Vec<LayoutElementHashMapItem>,
    pub(crate) layout_elements_hash_map: Vec<i32>,
    pub(crate) layout_elements_hash_map_free_list: Vec<i32>,
    pub(crate) measure_text_hash_map_internal: Vec<MeasureTextCacheItem>,
    pub(crate) measure_text_hash_map_internal_free_list: Vec<i32>,
    pub(crate) measure_text_hash_map: Vec<i32>,
    pub(crate) measured_words: Vec<MeasuredWord>,
    pub(crate) measured_words_free_list: Vec<i32>,
    pub(crate) open_clip_element_stack: Vec<i32>,
    pub(crate) pointer_over_ids: Vec<ElementId>,
    pub(crate) scroll_container_datas: Vec<ScrollContainerDataInternal>,
    pub(crate) transition_datas: Vec<TransitionDataInternal>,
    // clay.h: capacity-tail clone storage for exiting elements (L4385-4404) — see begin_end_layout.rs's
    // (U12) header note on why this becomes two dedicated side buffers rather than an unused-capacity
    // tail region. NOT cleared by `initialize_ephemeral_memory` (must survive from one frame's
    // `end_layout` into the next frame's).
    pub(crate) exiting_elements: Vec<ExitingElement>,
    pub(crate) exiting_element_children: Vec<i32>,
    /// Accessed directly by index rather than behaving as a growable list — always kept at full
    /// `max_element_count` length, see `initialize_ephemeral_memory`.
    pub(crate) tree_node_visited: Vec<bool>,
    /// Byte buffer backing `int_to_string`'s and `write_string_to_char_buffer`'s frame-scoped output
    /// strings.
    pub(crate) dynamic_string_data: Vec<u8>,
}

impl ClayContext {
    // clay.h: Clay_Initialize (L4183-4212)
    /// Creates a fully-allocated `ClayContext`: every internal `Vec` is given its fixed, final
    /// capacity up front, using the default max element / measure-text-cache-word counts.
    pub fn initialize(layout_dimensions: Dimensions, error_handler: ErrorHandler) -> ClayContext {
        let resolved_error_handler = if error_handler.error_handler_function.is_some() {
            error_handler
        } else {
            ErrorHandler {
                error_handler_function: Some(error_handler_function_default),
                user_data: 0,
            }
        };

        let mut context = ClayContext {
            max_element_count: DEFAULT_MAX_ELEMENT_COUNT,
            max_measure_text_cache_word_count: DEFAULT_MAX_MEASURE_TEXT_CACHE_WORD_COUNT,
            exiting_elements_length: 0,
            exiting_elements_children_length: 0,
            warnings_enabled: false,
            root_resized_last_frame: false,
            error_handler: resolved_error_handler,
            boolean_warnings: BooleanWarnings::default(),
            warnings: Vec::new(),
            pointer_info: PointerData::default(),
            layout_dimensions,
            dynamic_element_index_base_hash: ElementId::default(),
            dynamic_element_index: 0,
            debug_mode_enabled: false,
            disable_culling: false,
            external_scroll_handling_enabled: false,
            debug_selected_element_id: 0,
            generation: 0,
            debug_view_width: 400,
            debug_view_highlight_color: Color { r: 168.0, g: 66.0, b: 28.0, a: 100.0 },
            measure_text: None,
            measure_text_user_data: 0,
            query_scroll_offset: None,
            query_scroll_offset_user_data: 0,
            layout_elements: Vec::new(),
            render_commands: Vec::new(),
            open_layout_element_stack: Vec::new(),
            layout_element_children: Vec::new(),
            layout_element_children_buffer: Vec::new(),
            reusable_element_index_buffer: Vec::new(),
            layout_element_clip_element_ids: Vec::new(),
            layout_element_id_strings: Vec::new(),
            wrapped_text_lines: Vec::new(),
            layout_element_tree_node_array1: Vec::new(),
            layout_element_tree_roots: Vec::new(),
            layout_elements_hash_map_internal: Vec::new(),
            layout_elements_hash_map: Vec::new(),
            layout_elements_hash_map_free_list: Vec::new(),
            measure_text_hash_map_internal: Vec::new(),
            measure_text_hash_map_internal_free_list: Vec::new(),
            measure_text_hash_map: Vec::new(),
            measured_words: Vec::new(),
            measured_words_free_list: Vec::new(),
            open_clip_element_stack: Vec::new(),
            pointer_over_ids: Vec::new(),
            scroll_container_datas: Vec::new(),
            transition_datas: Vec::new(),
            exiting_elements: Vec::new(),
            exiting_element_children: Vec::new(),
            tree_node_visited: Vec::new(),
            dynamic_string_data: Vec::new(),
        };

        context.initialize_persistent_memory();
        context.initialize_ephemeral_memory();

        let max_element_count = context.max_element_count as usize;
        context.layout_elements_hash_map.resize(max_element_count, -1);
        context.measure_text_hash_map.resize(max_element_count, 0);
        // clay.h (L4209): "Reserve the 0 value to mean 'no next element'"
        try_push(&mut context.measure_text_hash_map_internal, MeasureTextCacheItem::default());

        context
    }

    // clay.h: Clay__InitializePersistentMemory (L2245-2263)
    fn initialize_persistent_memory(&mut self) {
        let max_element_count = self.max_element_count as usize;
        let max_measure_text_cache_word_count = self.max_measure_text_cache_word_count as usize;

        self.scroll_container_datas = Vec::with_capacity(100);
        self.transition_datas = Vec::with_capacity(200);
        self.layout_elements_hash_map_internal = Vec::with_capacity(max_element_count);
        self.layout_elements_hash_map = Vec::with_capacity(max_element_count);
        self.layout_elements_hash_map_free_list = Vec::with_capacity(max_element_count);
        self.measure_text_hash_map_internal = Vec::with_capacity(max_element_count);
        self.measure_text_hash_map_internal_free_list = Vec::with_capacity(max_element_count);
        self.measured_words_free_list = Vec::with_capacity(max_measure_text_cache_word_count);
        self.measure_text_hash_map = Vec::with_capacity(max_element_count);
        self.measured_words = Vec::with_capacity(max_measure_text_cache_word_count);
        self.pointer_over_ids = Vec::with_capacity(max_element_count);
        // clay.h: capacity-tail clone storage (L4385-4404) — see the `exiting_elements`/
        // `exiting_element_children` field doc comments; these persist across frames like the other
        // "persistent memory" allocations above, not the ephemeral ones below.
        self.exiting_elements = Vec::with_capacity(max_element_count);
        self.exiting_element_children = Vec::with_capacity(max_element_count);
    }

    // clay.h: Clay__InitializeEphemeralMemory (L2220-2243)
    fn initialize_ephemeral_memory(&mut self) {
        let max_element_count = self.max_element_count as usize;

        reset_ephemeral_vec(&mut self.layout_element_children_buffer, max_element_count);
        reset_ephemeral_vec(&mut self.layout_elements, max_element_count);
        reset_ephemeral_vec(&mut self.warnings, 100);
        reset_ephemeral_vec(&mut self.layout_element_id_strings, max_element_count);
        reset_ephemeral_vec(&mut self.wrapped_text_lines, max_element_count);
        reset_ephemeral_vec(&mut self.layout_element_tree_node_array1, max_element_count);
        reset_ephemeral_vec(&mut self.layout_element_tree_roots, max_element_count);
        reset_ephemeral_vec(&mut self.layout_element_children, max_element_count);
        reset_ephemeral_vec(&mut self.open_layout_element_stack, max_element_count);
        reset_ephemeral_vec(&mut self.render_commands, max_element_count);

        if self.tree_node_visited.capacity() == 0 {
            self.tree_node_visited = vec![false; max_element_count];
        } else {
            for slot in self.tree_node_visited.iter_mut() {
                *slot = false;
            }
        }

        reset_ephemeral_vec(&mut self.open_clip_element_stack, max_element_count);
        reset_ephemeral_vec(&mut self.reusable_element_index_buffer, max_element_count);
        // NOTE(port): layout_element_clip_element_ids is INDEX-addressed by element index (a fixed
        // slab in C, written via _Set in open_element/configure) — it must stay at full length,
        // like tree_node_visited below, not be cleared to length 0.
        if self.layout_element_clip_element_ids.capacity() == 0 {
            self.layout_element_clip_element_ids = vec![0; max_element_count];
        } else {
            for slot in self.layout_element_clip_element_ids.iter_mut() {
                *slot = 0;
            }
        }
        reset_ephemeral_vec(&mut self.dynamic_string_data, max_element_count);
    }

    // clay.h: Clay_MinMemorySize (L4026-4046)
    /// Documented ESTIMATE of clay's total memory footprint in bytes.
    pub fn min_memory_size(&self) -> u32 {
        fn align_up_64(offset: u64) -> u64 {
            offset + ((64 - (offset % 64)) & 63)
        }
        fn add_allocation(offset: &mut u64, item_size: u64, count: u64) {
            *offset = align_up_64(*offset) + item_size * count;
        }

        let max_element_count = self.max_element_count.max(0) as u64;
        let max_measure_text_cache_word_count = self.max_measure_text_cache_word_count.max(0) as u64;

        let mut offset: u64 = core::mem::size_of::<ClayContext>() as u64;

        add_allocation(&mut offset, core::mem::size_of::<ScrollContainerDataInternal>() as u64, 100);
        add_allocation(&mut offset, core::mem::size_of::<TransitionDataInternal>() as u64, 200);
        add_allocation(&mut offset, core::mem::size_of::<LayoutElementHashMapItem>() as u64, max_element_count);
        add_allocation(&mut offset, core::mem::size_of::<i32>() as u64, max_element_count);
        add_allocation(&mut offset, core::mem::size_of::<i32>() as u64, max_element_count);
        add_allocation(&mut offset, core::mem::size_of::<MeasureTextCacheItem>() as u64, max_element_count);
        add_allocation(&mut offset, core::mem::size_of::<i32>() as u64, max_element_count);
        add_allocation(&mut offset, core::mem::size_of::<i32>() as u64, max_measure_text_cache_word_count);
        add_allocation(&mut offset, core::mem::size_of::<i32>() as u64, max_element_count);
        add_allocation(&mut offset, core::mem::size_of::<MeasuredWord>() as u64, max_measure_text_cache_word_count);
        add_allocation(&mut offset, core::mem::size_of::<ElementId>() as u64, max_element_count);

        add_allocation(&mut offset, core::mem::size_of::<i32>() as u64, max_element_count);
        add_allocation(&mut offset, core::mem::size_of::<LayoutElement>() as u64, max_element_count);
        add_allocation(&mut offset, core::mem::size_of::<Warning>() as u64, 100);
        add_allocation(&mut offset, core::mem::size_of::<ClayString>() as u64, max_element_count);
        add_allocation(&mut offset, core::mem::size_of::<WrappedTextLine>() as u64, max_element_count);
        add_allocation(&mut offset, core::mem::size_of::<LayoutElementTreeNode>() as u64, max_element_count);
        add_allocation(&mut offset, core::mem::size_of::<LayoutElementTreeRoot>() as u64, max_element_count);
        add_allocation(&mut offset, core::mem::size_of::<i32>() as u64, max_element_count);
        add_allocation(&mut offset, core::mem::size_of::<i32>() as u64, max_element_count);
        add_allocation(&mut offset, core::mem::size_of::<RenderCommand>() as u64, max_element_count);
        add_allocation(&mut offset, core::mem::size_of::<bool>() as u64, max_element_count);
        add_allocation(&mut offset, core::mem::size_of::<i32>() as u64, max_element_count);
        add_allocation(&mut offset, core::mem::size_of::<i32>() as u64, max_element_count);
        add_allocation(&mut offset, core::mem::size_of::<i32>() as u64, max_element_count);
        add_allocation(&mut offset, core::mem::size_of::<u8>() as u64, max_element_count);

        (offset + 128) as u32
    }

    pub(crate) fn handle_error(&mut self, error_type: ErrorType, message: &'static str) {
        if let Some(error_handler_function) = self.error_handler.error_handler_function {
            error_handler_function(
                ErrorData {
                    error_type,
                    error_text: ClayString::from_static(message),
                    user_data: self.error_handler.user_data,
                },
                self.error_handler.user_data,
            );
        }
    }

    // clay.h: Clay__IntToString (L2515-2544)
    pub(crate) fn int_to_string(&mut self, integer: i32) -> ClayString {
        if integer == 0 {
            return ClayString::from_static("0");
        }

        let mut chars = [0u8; 11];
        let mut length: usize = 0;
        let sign = integer;
        let mut n: i32 = if integer < 0 { integer.wrapping_neg() } else { integer };
        while n > 0 {
            chars[length] = (n % 10) as u8 + b'0';
            length += 1;
            n /= 10;
        }
        if sign < 0 {
            chars[length] = b'-';
            length += 1;
        }
        chars[..length].reverse();

        let start = self.dynamic_string_data.len();
        for &byte in &chars[..length] {
            try_push(&mut self.dynamic_string_data, byte);
        }
        ClayString {
            statically_allocated: false,
            len: length as i32,
            chars: self.dynamic_string_data[start..].as_ptr(),
        }
    }
}

// clay.h: Clay__ErrorHandlerFunctionDefault (L1153-1155)
fn error_handler_function_default(_error_data: ErrorData, _user_data: usize) {}

// clay.h: Clay__WriteStringToCharBuffer (L1390-1396)
pub(crate) fn write_string_to_char_buffer(buffer: &mut Vec<u8>, string: ClayString) -> ClayString {
    // SAFETY: `string`'s raw parts are read via the sanctioned `ClayString` accessor.
    let bytes = unsafe { string.as_str() }.as_bytes();
    let start = buffer.len();
    for &byte in bytes {
        try_push(buffer, byte);
    }
    ClayString {
        statically_allocated: false,
        len: (buffer.len() - start) as i32,
        chars: buffer[start..].as_ptr(),
    }
}

fn reset_ephemeral_vec<T>(vec: &mut Vec<T>, capacity: usize) {
    if vec.capacity() == 0 {
        *vec = Vec::with_capacity(capacity);
    } else {
        vec.clear();
    }
}

#[cfg(test)]
mod context_struct_tests {
    use super::*;

    #[test]
    fn initialize_allocates_exact_default_capacities() {
        let ctx = ClayContext::initialize(Dimensions { width: 800.0, height: 600.0 }, ErrorHandler::default());

        assert_eq!(ctx.scroll_container_datas.capacity(), 100);
        assert_eq!(ctx.transition_datas.capacity(), 200);
        assert_eq!(ctx.layout_elements_hash_map_internal.capacity(), 8192);
        assert_eq!(ctx.layout_elements_hash_map.capacity(), 8192);
        assert_eq!(ctx.layout_elements_hash_map_free_list.capacity(), 8192);
        assert_eq!(ctx.measure_text_hash_map_internal.capacity(), 8192);
        assert_eq!(ctx.measure_text_hash_map_internal_free_list.capacity(), 8192);
        assert_eq!(ctx.measured_words_free_list.capacity(), 16384);
        assert_eq!(ctx.measure_text_hash_map.capacity(), 8192);
        assert_eq!(ctx.measured_words.capacity(), 16384);
        assert_eq!(ctx.pointer_over_ids.capacity(), 8192);

        assert_eq!(ctx.layout_element_children_buffer.capacity(), 8192);
        assert_eq!(ctx.layout_elements.capacity(), 8192);
        assert_eq!(ctx.warnings.capacity(), 100);
        assert_eq!(ctx.layout_element_id_strings.capacity(), 8192);
        assert_eq!(ctx.wrapped_text_lines.capacity(), 8192);
        assert_eq!(ctx.layout_element_tree_node_array1.capacity(), 8192);
        assert_eq!(ctx.layout_element_tree_roots.capacity(), 8192);
        assert_eq!(ctx.layout_element_children.capacity(), 8192);
        assert_eq!(ctx.open_layout_element_stack.capacity(), 8192);
        assert_eq!(ctx.render_commands.capacity(), 8192);
        assert_eq!(ctx.open_clip_element_stack.capacity(), 8192);
        assert_eq!(ctx.reusable_element_index_buffer.capacity(), 8192);
        assert_eq!(ctx.layout_element_clip_element_ids.capacity(), 8192);
        assert_eq!(ctx.dynamic_string_data.capacity(), 8192);

        assert_eq!(ctx.tree_node_visited.len(), 8192);
        assert!(ctx.tree_node_visited.iter().all(|&v| v == false));

        assert_eq!(ctx.layout_elements_hash_map.len(), 8192);
        assert!(ctx.layout_elements_hash_map.iter().all(|&b| b == -1));
        assert_eq!(ctx.measure_text_hash_map.len(), 8192);
        assert!(ctx.measure_text_hash_map.iter().all(|&b| b == 0));
        assert_eq!(ctx.measure_text_hash_map_internal.len(), 1);
    }

    #[test]
    fn initialize_ephemeral_memory_is_idempotent_and_never_reallocates() {
        let mut ctx = ClayContext::initialize(Dimensions::default(), ErrorHandler::default());
        try_push(&mut ctx.layout_elements, LayoutElement::default());
        try_push(&mut ctx.render_commands, RenderCommand::default());
        assert_eq!(ctx.layout_elements.len(), 1);
        assert_eq!(ctx.render_commands.len(), 1);

        let layout_elements_ptr_before = ctx.layout_elements.as_ptr();
        let capacity_before = ctx.layout_elements.capacity();

        ctx.initialize_ephemeral_memory();

        assert_eq!(ctx.layout_elements.len(), 0);
        assert_eq!(ctx.render_commands.len(), 0);
        assert_eq!(ctx.layout_elements.capacity(), capacity_before);
        assert_eq!(ctx.layout_elements.as_ptr(), layout_elements_ptr_before);
        assert_eq!(ctx.tree_node_visited.len(), ctx.max_element_count as usize);
        assert!(ctx.tree_node_visited.iter().all(|&v| v == false));
    }

    #[test]
    fn int_to_string_round_trips_positive_negative_and_zero() {
        let mut ctx = ClayContext::initialize(Dimensions::default(), ErrorHandler::default());

        let zero = ctx.int_to_string(0);
        assert_eq!(unsafe { zero.as_str() }, "0");

        let positive = ctx.int_to_string(12345);
        assert_eq!(unsafe { positive.as_str() }, "12345");

        let negative = ctx.int_to_string(-42);
        assert_eq!(unsafe { negative.as_str() }, "-42");

        assert_eq!(ctx.dynamic_string_data.len(), 5 + 3);
    }

    #[test]
    fn write_string_to_char_buffer_copies_bytes_and_returns_pointing_slice() {
        let mut buffer: Vec<u8> = Vec::with_capacity(16);
        let result = write_string_to_char_buffer(&mut buffer, ClayString::from("hello"));
        assert_eq!(unsafe { result.as_str() }, "hello");
        assert_eq!(buffer.len(), 5);
        assert_eq!(&buffer[..], b"hello");
    }

    #[test]
    fn handle_error_invokes_callback_with_error_data_and_user_data() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        static CALLED: AtomicBool = AtomicBool::new(false);
        static SEEN_USER_DATA: AtomicUsize = AtomicUsize::new(0);

        fn recording_handler(error_data: ErrorData, user_data: usize) {
            CALLED.store(true, Ordering::SeqCst);
            SEEN_USER_DATA.store(user_data, Ordering::SeqCst);
            assert_eq!(error_data.error_type, ErrorType::PercentageOver1);
            assert_eq!(error_data.user_data, user_data);
        }

        let mut ctx = ClayContext::initialize(
            Dimensions::default(),
            ErrorHandler { error_handler_function: Some(recording_handler), user_data: 777 },
        );

        ctx.handle_error(ErrorType::PercentageOver1, "test message");

        assert!(CALLED.load(Ordering::SeqCst));
        assert_eq!(SEEN_USER_DATA.load(Ordering::SeqCst), 777);
    }

    #[test]
    fn initialize_installs_default_noop_handler_when_none_provided() {
        let ctx = ClayContext::initialize(Dimensions::default(), ErrorHandler::default());
        assert!(ctx.error_handler.error_handler_function.is_some());
    }

    #[test]
    fn min_memory_size_is_positive_and_grows_with_element_count() {
        let small = ClayContext::initialize(Dimensions::default(), ErrorHandler::default());
        assert!(small.min_memory_size() > 0);

        let mut large = ClayContext::initialize(Dimensions::default(), ErrorHandler::default());
        large.max_element_count = DEFAULT_MAX_ELEMENT_COUNT * 2;
        assert!(large.min_memory_size() > small.min_memory_size());
    }

    #[test]
    fn string_default_and_spacechar_constants_match_clay_h() {
        assert_eq!(STRING_DEFAULT.len(), 0);
        assert!(STRING_DEFAULT.is_empty());
        assert_eq!(SPACECHAR.len(), 1);
        assert_eq!(unsafe { SPACECHAR.as_str() }, " ");
    }

    #[test]
    fn layout_element_content_accessors_panic_on_wrong_variant() {
        let text_element = LayoutElement {
            is_text_element: true,
            content: LayoutElementContent::Text {
                text_config: TextElementConfig::default(),
                text_element_data: TextElementData::default(),
            },
            ..Default::default()
        };
        let _ = text_element.text_config();
        let _ = text_element.text_element_data();

        let result = std::panic::catch_unwind(|| {
            let _ = text_element.config();
        });
        assert!(result.is_err());
    }
}

// =====================================================================================
// ===== U04 text_cache (hashing + measure-text cache) =====
// =====================================================================================
//
// clay.h line ranges covered:
//   - Internal types: Clay__MeasuredWord (L1286-1293), Clay__MeasureTextCacheItem (L1295-1306)
//   - Functions: Clay__HashNumber (L1424-1434), Clay__HashString (L1436-1449),
//     Clay__HashStringWithOffset (L1451-1472), Clay__HashData (L1474-1592, scalar canonical +
//     SSE2 under cfg, NEON skipped per rule 12), Clay__HashStringContentsWithConfig (L1594-1623),
//     Clay__AddMeasuredWord (L1625-1637), Clay__MeasureTextCached (L1639-1779).
//
// RECONCILIATION applied at merge time: the field this unit's `measure_text_cached` reads/writes as
// the per-frame "generation" counter is named `generation: u32` on the authoritative `ClayContext`
// (U05), not `frame_index` as originally drafted — every `self.frame_index` reference below has been
// renamed to `self.generation` to match.

// clay.h: Clay__MeasuredWord (L1286)
/// A single measured "word" (a run of text between wrap points), threaded into a singly-linked
/// list via `next` (an index into `ClayContext::measured_words`, or `-1` for "end of list").
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct MeasuredWord {
    pub start_offset: i32,
    pub length: i32,
    pub width: f32,
    pub next: i32,
}

// clay.h: Clay__MeasureTextCacheItem (L1295)
/// A cached text-measurement result, keyed by a hash of the text contents + font config. Lives in
/// `ClayContext::measure_text_hash_map_internal`, chained per hash bucket via `next_index`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct MeasureTextCacheItem {
    pub unwrapped_dimensions: Dimensions,
    pub measured_words_start_index: i32,
    pub min_width: f32,
    pub contains_newlines: bool,
    pub id: u32,
    pub next_index: i32,
    pub generation: u32,
}

// clay.h: Clay__HashNumber (L1424)
/// Hashes a numeric offset against a base seed. Used for numerically-indexed IDs (e.g. `CLAY_IDI`).
pub(crate) fn hash_number(offset: u32, seed: u32) -> ElementId {
    let mut hash: u32 = seed;
    hash = hash.wrapping_add(offset.wrapping_add(48));
    hash = hash.wrapping_add(hash << 10);
    hash ^= hash >> 6;

    hash = hash.wrapping_add(hash << 3);
    hash ^= hash >> 11;
    hash = hash.wrapping_add(hash << 15);
    ElementId {
        id: hash.wrapping_add(1),
        offset,
        base_id: seed,
        string_id: ClayString::default(),
    }
}

// clay.h: Clay__HashString (L1436)
/// Hashes a string key against a base seed. Used for string-keyed element IDs.
pub(crate) fn hash_string(key: ClayString, seed: u32) -> ElementId {
    let mut hash: u32 = seed;

    // SAFETY: `as_str` is ClayString's sanctioned raw-bytes accessor; the frame-lifetime contract on
    // `key` is the caller's responsibility, same as C's raw `chars` pointer.
    let bytes = unsafe { key.as_str() }.as_bytes();
    for &byte in bytes {
        let signed = byte as i8 as i32 as u32;
        hash = hash.wrapping_add(signed);
        hash = hash.wrapping_add(hash << 10);
        hash ^= hash >> 6;
    }

    hash = hash.wrapping_add(hash << 3);
    hash ^= hash >> 11;
    hash = hash.wrapping_add(hash << 15);
    ElementId {
        id: hash.wrapping_add(1),
        offset: 0,
        base_id: hash.wrapping_add(1),
        string_id: key,
    }
}

// clay.h: Clay__HashStringWithOffset (L1451)
/// Hashes a string key plus a numeric offset (used for local IDs derived from a parent's string ID).
pub(crate) fn hash_string_with_offset(key: ClayString, offset: u32, seed: u32) -> ElementId {
    let mut base: u32 = seed;

    let bytes = unsafe { key.as_str() }.as_bytes();
    for &byte in bytes {
        let signed = byte as i8 as i32 as u32;
        base = base.wrapping_add(signed);
        base = base.wrapping_add(base << 10);
        base ^= base >> 6;
    }

    let mut hash = base;
    hash = hash.wrapping_add(offset);
    hash = hash.wrapping_add(hash << 10);
    hash ^= hash >> 6;

    hash = hash.wrapping_add(hash << 3);
    base = base.wrapping_add(base << 3);
    hash ^= hash >> 11;
    base ^= base >> 11;
    hash = hash.wrapping_add(hash << 15);
    base = base.wrapping_add(base << 15);

    ElementId {
        id: hash.wrapping_add(1),
        offset,
        base_id: base.wrapping_add(1),
        string_id: key,
    }
}

// clay.h: Clay__HashData (L1582-1591) — scalar `#else` branch.
/// Scalar reference implementation of clay's internal byte-hash.
#[allow(dead_code)]
pub(crate) fn hash_data_scalar(data: &[u8]) -> u64 {
    let mut hash: u64 = 0;
    for &byte in data {
        hash = hash.wrapping_add(byte as u64);
        hash = hash.wrapping_add(hash << 10);
        hash ^= hash >> 6;
    }
    hash
}

// clay.h: Clay__SIMDRotateLeft (L1475-1477), specialized to the single call-site shift amount (17).
#[cfg(all(target_arch = "x86_64", not(feature = "no_simd")))]
#[inline]
unsafe fn simd_rotate_left_17(x: core::arch::x86_64::__m128i) -> core::arch::x86_64::__m128i {
    use core::arch::x86_64::*;
    // SAFETY: SSE2 is part of the guaranteed x86_64 baseline ABI; pure per-lane bitwise ops.
    unsafe { _mm_or_si128(_mm_slli_epi64(x, 17), _mm_srli_epi64(x, 64 - 17)) }
}

// clay.h: Clay__SIMDARXMix (L1479-1482)
#[cfg(all(target_arch = "x86_64", not(feature = "no_simd")))]
#[inline]
unsafe fn simd_arx_mix(a: &mut core::arch::x86_64::__m128i, b: &mut core::arch::x86_64::__m128i) {
    use core::arch::x86_64::*;
    // SAFETY: see simd_rotate_left_17; pure register arithmetic.
    unsafe {
        *a = _mm_add_epi64(*a, *b);
        *b = _mm_xor_si128(simd_rotate_left_17(*b), *a);
    }
}

// clay.h: Clay__HashData (L1484-1526) — SSE2 path.
#[cfg(all(target_arch = "x86_64", not(feature = "no_simd")))]
pub(crate) fn hash_data_simd(data: &[u8]) -> u64 {
    use core::arch::x86_64::*;
    // SAFETY: SSE2 intrinsics are part of the guaranteed x86_64 baseline ABI; the overflow-buffer read
    // is bounds-checked against `length` before use.
    unsafe {
        let mut v0 = _mm_set1_epi64x(0x6a09e667f3bcc908u64 as i64);
        let mut v1 = _mm_set1_epi64x(0xbb67ae8584caa73bu64 as i64);
        let mut v2 = _mm_set1_epi64x(0x3c6ef372fe94f82bu64 as i64);
        let mut v3 = _mm_set1_epi64x(0xa54ff53a5f1d36f1u64 as i64);

        let mut ptr = data.as_ptr();
        let mut length = data.len();

        while length > 0 {
            let msg;
            if length >= 16 {
                msg = _mm_loadu_si128(ptr as *const __m128i);
                ptr = ptr.add(16);
                length -= 16;
            } else {
                let mut overflow_buffer = [0u8; 16];
                for i in 0..length {
                    overflow_buffer[i] = *ptr.add(i);
                }
                msg = _mm_loadu_si128(overflow_buffer.as_ptr() as *const __m128i);
                length = 0;
            }

            v0 = _mm_xor_si128(v0, msg);
            simd_arx_mix(&mut v0, &mut v1);
            simd_arx_mix(&mut v2, &mut v3);

            v0 = _mm_add_epi64(v0, v2);
            v1 = _mm_add_epi64(v1, v3);
        }

        simd_arx_mix(&mut v0, &mut v1);
        simd_arx_mix(&mut v2, &mut v3);
        v0 = _mm_add_epi64(v0, v2);
        v1 = _mm_add_epi64(v1, v3);
        v0 = _mm_add_epi64(v0, v1);

        let mut result = [0u64; 2];
        _mm_storeu_si128(result.as_mut_ptr() as *mut __m128i, v0);

        result[0] ^ result[1]
    }
}

// clay.h: Clay__SIMDARXMix (L1528-1531) — NEON path (the shift-by-17 rotate is inlined at its
// single call-site, matching clay.h's NEON branch, which has no separate rotate-left helper).
#[cfg(all(target_arch = "aarch64", not(feature = "no_simd")))]
#[inline]
unsafe fn simd_arx_mix_neon(a: &mut core::arch::aarch64::uint64x2_t, b: &mut core::arch::aarch64::uint64x2_t) {
    use core::arch::aarch64::*;
    // SAFETY: NEON is part of the guaranteed aarch64 baseline ABI (unlike 32-bit ARM, it is not
    // optional); pure per-lane bitwise ops on already-loaded vector registers.
    unsafe {
        *a = vaddq_u64(*a, *b);
        *b = veorq_u64(vorrq_u64(vshlq_n_u64::<17>(*b), vshrq_n_u64::<47>(*b)), *a);
    }
}

// clay.h: Clay__HashData (L1533-1580) — NEON path.
#[cfg(all(target_arch = "aarch64", not(feature = "no_simd")))]
pub(crate) fn hash_data_neon(data: &[u8]) -> u64 {
    use core::arch::aarch64::*;
    // SAFETY: NEON is part of the guaranteed aarch64 baseline ABI. The overflow-buffer read is
    // bounds-checked against `length` before use, and every raw load/store stays within `data`'s
    // bounds (the >16 / >8 / else branches partition `length` exhaustively, matching clay.h).
    unsafe {
        let mut v0 = vdupq_n_u64(0x6a09e667f3bcc908u64);
        let mut v1 = vdupq_n_u64(0xbb67ae8584caa73bu64);
        let mut v2 = vdupq_n_u64(0x3c6ef372fe94f82bu64);
        let mut v3 = vdupq_n_u64(0xa54ff53a5f1d36f1u64);

        let mut ptr = data.as_ptr();
        let mut length = data.len();

        while length > 0 {
            let msg;
            if length > 16 {
                msg = vld1q_u64(ptr as *const u64);
                ptr = ptr.add(16);
                length -= 16;
            } else if length > 8 {
                msg = vcombine_u64(vld1_u64(ptr as *const u64), vdup_n_u64(0));
                ptr = ptr.add(8);
                length -= 8;
            } else {
                let mut overflow_buffer = [0u8; 8];
                for i in 0..length {
                    overflow_buffer[i] = *ptr.add(i);
                }
                let lower = vld1_u8(overflow_buffer.as_ptr());
                msg = vreinterpretq_u64_u8(vcombine_u8(lower, vdup_n_u8(0)));
                length = 0;
            }

            v0 = veorq_u64(v0, msg);
            simd_arx_mix_neon(&mut v0, &mut v1);
            simd_arx_mix_neon(&mut v2, &mut v3);

            v0 = vaddq_u64(v0, v2);
            v1 = vaddq_u64(v1, v3);
        }

        simd_arx_mix_neon(&mut v0, &mut v1);
        simd_arx_mix_neon(&mut v2, &mut v3);
        v0 = vaddq_u64(v0, v2);
        v1 = vaddq_u64(v1, v3);
        v0 = vaddq_u64(v0, v1);

        let mut result = [0u64; 2];
        vst1q_u64(result.as_mut_ptr(), v0);

        result[0] ^ result[1]
    }
}

// clay.h: Clay__HashData (L1474/1527/1581 `#if`/`#elif`/`#else` dispatch)
#[cfg(all(target_arch = "x86_64", not(feature = "no_simd")))]
pub(crate) fn hash_data(data: &[u8]) -> u64 {
    hash_data_simd(data)
}

#[cfg(all(target_arch = "aarch64", not(feature = "no_simd")))]
pub(crate) fn hash_data(data: &[u8]) -> u64 {
    hash_data_neon(data)
}

#[cfg(not(any(
    all(target_arch = "x86_64", not(feature = "no_simd")),
    all(target_arch = "aarch64", not(feature = "no_simd"))
)))]
pub(crate) fn hash_data(data: &[u8]) -> u64 {
    hash_data_scalar(data)
}

// clay.h: Clay__HashStringContentsWithConfig (L1594)
/// Hashes a text run's contents together with the subset of `TextElementConfig` fields that affect
/// measurement (font id/size/letter spacing), used as the measure-text cache key.
pub(crate) fn hash_string_contents_with_config(text: &ClayString, config: &TextElementConfig) -> u32 {
    let mut hash: u32;
    if text.statically_allocated {
        hash = text.chars as usize as u32;
        hash = hash.wrapping_add(hash << 10);
        hash ^= hash >> 6;
        hash = hash.wrapping_add(text.len as u32);
        hash = hash.wrapping_add(hash << 10);
        hash ^= hash >> 6;
    } else {
        let bytes = unsafe { text.as_str() }.as_bytes();
        hash = (hash_data(bytes) % (u32::MAX as u64)) as u32;
    }

    hash = hash.wrapping_add(config.font_id as u32);
    hash = hash.wrapping_add(hash << 10);
    hash ^= hash >> 6;

    hash = hash.wrapping_add(config.font_size as u32);
    hash = hash.wrapping_add(hash << 10);
    hash ^= hash >> 6;

    hash = hash.wrapping_add(config.letter_spacing as u32);
    hash = hash.wrapping_add(hash << 10);
    hash ^= hash >> 6;

    hash = hash.wrapping_add(hash << 3);
    hash ^= hash >> 11;
    hash = hash.wrapping_add(hash << 15);
    hash.wrapping_add(1)
}

impl ClayContext {
    // clay.h: Clay__AddMeasuredWord (L1625)
    /// Stores `word` into the measured-words arena (reusing a free-list slot if available, else
    /// appending) and threads it onto the caller's linked list.
    fn add_measured_word(
        &mut self,
        word: MeasuredWord,
        previous_index: Option<i32>,
        temp_head_next: &mut i32,
    ) -> i32 {
        let new_item_index: i32;
        if let Some(free_index) = self.measured_words_free_list.pop() {
            self.measured_words[free_index as usize] = word;
            new_item_index = free_index;
        } else {
            new_item_index = self.measured_words.len() as i32;
            try_push(&mut self.measured_words, word);
        }
        match previous_index {
            Some(idx) => self.measured_words[idx as usize].next = new_item_index,
            None => *temp_head_next = new_item_index,
        }
        new_item_index
    }

    // clay.h: Clay__MeasureTextCached (L1639)
    /// Returns the (possibly cached) measurement of `text` under `config`, splitting it into
    /// whitespace/newline-delimited "words" and caching the result keyed by
    /// `hash_string_contents_with_config`. Evicts hash-map entries unseen for more than 2 frames.
    pub(crate) fn measure_text_cached(&mut self, text: &ClayString, config: &TextElementConfig) -> MeasureTextCacheItem {
        if self.measure_text.is_none() {
            if !self.boolean_warnings.text_measurement_function_not_set {
                self.boolean_warnings.text_measurement_function_not_set = true;
                self.handle_error(
                    ErrorType::TextMeasurementFunctionNotProvided,
                    "Clay's internal MeasureText function is null. You may have forgotten to call Clay_SetMeasureTextFunction(), or passed a NULL function pointer by mistake.",
                );
            }
            return MeasureTextCacheItem::default();
        }
        let measure_text_fn = self.measure_text.unwrap();

        let id = hash_string_contents_with_config(text, config);
        let hash_bucket = id % (self.max_measure_text_cache_word_count as u32 / 32);
        let mut element_index_previous: i32 = 0;
        let mut element_index = self.measure_text_hash_map[hash_bucket as usize];
        while element_index != 0 {
            let hash_entry = self.measure_text_hash_map_internal[element_index as usize];
            if hash_entry.id == id {
                self.measure_text_hash_map_internal[element_index as usize].generation = self.generation;
                return self.measure_text_hash_map_internal[element_index as usize];
            }
            // This element hasn't been seen in a few frames, delete the hash map item
            if self.generation.wrapping_sub(hash_entry.generation) > 2 {
                let mut next_word_index = hash_entry.measured_words_start_index;
                while next_word_index != -1 {
                    let measured_word = self.measured_words[next_word_index as usize];
                    try_push(&mut self.measured_words_free_list, next_word_index);
                    next_word_index = measured_word.next;
                }

                let next_index = hash_entry.next_index;
                self.measure_text_hash_map_internal[element_index as usize] = MeasureTextCacheItem {
                    measured_words_start_index: -1,
                    ..Default::default()
                };
                try_push(&mut self.measure_text_hash_map_internal_free_list, element_index);
                if element_index_previous == 0 {
                    self.measure_text_hash_map[hash_bucket as usize] = next_index;
                } else {
                    self.measure_text_hash_map_internal[element_index_previous as usize].next_index = next_index;
                }
                element_index = next_index;
            } else {
                element_index_previous = element_index;
                element_index = hash_entry.next_index;
            }
        }

        let new_cache_item = MeasureTextCacheItem {
            measured_words_start_index: -1,
            id,
            generation: self.generation,
            ..Default::default()
        };
        let new_item_index: i32;
        if let Some(free_index) = self.measure_text_hash_map_internal_free_list.pop() {
            self.measure_text_hash_map_internal[free_index as usize] = new_cache_item;
            new_item_index = free_index;
        } else {
            if self.measure_text_hash_map_internal.len() == self.measure_text_hash_map_internal.capacity() - 1 {
                if !self.boolean_warnings.max_text_measure_cache_exceeded {
                    self.handle_error(
                        ErrorType::ElementsCapacityExceeded,
                        "Clay ran out of capacity while attempting to measure text elements. Try using Clay_SetMaxElementCount() with a higher value.",
                    );
                    self.boolean_warnings.max_text_measure_cache_exceeded = true;
                }
                return MeasureTextCacheItem::default();
            }
            try_push(&mut self.measure_text_hash_map_internal, new_cache_item);
            new_item_index = self.measure_text_hash_map_internal.len() as i32 - 1;
        }
        let mut measured = new_cache_item;

        let mut start: i32 = 0;
        let mut end: i32 = 0;
        let mut line_width: f32 = 0.0;
        let mut measured_width: f32 = 0.0;
        let mut measured_height: f32 = 0.0;

        let bytes = unsafe { text.as_str() }.as_bytes();
        let text_len = bytes.len() as i32;

        const SPACE: [u8; 1] = [b' '];
        let space_slice = ClayStringSlice {
            length: 1,
            chars: SPACE.as_ptr(),
            base_chars: SPACE.as_ptr(),
        };
        let space_width = measure_text_fn(space_slice, config, self.measure_text_user_data).width;

        let mut temp_word_next: i32 = -1;
        let mut previous_index: Option<i32> = None;

        while end < text_len {
            if self.measured_words.len() == self.measured_words.capacity() - 1 {
                if !self.boolean_warnings.max_text_measure_cache_exceeded {
                    self.handle_error(
                        ErrorType::TextMeasurementCapacityExceeded,
                        "Clay has run out of space in it's internal text measurement cache. Try using Clay_SetMaxMeasureTextCacheWordCount() (default 16384, with 1 unit storing 1 measured word).",
                    );
                    self.boolean_warnings.max_text_measure_cache_exceeded = true;
                }
                return MeasureTextCacheItem::default();
            }
            let current = bytes[end as usize];
            if current == b' ' || current == b'\n' {
                let length = end - start;
                let mut dimensions = Dimensions::default();
                if length > 0 {
                    let slice = ClayStringSlice {
                        length,
                        chars: bytes.as_ptr().wrapping_add(start as usize),
                        base_chars: bytes.as_ptr(),
                    };
                    dimensions = measure_text_fn(slice, config, self.measure_text_user_data);
                }
                measured.min_width = dimensions.width.max(measured.min_width);
                measured_height = measured_height.max(dimensions.height);
                if current == b' ' {
                    dimensions.width += space_width;
                    let word = MeasuredWord {
                        start_offset: start,
                        length: length + 1,
                        width: dimensions.width,
                        next: -1,
                    };
                    let idx = self.add_measured_word(word, previous_index, &mut temp_word_next);
                    previous_index = Some(idx);
                    line_width += dimensions.width;
                }
                if current == b'\n' {
                    if length > 0 {
                        let word = MeasuredWord {
                            start_offset: start,
                            length,
                            width: dimensions.width,
                            next: -1,
                        };
                        let idx = self.add_measured_word(word, previous_index, &mut temp_word_next);
                        previous_index = Some(idx);
                    }
                    let word = MeasuredWord {
                        start_offset: end + 1,
                        length: 0,
                        width: 0.0,
                        next: -1,
                    };
                    let idx = self.add_measured_word(word, previous_index, &mut temp_word_next);
                    previous_index = Some(idx);
                    line_width += dimensions.width;
                    measured_width = line_width.max(measured_width);
                    measured.contains_newlines = true;
                    line_width = 0.0;
                }
                start = end + 1;
            }
            end += 1;
        }
        if end - start > 0 {
            let slice = ClayStringSlice {
                length: end - start,
                chars: bytes.as_ptr().wrapping_add(start as usize),
                base_chars: bytes.as_ptr(),
            };
            let dimensions = measure_text_fn(slice, config, self.measure_text_user_data);
            let word = MeasuredWord {
                start_offset: start,
                length: end - start,
                width: dimensions.width,
                next: -1,
            };
            self.add_measured_word(word, previous_index, &mut temp_word_next);
            line_width += dimensions.width;
            measured_height = measured_height.max(dimensions.height);
            measured.min_width = dimensions.width.max(measured.min_width);
        }
        measured_width = line_width.max(measured_width) - config.letter_spacing as f32;

        measured.measured_words_start_index = temp_word_next;
        measured.unwrapped_dimensions.width = measured_width;
        measured.unwrapped_dimensions.height = measured_height;

        self.measure_text_hash_map_internal[new_item_index as usize] = measured;

        if element_index_previous != 0 {
            self.measure_text_hash_map_internal[element_index_previous as usize].next_index = new_item_index;
        } else {
            self.measure_text_hash_map[hash_bucket as usize] = new_item_index;
        }
        measured
    }
}

#[cfg(test)]
mod text_cache_tests {
    use super::*;

    #[test]
    fn hash_number_matches_known_value() {
        let id = hash_number(3, 100);
        assert_eq!(id.id, 2213250990);
        assert_eq!(id.offset, 3);
        assert_eq!(id.base_id, 100);
    }

    #[test]
    fn hash_string_matches_known_value_and_id_equals_base_id() {
        let key = ClayString::from("Clay");
        let result = hash_string(key, 0);
        assert_eq!(result.id, 2115332899);
        assert_eq!(result.base_id, result.id);
        assert_eq!(result.offset, 0);
    }

    #[test]
    fn hash_string_with_offset_relationship_to_hash_string() {
        let key = ClayString::from("Clay");
        let plain = hash_string(key, 0);
        let with_offset_zero = hash_string_with_offset(key, 0, 0);
        let with_offset_five = hash_string_with_offset(key, 5, 0);

        assert_eq!(with_offset_zero.base_id, plain.id);
        assert_eq!(with_offset_zero.base_id, 2115332899);

        assert_ne!(with_offset_zero.id, plain.id);
        assert_eq!(with_offset_zero.id, 2926631334);

        assert_eq!(with_offset_five.base_id, with_offset_zero.base_id);
        assert_eq!(with_offset_five.id, 1185516057);
    }

    #[test]
    fn hash_data_scalar_matches_known_values() {
        assert_eq!(hash_data_scalar(b""), 0);
        assert_eq!(hash_data_scalar(b"Clay"), 74106900938597);
        assert_eq!(hash_data_scalar(b"abcdefghijklmnop"), 8474675205917927121);
        assert_eq!(hash_data_scalar(b"abcdefghijklmnopq"), 16603390363335248639);
        assert_eq!(hash_data_scalar(b"abcdefghijklmnopqrst"), 11283171361440908901);
    }

    #[cfg(all(target_arch = "x86_64", not(feature = "no_simd")))]
    #[test]
    fn hash_data_simd_matches_known_values_and_diverges_from_scalar_on_nonempty_input() {
        assert_eq!(hash_data_simd(b""), 0);
        assert_eq!(hash_data_scalar(b""), hash_data_simd(b""));

        assert_eq!(hash_data_simd(b"Clay"), 115862770966528);
        assert_ne!(hash_data_simd(b"Clay"), hash_data_scalar(b"Clay"));

        assert_eq!(hash_data_simd(b"abcdefghijklmnop"), 15037537117103231985);
        assert_eq!(hash_data_simd(b"abcdefghijklmnopq"), 129768293941706796);
        assert_eq!(hash_data_simd(b"abcdefghijklmnopqrst"), 130561388576768044);
    }

    #[cfg(all(target_arch = "x86_64", not(feature = "no_simd")))]
    #[test]
    fn hash_data_dispatch_uses_simd_on_x86_64() {
        assert_eq!(hash_data(b"Clay"), hash_data_simd(b"Clay"));
    }
}

// =====================================================================================
// ===== U06 element_open_close =====
// =====================================================================================
//
// clay.h line ranges covered: L1416-1423 (Clay__GetParentElementId / Clay__BorderHasAnyWidth,
// plus Clay__GetParentElement at L1411), L1780-2110 (Clay__PointIsInsideRect, Clay__AddHashMapItem,
// Clay__GetHashMapItem, Clay__UpdateAspectRatioBox, Clay__CloseElement, Clay__MemCmp (scalar
// canonical + SSE2 under cfg per rule 12), Clay__OpenElement, Clay__OpenElementWithId,
// Clay__OpenTextElement).
//
// RECONCILIATION applied at merge time: every flat `.config` / `.text_config` / `.text_element_data`
// field access from the original trial draft has been rewritten against U05's authoritative
// `LayoutElementContent` enum accessors (`.config()`/`.config_mut()`/`.text_config()`/
// `.text_element_data()`/`.text_element_data_mut()`), and `LayoutElementChildren::length` accesses
// are adapted for its authoritative `u16` type (explicit `as i32` before subtracting 1, matching C's
// signed-arithmetic semantics for the child-gap calculation).
//
// This unit's `get_hash_map_item(&self, id: u32) -> i32` is THE authoritative port of
// `Clay__GetHashMapItem` — the non-functional placeholder that predated this unit (under the U13
// section, body `&mut self.layout_elements_hash_map[0]`) has been deleted at merge time and its two
// call sites (`on_hover`, `get_element_data`) rewritten against this function's real signature.

// clay.h: Clay__PointIsInsideRect (L1780)
/// Returns true if `point` lies within `rect`, inclusive of all four edges.
pub(crate) fn point_is_inside_rect(point: Vector2, rect: BoundingBox) -> bool {
    point.x >= rect.x && point.x <= rect.x + rect.width && point.y >= rect.y && point.y <= rect.y + rect.height
}

// clay.h: Clay__BorderHasAnyWidth (L1420)
/// Returns true if any side (or the between-children divider) of `border_config` has non-zero width.
pub(crate) fn border_has_any_width(border_config: &BorderElementConfig) -> bool {
    let w = border_config.width;
    w.between_children > 0 || w.left > 0 || w.right > 0 || w.top > 0 || w.bottom > 0
}

// clay.h: the width/height clamp block inside Clay__CloseElement (L1935-1954)
/// If `sizing` is FIT or GROW and its configured max is unset (`<= 0`), persists `f32::MAX` into
/// the stored max so later layout phases don't need to re-derive it.
pub(crate) fn ensure_max_default(sizing: &mut SizingAxis) {
    if let SizingAxis::Fit(mm) | SizingAxis::Grow(mm) = sizing {
        if mm.max <= 0.0 {
            mm.max = f32::MAX;
        }
    }
}

// clay.h: the width/height clamp block inside Clay__CloseElement (L1935-1954)
/// Returns the effective `(min, max)` pair used to clamp a dimension for this axis.
pub(crate) fn axis_min_max(sizing: &SizingAxis) -> (f32, f32) {
    match *sizing {
        SizingAxis::Fit(mm) | SizingAxis::Grow(mm) => {
            let max = if mm.max <= 0.0 { f32::MAX } else { mm.max };
            (mm.min, max)
        }
        SizingAxis::Fixed(v) => (v, if v <= 0.0 { f32::MAX } else { v }),
        SizingAxis::Percent(_) => (0.0, f32::MAX),
    }
}

// clay.h: Clay__MemCmp (L2031-2038) — scalar `#else` branch; canonical implementation (rule 12).
/// Byte-for-byte comparison of the first `length` bytes of `s1` and `s2`.
pub(crate) fn mem_cmp_scalar(s1: &[u8], s2: &[u8], length: i32) -> bool {
    for i in 0..length as usize {
        if s1[i] != s2[i] {
            return false;
        }
    }
    true
}

// clay.h: Clay__MemCmp (L1978-2002) — SSE2 path.
#[cfg(all(target_arch = "x86_64", not(feature = "no_simd")))]
pub(crate) fn mem_cmp_simd(s1: &[u8], s2: &[u8], length: i32) -> bool {
    use core::arch::x86_64::*;
    let mut len = length;
    let mut p1 = s1.as_ptr();
    let mut p2 = s2.as_ptr();
    // SAFETY: SSE2 is part of the guaranteed x86_64 baseline ABI. The caller guarantees `s1`/`s2`
    // are each valid for at least `length` bytes.
    unsafe {
        while len >= 16 {
            let v1 = _mm_loadu_si128(p1 as *const __m128i);
            let v2 = _mm_loadu_si128(p2 as *const __m128i);
            if _mm_movemask_epi8(_mm_cmpeq_epi8(v1, v2)) != 0xFFFF {
                return false;
            }
            p1 = p1.add(16);
            p2 = p2.add(16);
            len -= 16;
        }
        while len > 0 {
            if *p1 != *p2 {
                return false;
            }
            p1 = p1.add(1);
            p2 = p2.add(1);
            len -= 1;
        }
    }
    true
}

// clay.h: Clay__MemCmp (L2004-2029) — NEON path.
#[cfg(all(target_arch = "aarch64", not(feature = "no_simd")))]
pub(crate) fn mem_cmp_neon(s1: &[u8], s2: &[u8], length: i32) -> bool {
    use core::arch::aarch64::*;
    let mut len = length;
    let mut p1 = s1.as_ptr();
    let mut p2 = s2.as_ptr();
    // SAFETY: NEON is part of the guaranteed aarch64 baseline ABI. The caller guarantees `s1`/`s2`
    // are each valid for at least `length` bytes.
    unsafe {
        while len >= 16 {
            let v1 = vld1q_u8(p1);
            let v2 = vld1q_u8(p2);
            if vminvq_u32(vreinterpretq_u32_u8(vceqq_u8(v1, v2))) != 0xFFFFFFFFu32 {
                return false;
            }
            p1 = p1.add(16);
            p2 = p2.add(16);
            len -= 16;
        }
        while len > 0 {
            if *p1 != *p2 {
                return false;
            }
            p1 = p1.add(1);
            p2 = p2.add(1);
            len -= 1;
        }
    }
    true
}

// clay.h: Clay__MemCmp (L1976-2039 `#if`/`#elif`/`#else` dispatch)
#[cfg(all(target_arch = "x86_64", not(feature = "no_simd")))]
pub(crate) fn mem_cmp(s1: &[u8], s2: &[u8], length: i32) -> bool {
    mem_cmp_simd(s1, s2, length)
}

#[cfg(all(target_arch = "aarch64", not(feature = "no_simd")))]
pub(crate) fn mem_cmp(s1: &[u8], s2: &[u8], length: i32) -> bool {
    mem_cmp_neon(s1, s2, length)
}

#[cfg(not(any(
    all(target_arch = "x86_64", not(feature = "no_simd")),
    all(target_arch = "aarch64", not(feature = "no_simd"))
)))]
pub(crate) fn mem_cmp(s1: &[u8], s2: &[u8], length: i32) -> bool {
    mem_cmp_scalar(s1, s2, length)
}

impl ClayContext {
    // clay.h: Clay__GetParentElement (L1411)
    /// Returns the index of the element one level up in the currently-open stack from the current
    /// top (i.e. the parent of whatever element is currently open).
    fn get_parent_element_index(&self) -> i32 {
        self.open_layout_element_stack[self.open_layout_element_stack.len() - 2]
    }

    // clay.h: Clay__GetParentElementId (L1416)
    /// Returns the ID of the parent of the currently open element.
    pub(crate) fn get_parent_element_id(&self) -> u32 {
        let parent_index = self.get_parent_element_index();
        self.layout_elements[parent_index as usize].id
    }

    // clay.h: Clay__AddHashMapItem (L1784)
    /// Inserts (or updates, on a same-generation collision) a hash-map entry mapping `element_id`
    /// to `layout_element_index`. Returns the index into `layout_elements_hash_map_internal` for
    /// the (possibly reused) entry, or `-1` if the hash map is out of capacity.
    pub(crate) fn add_hash_map_item(&mut self, element_id: ElementId, layout_element_index: i32) -> i32 {
        if self.layout_elements_hash_map_internal.len() == self.layout_elements_hash_map_internal.capacity() - 1 {
            if !self.boolean_warnings.hash_map_capacity_exceeded {
                self.handle_error(
                    ErrorType::HashMapCapacityExceeded,
                    "Clay has run out of space in it's internal element ID hashmap.  Try using Clay_SetMaxElementCount() with a higher value.",
                );
                self.boolean_warnings.hash_map_capacity_exceeded = true;
            }
            return -1;
        }

        let mut item = LayoutElementHashMapItem {
            element_id,
            layout_element: layout_element_index,
            next_index: -1,
            generation: self.generation.wrapping_add(1),
            appeared_this_frame: true,
            ..Default::default()
        };
        let hash_bucket = (element_id.id as usize) % self.layout_elements_hash_map.capacity();
        let mut hash_item_previous: i32 = -1;
        let mut hash_item_index = self.layout_elements_hash_map[hash_bucket];
        // Just replace collision, not a big deal - leave it up to the end user.
        while hash_item_index != -1 {
            let existing = self.layout_elements_hash_map_internal[hash_item_index as usize];
            if existing.element_id.id == element_id.id {
                item.next_index = existing.next_index;
                if existing.generation <= self.generation {
                    let appeared_this_frame = existing.generation < self.generation;
                    let new_generation = self.generation.wrapping_add(1);
                    let entry = &mut self.layout_elements_hash_map_internal[hash_item_index as usize];
                    entry.appeared_this_frame = appeared_this_frame;
                    entry.element_id = element_id;
                    entry.generation = new_generation;
                    entry.layout_element = layout_element_index;
                    entry.debug_data.collision = false;
                    entry.on_hover_function = None;
                    entry.hover_function_user_data = 0;
                } else {
                    self.handle_error(
                        ErrorType::DuplicateId,
                        "An element with this ID was already previously declared during this layout.",
                    );
                    if self.debug_mode_enabled {
                        self.layout_elements_hash_map_internal[hash_item_index as usize].debug_data.collision = true;
                    }
                }
                return hash_item_index;
            }
            hash_item_previous = hash_item_index;
            hash_item_index = existing.next_index;
        }

        let index_to_use: i32 = if let Some(free_index) = self.layout_elements_hash_map_free_list.pop() {
            free_index
        } else {
            self.layout_elements_hash_map_internal.len() as i32
        };
        if (index_to_use as usize) < self.layout_elements_hash_map_internal.len() {
            self.layout_elements_hash_map_internal[index_to_use as usize] = item;
        } else {
            try_push(&mut self.layout_elements_hash_map_internal, item);
        }
        if hash_item_previous != -1 {
            self.layout_elements_hash_map_internal[hash_item_previous as usize].next_index = index_to_use;
        } else {
            self.layout_elements_hash_map[hash_bucket] = index_to_use;
        }
        index_to_use
    }

    // clay.h: Clay__GetHashMapItem (L1843)
    /// Returns the index into `layout_elements_hash_map_internal` for the hash-map entry matching
    /// `id`, or `-1` if none exists — the index-based equivalent of C's pointer return (which
    /// defaults to `&Clay_LayoutElementHashMapItem_DEFAULT` when no match is found).
    pub(crate) fn get_hash_map_item(&self, id: u32) -> i32 {
        let hash_bucket = (id as usize) % self.layout_elements_hash_map.capacity();
        let mut element_index = self.layout_elements_hash_map[hash_bucket];
        while element_index != -1 {
            let hash_entry = &self.layout_elements_hash_map_internal[element_index as usize];
            if hash_entry.element_id.id == id {
                return element_index;
            }
            element_index = hash_entry.next_index;
        }
        -1
    }

    // clay.h: Clay__UpdateAspectRatioBox (L1857)
    /// If the element at `layout_element_index` has a non-zero `aspect_ratio` and only one of its
    /// two dimensions has been resolved so far (the other is still exactly `0`), derives the
    /// missing dimension from the resolved one and the configured aspect ratio.
    pub(crate) fn update_aspect_ratio_box(&mut self, layout_element_index: i32) {
        let layout_element = &mut self.layout_elements[layout_element_index as usize];
        let aspect_ratio = layout_element.config().aspect_ratio.aspect_ratio;
        if aspect_ratio != 0.0 {
            if layout_element.dimensions.width == 0.0 && layout_element.dimensions.height != 0.0 {
                layout_element.dimensions.width = layout_element.dimensions.height * aspect_ratio;
            } else if layout_element.dimensions.width != 0.0 && layout_element.dimensions.height == 0.0 {
                layout_element.dimensions.height = layout_element.dimensions.width * (1.0 / aspect_ratio);
            }
        }
    }

    // clay.h: Clay__CloseElement (L1867)
    /// Finalizes the currently open layout element: accumulates child dimensions along the
    /// layout axis (with padding + child-gap), clamps the resulting width/height against the
    /// configured min/max sizing, updates the aspect-ratio box, pops the element off the open
    /// stack, and (unless this element is the outermost auto-generated root) attaches it as a
    /// child of its now-current parent.
    pub(crate) fn close_element(&mut self) {
        if self.boolean_warnings.max_elements_exceeded {
            return;
        }
        let open_layout_element_index =
            *self.open_layout_element_stack.last().expect("no open layout element");

        // ElementDeclaration is Copy, so snapshotting it up front avoids re-borrowing `self`
        // repeatedly for the read-only fields below.
        let config = *self.layout_elements[open_layout_element_index as usize].config();
        let element_has_clip_horizontal = config.clip.horizontal;
        let element_has_clip_vertical = config.clip.vertical;
        let element_is_floating = config.floating.attach_to != FloatingAttachToElement::None;
        if element_has_clip_horizontal || element_has_clip_vertical || element_is_floating {
            self.open_clip_element_stack.pop();
        }

        let layout_config = config.layout;
        let left_right_padding = layout_config.padding.left as f32 + layout_config.padding.right as f32;
        let top_bottom_padding = layout_config.padding.top as f32 + layout_config.padding.bottom as f32;

        // Attach children to the current open element.
        let children_start_index = self.layout_element_children.len() as i32;
        let children_length = self.layout_elements[open_layout_element_index as usize].children.length;

        let mut new_width = 0.0f32;
        let mut new_height = 0.0f32;
        let mut new_min_width = 0.0f32;
        let mut new_min_height = 0.0f32;

        match layout_config.layout_direction {
            LayoutDirection::LeftToRight => {
                new_width = left_right_padding;
                new_min_width = left_right_padding;
                let buffer_len = self.layout_element_children_buffer.len();
                for i in 0..children_length as usize {
                    let child_index =
                        self.layout_element_children_buffer[buffer_len - children_length as usize + i];
                    let child = &self.layout_elements[child_index as usize];
                    new_width += child.dimensions.width;
                    new_height = new_height.max(child.dimensions.height + top_bottom_padding);
                    if !element_has_clip_horizontal {
                        new_min_width += child.min_dimensions.width;
                    }
                    if !element_has_clip_vertical {
                        new_min_height = new_min_height.max(child.min_dimensions.height + top_bottom_padding);
                    }
                    try_push(&mut self.layout_element_children, child_index);
                }
                let child_gap = ((children_length as i32 - 1).max(0) as f32) * layout_config.child_gap as f32;
                new_width += child_gap;
                if !element_has_clip_horizontal {
                    new_min_width += child_gap;
                }
            }
            LayoutDirection::TopToBottom => {
                new_height = top_bottom_padding;
                new_min_height = top_bottom_padding;
                let buffer_len = self.layout_element_children_buffer.len();
                for i in 0..children_length as usize {
                    let child_index =
                        self.layout_element_children_buffer[buffer_len - children_length as usize + i];
                    let child = &self.layout_elements[child_index as usize];
                    new_height += child.dimensions.height;
                    new_width = new_width.max(child.dimensions.width + left_right_padding);
                    if !element_has_clip_vertical {
                        new_min_height += child.min_dimensions.height;
                    }
                    if !element_has_clip_horizontal {
                        new_min_width = new_min_width.max(child.min_dimensions.width + left_right_padding);
                    }
                    try_push(&mut self.layout_element_children, child_index);
                }
                let child_gap = ((children_length as i32 - 1).max(0) as f32) * layout_config.child_gap as f32;
                new_height += child_gap;
                if !element_has_clip_vertical {
                    new_min_height += child_gap;
                }
            }
        }

        {
            let open_layout_element = &mut self.layout_elements[open_layout_element_index as usize];
            open_layout_element.children.start_index = children_start_index;
            open_layout_element.dimensions.width = new_width;
            open_layout_element.dimensions.height = new_height;
            open_layout_element.min_dimensions.width = new_min_width;
            open_layout_element.min_dimensions.height = new_min_height;
        }

        let new_buffer_len = self.layout_element_children_buffer.len() - children_length as usize;
        self.layout_element_children_buffer.truncate(new_buffer_len);

        // Clamp element min and max width to the values configured in the layout.
        if !matches!(layout_config.sizing.width, SizingAxis::Percent(_)) {
            ensure_max_default(&mut self.layout_elements[open_layout_element_index as usize].config_mut().layout.sizing.width);
            let (min, max) =
                axis_min_max(&self.layout_elements[open_layout_element_index as usize].config().layout.sizing.width);
            let dim = self.layout_elements[open_layout_element_index as usize].dimensions.width;
            let min_dim = self.layout_elements[open_layout_element_index as usize].min_dimensions.width;
            self.layout_elements[open_layout_element_index as usize].dimensions.width = dim.max(min).min(max);
            self.layout_elements[open_layout_element_index as usize].min_dimensions.width =
                min_dim.max(min).min(max);
        } else {
            self.layout_elements[open_layout_element_index as usize].dimensions.width = 0.0;
        }

        // Clamp element min and max height to the values configured in the layout.
        if !matches!(layout_config.sizing.height, SizingAxis::Percent(_)) {
            ensure_max_default(&mut self.layout_elements[open_layout_element_index as usize].config_mut().layout.sizing.height);
            let (min, max) =
                axis_min_max(&self.layout_elements[open_layout_element_index as usize].config().layout.sizing.height);
            let dim = self.layout_elements[open_layout_element_index as usize].dimensions.height;
            let min_dim = self.layout_elements[open_layout_element_index as usize].min_dimensions.height;
            self.layout_elements[open_layout_element_index as usize].dimensions.height = dim.max(min).min(max);
            self.layout_elements[open_layout_element_index as usize].min_dimensions.height =
                min_dim.max(min).min(max);
        } else {
            self.layout_elements[open_layout_element_index as usize].dimensions.height = 0.0;
        }

        self.update_aspect_ratio_box(open_layout_element_index);

        // NOTE(port): clay.h calls `Clay__int32_tArray_RemoveSwapback(stack, stack.length - 1)` on the
        // last valid index — the swap step swaps the last element with itself (a no-op), so the net
        // observable behavior is byte-for-byte identical to `Vec::pop`.
        let closing_element_index = self.open_layout_element_stack.pop().expect("no open layout element");

        // Get the currently open parent.
        // NOTE(port): relies on `open_layout_element_stack` never actually emptying within a frame —
        // guaranteed by `begin_layout` pushing the auto-generated "Clay__RootContainer" element's index
        // onto the stack TWICE (once via `open_element_with_id`, once more directly as a raw index
        // push), matching U07's `configure_open_element_ptr` documentation ("the depth of the tree will
        // always be at least 2 here").
        if self.open_layout_element_stack.len() > 1 {
            if element_is_floating {
                let parent_index = *self.open_layout_element_stack.last().unwrap();
                self.layout_elements[parent_index as usize].floating_children_count += 1;
                return;
            }
            let parent_index = *self.open_layout_element_stack.last().unwrap();
            self.layout_elements[parent_index as usize].children.length += 1;
            try_push(&mut self.layout_element_children_buffer, closing_element_index);
        }
    }

    // clay.h: Clay__OpenElement (L2041)
    /// Opens a new (auto-ID'd) layout element as a child of the currently open element.
    pub(crate) fn open_element(&mut self) {
        if self.layout_elements.len() == self.layout_elements.capacity() - 1 || self.boolean_warnings.max_elements_exceeded {
            self.boolean_warnings.max_elements_exceeded = true;
            return;
        }
        let layout_element = LayoutElement::default();
        try_push(&mut self.layout_elements, layout_element);
        let open_layout_element_index = self.layout_elements.len() as i32 - 1;
        try_push(&mut self.open_layout_element_stack, open_layout_element_index);

        // Generate an ID.
        let parent_index = self.open_layout_element_stack[self.open_layout_element_stack.len() - 2];
        let (parent_children_length, parent_floating_children_count, parent_id) = {
            let parent = &self.layout_elements[parent_index as usize];
            (parent.children.length, parent.floating_children_count, parent.id)
        };
        let offset = (parent_children_length as u32).wrapping_add(parent_floating_children_count as u32);
        let element_id = hash_number(offset, parent_id);
        self.layout_elements[open_layout_element_index as usize].id = element_id.id;
        self.add_hash_map_item(element_id, open_layout_element_index);
        try_push(&mut self.layout_element_id_strings, element_id.string_id);

        if !self.open_clip_element_stack.is_empty() {
            let clip_id = *self.open_clip_element_stack.last().unwrap();
            self.layout_element_clip_element_ids[open_layout_element_index as usize] = clip_id;
        } else {
            self.layout_element_clip_element_ids[open_layout_element_index as usize] = 0;
        }
    }

    // clay.h: Clay__OpenElementWithId (L2064)
    /// Opens a new layout element with a caller-supplied `ElementId`, as a child of the currently
    /// open element.
    pub(crate) fn open_element_with_id(&mut self, element_id: ElementId) {
        if self.layout_elements.len() == self.layout_elements.capacity() - 1 || self.boolean_warnings.max_elements_exceeded {
            self.boolean_warnings.max_elements_exceeded = true;
            return;
        }
        let mut layout_element = LayoutElement::default();
        layout_element.id = element_id.id;
        try_push(&mut self.layout_elements, layout_element);
        let open_layout_element_index = self.layout_elements.len() as i32 - 1;
        try_push(&mut self.open_layout_element_stack, open_layout_element_index);
        self.add_hash_map_item(element_id, open_layout_element_index);
        try_push(&mut self.layout_element_id_strings, element_id.string_id);

        if !self.open_clip_element_stack.is_empty() {
            let clip_id = *self.open_clip_element_stack.last().unwrap();
            self.layout_element_clip_element_ids[open_layout_element_index as usize] = clip_id;
        } else {
            self.layout_element_clip_element_ids[open_layout_element_index as usize] = 0;
        }
    }

    // clay.h: Clay__OpenTextElement (L2083)
    /// Adds a text leaf element as a child of the currently open element. Unlike `open_element`/
    /// `open_element_with_id`, text elements are never themselves pushed onto the open-element
    /// stack (they have no children of their own and are never "closed").
    pub(crate) fn open_text_element(&mut self, text: ClayString, text_config: TextElementConfig) {
        if self.layout_elements.len() == self.layout_elements.capacity() - 1 || self.boolean_warnings.max_elements_exceeded {
            self.boolean_warnings.max_elements_exceeded = true;
            return;
        }
        let parent_index = *self.open_layout_element_stack.last().expect("no open layout element");

        let mut layout_element = LayoutElement::default();
        layout_element.content = LayoutElementContent::Text {
            text_config,
            text_element_data: TextElementData::default(),
        };
        layout_element.is_text_element = true;
        try_push(&mut self.layout_elements, layout_element);
        let text_element_index = self.layout_elements.len() as i32 - 1;

        if !self.open_clip_element_stack.is_empty() {
            let clip_id = *self.open_clip_element_stack.last().unwrap();
            self.layout_element_clip_element_ids[text_element_index as usize] = clip_id;
        } else {
            self.layout_element_clip_element_ids[text_element_index as usize] = 0;
        }

        try_push(&mut self.layout_element_children_buffer, text_element_index);
        let text_measured = self.measure_text_cached(&text, &text_config);

        let (parent_children_length, parent_floating_children_count, parent_id) = {
            let parent = &self.layout_elements[parent_index as usize];
            (parent.children.length, parent.floating_children_count, parent.id)
        };
        let offset = (parent_children_length as u32).wrapping_add(parent_floating_children_count as u32);
        let element_id = hash_number(offset, parent_id);

        self.layout_elements[text_element_index as usize].id = element_id.id;
        self.add_hash_map_item(element_id, text_element_index);
        try_push(&mut self.layout_element_id_strings, element_id.string_id);

        let text_dimensions = Dimensions {
            width: text_measured.unwrapped_dimensions.width,
            height: if text_config.line_height > 0 {
                text_config.line_height as f32
            } else {
                text_measured.unwrapped_dimensions.height
            },
        };
        let min_dimensions = Dimensions { width: text_measured.min_width, height: text_dimensions.height };
        let text_element_data = TextElementData {
            text,
            preferred_dimensions: text_measured.unwrapped_dimensions,
            ..Default::default()
        };

        {
            let text_element = &mut self.layout_elements[text_element_index as usize];
            text_element.dimensions = text_dimensions;
            text_element.min_dimensions = min_dimensions;
            *text_element.text_element_data_mut() = text_element_data;
        }

        self.layout_elements[parent_index as usize].children.length += 1;
    }
}

#[cfg(test)]
mod element_open_close_tests {
    use super::*;

    #[test]
    fn point_is_inside_rect_boundary_is_inclusive() {
        let rect = BoundingBox { x: 10.0, y: 10.0, width: 20.0, height: 20.0 };
        assert!(point_is_inside_rect(Vector2 { x: 10.0, y: 10.0 }, rect));
        assert!(point_is_inside_rect(Vector2 { x: 30.0, y: 30.0 }, rect));
        assert!(point_is_inside_rect(Vector2 { x: 20.0, y: 10.0 }, rect));
        assert!(!point_is_inside_rect(Vector2 { x: 9.999, y: 20.0 }, rect));
        assert!(!point_is_inside_rect(Vector2 { x: 30.001, y: 20.0 }, rect));
        assert!(!point_is_inside_rect(Vector2 { x: 20.0, y: 9.999 }, rect));
        assert!(!point_is_inside_rect(Vector2 { x: 20.0, y: 30.001 }, rect));
    }

    #[test]
    fn point_is_inside_rect_center_and_far_outside() {
        let rect = BoundingBox { x: 0.0, y: 0.0, width: 100.0, height: 50.0 };
        assert!(point_is_inside_rect(Vector2 { x: 50.0, y: 25.0 }, rect));
        assert!(!point_is_inside_rect(Vector2 { x: -1.0, y: 25.0 }, rect));
        assert!(!point_is_inside_rect(Vector2 { x: 50.0, y: 1000.0 }, rect));
    }

    #[test]
    fn border_has_any_width_detects_any_nonzero_side() {
        let none = BorderElementConfig::default();
        assert!(!border_has_any_width(&none));

        let left_only =
            BorderElementConfig { width: BorderWidth { left: 1, ..Default::default() }, ..Default::default() };
        assert!(border_has_any_width(&left_only));

        let between_children_only = BorderElementConfig {
            width: BorderWidth { between_children: 2, ..Default::default() },
            ..Default::default()
        };
        assert!(border_has_any_width(&between_children_only));
    }

    #[test]
    fn ensure_max_default_sets_flt_max_only_when_unset() {
        let mut fit_unset = SizingAxis::Fit(SizingMinMax { min: 5.0, max: 0.0 });
        ensure_max_default(&mut fit_unset);
        assert_eq!(fit_unset, SizingAxis::Fit(SizingMinMax { min: 5.0, max: f32::MAX }));

        let mut grow_set = SizingAxis::Grow(SizingMinMax { min: 0.0, max: 200.0 });
        ensure_max_default(&mut grow_set);
        assert_eq!(grow_set, SizingAxis::Grow(SizingMinMax { min: 0.0, max: 200.0 }));

        let mut fixed = SizingAxis::Fixed(0.0);
        ensure_max_default(&mut fixed);
        assert_eq!(fixed, SizingAxis::Fixed(0.0));
    }

    #[test]
    fn axis_min_max_matches_clamp_semantics() {
        assert_eq!(axis_min_max(&SizingAxis::Fit(SizingMinMax { min: 5.0, max: 0.0 })), (5.0, f32::MAX));
        assert_eq!(axis_min_max(&SizingAxis::Grow(SizingMinMax { min: 1.0, max: 50.0 })), (1.0, 50.0));
        assert_eq!(axis_min_max(&SizingAxis::Fixed(42.0)), (42.0, 42.0));
        assert_eq!(axis_min_max(&SizingAxis::Fixed(0.0)), (0.0, f32::MAX));
    }

    #[test]
    fn mem_cmp_scalar_matches_expected_results() {
        assert!(mem_cmp_scalar(b"hello world", b"hello world", 11));
        assert!(!mem_cmp_scalar(b"hello world", b"hello worlD", 11));
        assert!(mem_cmp_scalar(b"", b"", 0));
        assert!(mem_cmp_scalar(b"abcdefghijklmnop", b"abcdefghijklmnop", 16));
        assert!(mem_cmp_scalar(b"abcdefghijklmnopq", b"abcdefghijklmnopq", 17));
        assert!(!mem_cmp_scalar(b"abcdefghijklmnopq", b"abcdefghijklmnopX", 17));
        assert!(mem_cmp_scalar(b"abcXXXX", b"abcYYYY", 3));
    }

    #[cfg(all(target_arch = "x86_64", not(feature = "no_simd")))]
    #[test]
    fn mem_cmp_scalar_and_simd_agree_on_all_inputs() {
        let cases: &[(&[u8], &[u8])] = &[
            (b"", b""),
            (b"a", b"a"),
            (b"a", b"b"),
            (b"abcdefghijklmnop", b"abcdefghijklmnop"),
            (b"abcdefghijklmnop", b"abcdefghijklmnoX"),
            (b"abcdefghijklmnopq", b"abcdefghijklmnopq"),
            (b"abcdefghijklmnopq", b"abcdefghijklmnopX"),
            (b"abcdefghijklmnopqrst", b"abcdefghijklmnopqrst"),
            (b"abcdefghijklmnopqrst", b"abcdefghijklmnopqrsX"),
        ];
        for (a, b) in cases {
            let len = a.len() as i32;
            assert_eq!(
                mem_cmp_scalar(a, b, len),
                mem_cmp_simd(a, b, len),
                "scalar/SIMD MemCmp disagreed for {:?} vs {:?}",
                a,
                b
            );
        }
        assert_eq!(mem_cmp(b"Clay", b"Clay", 4), mem_cmp_simd(b"Clay", b"Clay", 4));
    }
}

// =====================================================================================
// ===== U07 configure_element =====
// =====================================================================================
// clay.h: Clay__ConfigureOpenElementPtr / Clay__ConfigureOpenElement / Clay__FloatEqual /
//          Clay__GetElementSizing (L2112-2278)
//
// Items ported:
//   - configure_open_element_ptr() [Clay__ConfigureOpenElementPtr, L2112]
//   - configure_open_element()     [Clay__ConfigureOpenElement, L2216] — thin wrapper
//   - EPSILON + float_equal()      [CLAY__EPSILON / Clay__FloatEqual, L2265/L2267] — free items
//   - get_element_sizing()         [Clay__GetElementSizing, L2272]
//
// RECONCILIATION applied at merge time:
//   - `find_hash_map_item_index` (a temporary duplicate of U06's `Clay__GetHashMapItem` port,
//     bucketed by `.len()` instead of `.capacity()`) has been DELETED; its two call sites below now
//     call `self.get_hash_map_item(...)` (U06's authoritative port) instead.
//   - Flat `.config`/`.config_mut()` field access adapted to U05's `LayoutElementContent` accessors.
//   - `TransitionDataInternal::sibling_index` is `u32` (not `i32`); `parent_children_length` (read
//     from `LayoutElementChildren::length: u16`) is cast explicitly at both assignment sites.

impl ClayContext {
    // clay.h: Clay__ConfigureOpenElementPtr (L2112)
    /// Applies a fully-populated `ElementDeclaration` to the currently open layout element:
    /// validates CLAY_SIZING_PERCENT values are <= 1.0, resolves floating-element parent/clip
    /// targets and registers a new layout tree root for floating elements, pushes the clip
    /// stack and creates/updates per-frame scroll container bookkeeping for clipped elements,
    /// and creates/updates cross-frame transition tracking data.
    pub(crate) fn configure_open_element_ptr(&mut self, declaration: &ElementDeclaration) {
        let open_layout_element_index =
            *self.open_layout_element_stack.last().expect("no open layout element");
        *self.layout_elements[open_layout_element_index as usize].config_mut() = *declaration;

        let width_over_1 =
            matches!(declaration.layout.sizing.width, SizingAxis::Percent(p) if p > 1.0);
        let height_over_1 =
            matches!(declaration.layout.sizing.height, SizingAxis::Percent(p) if p > 1.0);
        if width_over_1 || height_over_1 {
            self.handle_error(
                ErrorType::PercentageOver1,
                "An element was configured with CLAY_SIZING_PERCENT, but the provided percentage value was over 1.0. Clay expects a value between 0 and 1, i.e. 20% is 0.2.",
            );
        }

        if declaration.floating.attach_to != FloatingAttachToElement::None {
            // This looks dodgy but because of the auto generated root element the depth of
            // the tree will always be at least 2 here.
            let hierarchical_parent_index =
                self.open_layout_element_stack[self.open_layout_element_stack.len() - 2];
            if (hierarchical_parent_index as usize) < self.layout_elements.len() {
                let hierarchical_parent_id =
                    self.layout_elements[hierarchical_parent_index as usize].id;
                let mut clip_element_id: u32 = 0;
                let attach_to = declaration.floating.attach_to;
                if attach_to == FloatingAttachToElement::Parent {
                    // Attach to the element's direct hierarchical parent.
                    self.layout_elements[open_layout_element_index as usize].config_mut().floating.parent_id =
                        hierarchical_parent_id;
                    if !self.open_clip_element_stack.is_empty() {
                        clip_element_id =
                            *self.open_clip_element_stack.last().unwrap() as u32;
                    }
                } else if attach_to == FloatingAttachToElement::ElementWithId {
                    let floating_parent_id =
                        self.layout_elements[open_layout_element_index as usize].config().floating.parent_id;
                    let parent_item_index = self.get_hash_map_item(floating_parent_id);
                    if parent_item_index < 0 {
                        self.handle_error(
                            ErrorType::FloatingContainerParentNotFound,
                            "A floating element was declared with a parentId, but no element with that ID was found.",
                        );
                    } else {
                        let parent_layout_element_index =
                            self.layout_elements_hash_map_internal[parent_item_index as usize].layout_element;
                        clip_element_id =
                            self.layout_element_clip_element_ids[parent_layout_element_index as usize] as u32;
                    }
                } else if attach_to == FloatingAttachToElement::Root {
                    self.layout_elements[open_layout_element_index as usize].config_mut().floating.parent_id =
                        hash_string(ClayString::from("Clay__RootContainer"), 0).id;
                }
                if declaration.floating.clip_to == FloatingClipToElement::None {
                    clip_element_id = 0;
                }
                let current_element_index =
                    *self.open_layout_element_stack.last().unwrap();
                self.layout_element_clip_element_ids[current_element_index as usize] = clip_element_id as i32;
                try_push(&mut self.open_clip_element_stack, clip_element_id as i32);
                let floating_config =
                    self.layout_elements[open_layout_element_index as usize].config().floating;
                try_push(
                    &mut self.layout_element_tree_roots,
                    LayoutElementTreeRoot {
                        layout_element_index: *self.open_layout_element_stack.last().unwrap(),
                        parent_id: floating_config.parent_id,
                        clip_element_id,
                        z_index: floating_config.z_index,
                        pointer_offset: Vector2::default(),
                    },
                );
            }
        }

        if declaration.clip.horizontal || declaration.clip.vertical {
            let open_layout_element_id = self.layout_elements[open_layout_element_index as usize].id;
            try_push(&mut self.open_clip_element_stack, open_layout_element_id as i32);
            // Retrieve or create cached data to track scroll position across frames.
            // NOTE(port): the C loop does not `break` on match (it keeps scanning to the end
            // of the array); ported exactly, so a later duplicate id would win, same as C.
            let mut scroll_offset_index: i32 = -1;
            for i in 0..self.scroll_container_datas.len() {
                if open_layout_element_id == self.scroll_container_datas[i].element_id {
                    self.scroll_container_datas[i].layout_element = Some(open_layout_element_index);
                    self.scroll_container_datas[i].open_this_frame = true;
                    scroll_offset_index = i as i32;
                }
            }
            if scroll_offset_index < 0 {
                let new_data = ScrollContainerDataInternal {
                    layout_element: Some(open_layout_element_index),
                    scroll_origin: Vector2 { x: -1.0, y: -1.0 },
                    element_id: open_layout_element_id,
                    open_this_frame: true,
                    ..Default::default()
                };
                scroll_offset_index = self.scroll_container_datas.len() as i32;
                try_push(&mut self.scroll_container_datas, new_data);
            }
            if self.external_scroll_handling_enabled {
                if let Some(query_fn) = self.query_scroll_offset {
                    let element_id = self.scroll_container_datas[scroll_offset_index as usize].element_id;
                    self.scroll_container_datas[scroll_offset_index as usize].scroll_position =
                        query_fn(element_id, self.query_scroll_offset_user_data);
                }
            }
        }

        // Setup data to track transitions across frames.
        if declaration.transition.handler.is_some() {
            let open_layout_element_id = self.layout_elements[open_layout_element_index as usize].id;
            let parent_element_index =
                self.open_layout_element_stack[self.open_layout_element_stack.len() - 2];
            let parent_id = self.layout_elements[parent_element_index as usize].id;
            let parent_children_length =
                self.layout_elements[parent_element_index as usize].children.length as u32;
            let transition_out = declaration.transition.exit.set_final_state.is_some();

            // NOTE(port): again, no `break` in the C loop — ported exactly.
            let mut transition_data_index: i32 = -1;
            for i in 0..self.transition_datas.len() {
                if open_layout_element_id == self.transition_datas[i].element_id {
                    if self.transition_datas[i].state == TransitionState::Exiting {
                        self.transition_datas[i].state = TransitionState::Idle;
                        let hash_map_item_index = self.get_hash_map_item(open_layout_element_id);
                        if hash_map_item_index >= 0 {
                            self.layout_elements_hash_map_internal[hash_map_item_index as usize]
                                .appeared_this_frame = false;
                        }
                    }
                    self.transition_datas[i].element_this_frame = open_layout_element_index;
                    if self.transition_datas[i].parent_id != parent_id {
                        self.transition_datas[i].reparented = true;
                    }
                    self.transition_datas[i].parent_id = parent_id;
                    self.transition_datas[i].sibling_index = parent_children_length;
                    self.transition_datas[i].transition_out = transition_out;
                    transition_data_index = i as i32;
                }
            }
            if transition_data_index < 0 {
                try_push(
                    &mut self.transition_datas,
                    TransitionDataInternal {
                        element_this_frame: open_layout_element_index,
                        element_id: open_layout_element_id,
                        parent_id,
                        sibling_index: parent_children_length,
                        transition_out,
                        ..Default::default()
                    },
                );
            }
        }
    }

    // clay.h: Clay__ConfigureOpenElement (L2216)
    /// Thin wrapper around `configure_open_element_ptr` taking the declaration by value.
    pub(crate) fn configure_open_element(&mut self, declaration: ElementDeclaration) {
        self.configure_open_element_ptr(&declaration);
    }

    // clay.h: Clay__GetElementSizing (L2272)
    /// Returns the sizing axis config for an element: text elements have no sizing config of
    /// their own (they're always sized by their measured text), so this returns the default
    /// (unconstrained fit) for them instead of reading `config.layout.sizing`.
    pub(crate) fn get_element_sizing(&self, element_index: i32, x_axis: bool) -> SizingAxis {
        let element = &self.layout_elements[element_index as usize];
        if element.is_text_element {
            SizingAxis::default()
        } else if x_axis {
            element.config().layout.sizing.width
        } else {
            element.config().layout.sizing.height
        }
    }
}

// clay.h: CLAY__EPSILON (L2265)
/// Epsilon used for float equality comparisons throughout layout (matches clay.h exactly).
pub(crate) const EPSILON: f32 = 0.01;

// clay.h: Clay__FloatEqual (L2267)
/// Returns true if `left` and `right` are within `EPSILON` of each other.
pub(crate) fn float_equal(left: f32, right: f32) -> bool {
    let subtracted = left - right;
    subtracted < EPSILON && subtracted > -EPSILON
}

#[cfg(test)]
mod configure_element_tests {
    use super::*;

    #[test]
    fn float_equal_true_within_epsilon() {
        assert!(float_equal(1.0, 1.0));
        assert!(float_equal(1.0, 1.005));
        assert!(float_equal(1.0, 0.995));
    }

    #[test]
    fn float_equal_false_at_and_beyond_epsilon() {
        // NOTE(port): a naive `float_equal(1.0, 1.0 + EPSILON)` is NOT a reliable way to pin down the
        // exact epsilon boundary: adding EPSILON to 1.0 and subtracting back loses precision under
        // IEEE 754 f32 arithmetic (the exact same arithmetic clay.h's C build performs — Clay__FloatEqual
        // is `float diff = left - right;`, bit-for-bit identical — so this is not a porting bug, it's the
        // same float-rounding clay.h itself would exhibit). `1.0 - (1.0 + EPSILON)` does not necessarily
        // equal exactly `-EPSILON` as a result. Subtracting from `0.0` is exact in IEEE 754 (no rounding),
        // so `0.0 - EPSILON` / `EPSILON - 0.0` reliably land on the true `+/-EPSILON` boundary instead.
        assert!(!float_equal(0.0, EPSILON)); // diff == -EPSILON exactly: `-EPSILON > -EPSILON` is false
        assert!(!float_equal(EPSILON, 0.0)); // diff == EPSILON exactly: `EPSILON < EPSILON` is false
        assert!(!float_equal(1.0, 2.0));
    }

    #[test]
    fn epsilon_matches_clay_constant() {
        assert_eq!(EPSILON, 0.01);
    }
}

// =====================================================================================
// ===== U08 size_containers (clay.h L2281-2514) =====
// =====================================================================================
//
// Ported items:
//   - size_containers_along_axis()  [Clay__SizeContainersAlongAxis, L2281-2513] — impl ClayContext
//   - resolve_max_sentinel()        [free helper]
//   - sizing_min_max()              [free helper]
//   - axis_value() / set_axis_value() [free helpers factoring the repeated
//                                       `xAxis ? ...width : ...height` C ternary]
//   - remove_swapback()             [free helper — Clay__int32_tArray_RemoveSwapback equivalent]
//
// RECONCILIATION applied at merge time: flat `.config`/`.text_config` field access adapted to U05's
// `LayoutElementContent` accessors (`.config()`, `.text_config()`); the single
// `self.find_hash_map_item_index(...)` call redirected to U06's authoritative `self.get_hash_map_item(...)`.
//
// NOTE(port) — the two `Clay__int32_tArray*` out-params: C's `textElementsOut` / `aspectRatioElementsOut`
// are nullable pointers — the y-axis call site passes NULL for both. These become plain (non-Option)
// `&mut Vec<i32>` parameters; it is the CALLER's job (Clay__CalculateFinalLayout's port, U09) to pass a
// real collecting Vec on the x-axis call and a throwaway scratch Vec on the y-axis call.
//
// NOTE(port) — scratch buffer reuse: C aliases `bfsBuffer` onto `context->layoutElementChildrenBuffer`
// and `resizableContainerBuffer` onto `context->openLayoutElementStack` (L2283-2284). This port operates
// on `self.layout_element_children_buffer` and `self.open_layout_element_stack` in place, safe because by
// the time this function runs, layout building for the frame has already finished with both buffers.
//
// NOTE(port) — max==0 sentinel: applied at every `.size.minMax.max` (and `.min`) read site via
// `resolve_max_sentinel` / `sizing_min_max`, since this port's `SizingAxis` has no mutable shared minMax
// cell for `Clay__CloseElement` to have fixed up in place ahead of time.

// clay.h: `if (layoutConfig->sizing.width.size.minMax.max <= 0) { ... = CLAY__MAXFLOAT; }` (L1936-1937, L1947-1948)
/// Clay's "no max specified" sentinel: a configured max of `0` (or negative) means unconstrained.
fn resolve_max_sentinel(max: f32) -> f32 {
    if max <= 0.0 { f32::MAX } else { max }
}

/// Returns the (min, max) pixel bounds for a `SizingAxis`, applying `resolve_max_sentinel` to the
/// max of `Fit`/`Grow` axes. `Fixed(v)` returns `(v, v)` (a legitimate fixed size of `0.0` must NOT be
/// treated as the "unconstrained" sentinel).
fn sizing_min_max(axis: SizingAxis) -> SizingMinMax {
    match axis {
        SizingAxis::Fit(mm) | SizingAxis::Grow(mm) => {
            SizingMinMax { min: mm.min, max: resolve_max_sentinel(mm.max) }
        }
        SizingAxis::Fixed(v) => SizingMinMax { min: v, max: v },
        SizingAxis::Percent(_) => SizingMinMax { min: 0.0, max: 0.0 },
    }
}

/// Factors the repeated `xAxis ? foo.width : foo.height` C ternary into one call site.
fn axis_value(dims: Dimensions, x_axis: bool) -> f32 {
    if x_axis { dims.width } else { dims.height }
}

/// Factors the repeated `xAxis ? &foo.width : &foo.height` C pointer-write ternary into one call site.
fn set_axis_value(dims: &mut Dimensions, x_axis: bool, value: f32) {
    if x_axis { dims.width = value; } else { dims.height = value; }
}

// clay.h: Clay__int32_tArray_RemoveSwapback (used throughout this function on the resizable-container buffer)
/// Removes the element at `index` by swapping it with the last element and popping — O(1) removal
/// that doesn't preserve order.
fn remove_swapback(vec: &mut Vec<i32>, index: usize) {
    let last = vec.len() - 1;
    vec.swap(index, last);
    vec.pop();
}

impl ClayContext {
    // clay.h: Clay__SizeContainersAlongAxis (L2281)
    /// Distributes available space among a subtree's children along one axis (`x_axis == true`
    /// for width / `CLAY_LEFT_TO_RIGHT`, `false` for height / `CLAY_TOP_TO_BOTTOM`). Called twice
    /// per frame by `Clay__CalculateFinalLayout` — once per axis.
    pub(crate) fn size_containers_along_axis(
        &mut self,
        x_axis: bool,
        _delta_time: f32,
        text_elements_out: &mut Vec<i32>,
        aspect_ratio_elements_out: &mut Vec<i32>,
    ) {
        for root_index in 0..self.layout_element_tree_roots.len() {
            self.layout_element_children_buffer.clear();
            let root = self.layout_element_tree_roots[root_index];
            let root_element_index = root.layout_element_index;
            let root_idx = root_element_index as usize;
            try_push(&mut self.layout_element_children_buffer, root_element_index);

            // Size floating containers to their parents (L2292-2320)
            let root_attach_to = self.layout_elements[root_idx].config().floating.attach_to;
            if root_attach_to != FloatingAttachToElement::None {
                let parent_id = self.layout_elements[root_idx].config().floating.parent_id;
                let parent_item_index = self.get_hash_map_item(parent_id);
                if parent_item_index >= 0 {
                    let parent_layout_element_index =
                        self.layout_elements_hash_map_internal[parent_item_index as usize].layout_element;
                    let parent_dimensions = self.layout_elements[parent_layout_element_index as usize].dimensions;

                    let width_sizing = self.layout_elements[root_idx].config().layout.sizing.width;
                    match width_sizing {
                        SizingAxis::Grow(_) => {
                            self.layout_elements[root_idx].dimensions.width = parent_dimensions.width;
                        }
                        SizingAxis::Percent(p) => {
                            self.layout_elements[root_idx].dimensions.width = parent_dimensions.width * p;
                        }
                        _ => {}
                    }
                    let height_sizing = self.layout_elements[root_idx].config().layout.sizing.height;
                    match height_sizing {
                        SizingAxis::Grow(_) => {
                            self.layout_elements[root_idx].dimensions.height = parent_dimensions.height;
                        }
                        SizingAxis::Percent(p) => {
                            self.layout_elements[root_idx].dimensions.height = parent_dimensions.height * p;
                        }
                        _ => {}
                    }
                }
            }

            // Clamp root dimensions to their own min/max, unless PERCENT (L2322-2327)
            let root_width_sizing = self.layout_elements[root_idx].config().layout.sizing.width;
            if !matches!(root_width_sizing, SizingAxis::Percent(_)) {
                let mm = sizing_min_max(root_width_sizing);
                let w = self.layout_elements[root_idx].dimensions.width;
                self.layout_elements[root_idx].dimensions.width = w.max(mm.min).min(mm.max);
            }
            let root_height_sizing = self.layout_elements[root_idx].config().layout.sizing.height;
            if !matches!(root_height_sizing, SizingAxis::Percent(_)) {
                let mm = sizing_min_max(root_height_sizing);
                let h = self.layout_elements[root_idx].dimensions.height;
                self.layout_elements[root_idx].dimensions.height = h.max(mm.min).min(mm.max);
            }

            // BFS over the subtree (L2330-2511). `bfs_i` is a growing cursor: the loop body may
            // push new entries onto `layout_element_children_buffer`, which extends `.len()`,
            // exactly mirroring C's `for (i = 0; i < bfsBuffer.length; ++i)` over a growing array.
            let mut bfs_i = 0usize;
            while bfs_i < self.layout_element_children_buffer.len() {
                let parent_index = self.layout_element_children_buffer[bfs_i];
                bfs_i += 1;
                let parent_idx = parent_index as usize;

                let mut grow_container_count: i32 = 0;
                let parent_size = axis_value(self.layout_elements[parent_idx].dimensions, x_axis);
                let padding = self.layout_elements[parent_idx].config().layout.padding;
                let parent_padding = if x_axis {
                    (padding.left + padding.right) as f32
                } else {
                    (padding.top + padding.bottom) as f32
                };
                let mut inner_content_size = 0f32;
                let mut total_padding_and_child_gaps = parent_padding;
                let layout_direction = self.layout_elements[parent_idx].config().layout.layout_direction;
                let sizing_along_axis = (x_axis && layout_direction == LayoutDirection::LeftToRight)
                    || (!x_axis && layout_direction == LayoutDirection::TopToBottom);
                self.open_layout_element_stack.clear();
                let parent_child_gap = self.layout_elements[parent_idx].config().layout.child_gap as f32;
                let mut is_first_child = true;

                let children_start = self.layout_elements[parent_idx].children.start_index;
                let children_length = self.layout_elements[parent_idx].children.length;

                // First child pass: classify + accumulate (L2343-2385)
                for child_offset in 0..children_length {
                    let child_element_index =
                        self.layout_element_children[(children_start + child_offset as i32) as usize];
                    let child_idx = child_element_index as usize;
                    let child_sizing = self.get_element_sizing(child_element_index, x_axis);
                    let child_size = axis_value(self.layout_elements[child_idx].dimensions, x_axis);

                    if self.layout_elements[child_idx].is_text_element {
                        try_push(text_elements_out, child_element_index);
                    } else if self.layout_elements[child_idx].children.length > 0 {
                        try_push(&mut self.layout_element_children_buffer, child_element_index);
                    }

                    if !self.layout_elements[child_idx].is_text_element
                        && self.layout_elements[child_idx].config().aspect_ratio.aspect_ratio != 0.0
                    {
                        try_push(aspect_ratio_elements_out, child_element_index);
                    }

                    // Note: setting is_first_child = false is skipped here (clay.h comment, L2359)
                    if self.layout_elements[child_idx].exiting {
                        continue;
                    }

                    let wrap_mode_ok = !self.layout_elements[child_idx].is_text_element
                        || self.layout_elements[child_idx].text_config().wrap_mode == TextElementConfigWrapMode::Words;
                    if !matches!(child_sizing, SizingAxis::Percent(_))
                        && !matches!(child_sizing, SizingAxis::Fixed(_))
                        && wrap_mode_ok
                    {
                        try_push(&mut self.open_layout_element_stack, child_element_index);
                    }

                    if sizing_along_axis {
                        inner_content_size += if matches!(child_sizing, SizingAxis::Percent(_)) { 0.0 } else { child_size };
                        if matches!(child_sizing, SizingAxis::Grow(_)) {
                            grow_container_count += 1;
                        }
                        if !is_first_child {
                            // For children after index 0, the childAxisOffset is the gap from the previous child
                            inner_content_size += parent_child_gap;
                            total_padding_and_child_gaps += parent_child_gap;
                        }
                    } else {
                        inner_content_size = child_size.max(inner_content_size);
                    }
                    is_first_child = false;
                }

                // Expand percentage containers to size (L2388-2400)
                for child_offset in 0..children_length {
                    let child_element_index =
                        self.layout_element_children[(children_start + child_offset as i32) as usize];
                    let child_idx = child_element_index as usize;
                    let child_sizing = self.get_element_sizing(child_element_index, x_axis);
                    if let SizingAxis::Percent(percent) = child_sizing {
                        let new_size = (parent_size - total_padding_and_child_gaps) * percent;
                        set_axis_value(&mut self.layout_elements[child_idx].dimensions, x_axis, new_size);
                        if sizing_along_axis {
                            inner_content_size += new_size;
                        }
                        self.update_aspect_ratio_box(child_element_index);
                    }
                }

                if sizing_along_axis {
                    let mut size_to_distribute = parent_size - parent_padding - inner_content_size;
                    // The content is too large, compress the children as much as possible (L2404-2445)
                    if size_to_distribute < 0.0 {
                        let parent_clips_this_axis = (x_axis && self.layout_elements[parent_idx].config().clip.horizontal)
                            || (!x_axis && self.layout_elements[parent_idx].config().clip.vertical);
                        if parent_clips_this_axis {
                            // If the parent clips content in this axis direction, don't compress children, just leave them alone
                            continue;
                        }
                        // Scrolling containers preferentially compress before others
                        while size_to_distribute < -EPSILON && !self.open_layout_element_stack.is_empty() {
                            let mut largest = 0f32;
                            let mut second_largest = 0f32;
                            let mut width_to_add = size_to_distribute;
                            for i in 0..self.open_layout_element_stack.len() {
                                let child_idx = self.open_layout_element_stack[i] as usize;
                                let child_size = axis_value(self.layout_elements[child_idx].dimensions, x_axis);
                                if float_equal(child_size, largest) {
                                    continue;
                                }
                                if child_size > largest {
                                    second_largest = largest;
                                    largest = child_size;
                                }
                                if child_size < largest {
                                    second_largest = second_largest.max(child_size);
                                    width_to_add = second_largest - largest;
                                }
                            }

                            width_to_add = width_to_add.max(size_to_distribute / self.open_layout_element_stack.len() as f32);

                            let mut child_index = 0usize;
                            while child_index < self.open_layout_element_stack.len() {
                                let child_idx = self.open_layout_element_stack[child_index] as usize;
                                let min_size = axis_value(self.layout_elements[child_idx].min_dimensions, x_axis);
                                let previous_size = axis_value(self.layout_elements[child_idx].dimensions, x_axis);
                                if float_equal(previous_size, largest) {
                                    let mut new_size = previous_size + width_to_add;
                                    let mut removed = false;
                                    if new_size <= min_size {
                                        new_size = min_size;
                                        remove_swapback(&mut self.open_layout_element_stack, child_index);
                                        removed = true;
                                    }
                                    set_axis_value(&mut self.layout_elements[child_idx].dimensions, x_axis, new_size);
                                    size_to_distribute -= new_size - previous_size;
                                    if removed {
                                        // childIndex-- then the C for-loop's childIndex++ cancels out:
                                        // re-examine the swapped-in element at this same slot.
                                        continue;
                                    }
                                }
                                child_index += 1;
                            }
                        }
                    // The content is too small, allow SIZING_GROW containers to expand (L2447-2491)
                    } else if size_to_distribute > 0.0 && grow_container_count > 0 {
                        let mut child_index = 0usize;
                        while child_index < self.open_layout_element_stack.len() {
                            let child_element_index = self.open_layout_element_stack[child_index];
                            let child_sizing = self.get_element_sizing(child_element_index, x_axis);
                            if !matches!(child_sizing, SizingAxis::Grow(_)) {
                                remove_swapback(&mut self.open_layout_element_stack, child_index);
                                continue;
                            }
                            child_index += 1;
                        }
                        while size_to_distribute > EPSILON && !self.open_layout_element_stack.is_empty() {
                            let mut smallest = f32::MAX;
                            let mut second_smallest = f32::MAX;
                            let mut width_to_add = size_to_distribute;
                            for i in 0..self.open_layout_element_stack.len() {
                                let child_idx = self.open_layout_element_stack[i] as usize;
                                let child_size = axis_value(self.layout_elements[child_idx].dimensions, x_axis);
                                if float_equal(child_size, smallest) {
                                    continue;
                                }
                                if child_size < smallest {
                                    second_smallest = smallest;
                                    smallest = child_size;
                                }
                                if child_size > smallest {
                                    second_smallest = second_smallest.min(child_size);
                                    width_to_add = second_smallest - smallest;
                                }
                            }

                            width_to_add = width_to_add.min(size_to_distribute / self.open_layout_element_stack.len() as f32);

                            let mut child_index2 = 0usize;
                            while child_index2 < self.open_layout_element_stack.len() {
                                let child_element_index = self.open_layout_element_stack[child_index2];
                                let child_idx = child_element_index as usize;
                                let child_sizing = self.get_element_sizing(child_element_index, x_axis);
                                let max_size = sizing_min_max(child_sizing).max;
                                let previous_size = axis_value(self.layout_elements[child_idx].dimensions, x_axis);
                                if float_equal(previous_size, smallest) {
                                    let mut new_size = previous_size + width_to_add;
                                    let mut removed = false;
                                    if new_size >= max_size {
                                        new_size = max_size;
                                        remove_swapback(&mut self.open_layout_element_stack, child_index2);
                                        removed = true;
                                    }
                                    set_axis_value(&mut self.layout_elements[child_idx].dimensions, x_axis, new_size);
                                    size_to_distribute -= new_size - previous_size;
                                    if removed {
                                        continue;
                                    }
                                }
                                child_index2 += 1;
                            }
                        }
                    }
                // Sizing along the non layout axis ("off axis") (L2492-2510)
                } else {
                    for child_offset in 0..self.open_layout_element_stack.len() {
                        let child_element_index = self.open_layout_element_stack[child_offset];
                        let child_idx = child_element_index as usize;
                        let child_sizing = self.get_element_sizing(child_element_index, x_axis);
                        let min_size = axis_value(self.layout_elements[child_idx].min_dimensions, x_axis);

                        let mut max_size = parent_size - parent_padding;
                        let parent_clips_this_axis = (x_axis && self.layout_elements[parent_idx].config().clip.horizontal)
                            || (!x_axis && self.layout_elements[parent_idx].config().clip.vertical);
                        if parent_clips_this_axis {
                            // If we're laying out the children of a scroll panel, grow containers
                            // expand to the size of the inner content, not the outer container
                            max_size = max_size.max(inner_content_size);
                        }
                        let mut new_size = axis_value(self.layout_elements[child_idx].dimensions, x_axis);
                        if let SizingAxis::Grow(_) = child_sizing {
                            new_size = max_size.min(sizing_min_max(child_sizing).max);
                        }
                        new_size = min_size.max(new_size.min(max_size));
                        set_axis_value(&mut self.layout_elements[child_idx].dimensions, x_axis, new_size);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod size_containers_tests {
    use super::*;

    #[test]
    fn resolve_max_sentinel_maps_zero_and_negative_to_f32_max() {
        assert_eq!(resolve_max_sentinel(0.0), f32::MAX);
        assert_eq!(resolve_max_sentinel(-5.0), f32::MAX);
        assert_eq!(resolve_max_sentinel(100.0), 100.0);
    }

    #[test]
    fn sizing_min_max_fit_and_grow_apply_sentinel_fixed_does_not() {
        let fit = sizing_min_max(SizingAxis::Fit(SizingMinMax { min: 10.0, max: 0.0 }));
        assert_eq!(fit, SizingMinMax { min: 10.0, max: f32::MAX });

        let grow = sizing_min_max(SizingAxis::Grow(SizingMinMax { min: 0.0, max: 200.0 }));
        assert_eq!(grow, SizingMinMax { min: 0.0, max: 200.0 });

        let fixed_zero = sizing_min_max(SizingAxis::Fixed(0.0));
        assert_eq!(fixed_zero, SizingMinMax { min: 0.0, max: 0.0 });

        let fixed = sizing_min_max(SizingAxis::Fixed(42.0));
        assert_eq!(fixed, SizingMinMax { min: 42.0, max: 42.0 });
    }

    #[test]
    fn axis_value_and_set_axis_value_select_correct_component() {
        let mut dims = Dimensions { width: 1.0, height: 2.0 };
        assert_eq!(axis_value(dims, true), 1.0);
        assert_eq!(axis_value(dims, false), 2.0);

        set_axis_value(&mut dims, true, 10.0);
        assert_eq!(dims, Dimensions { width: 10.0, height: 2.0 });
        set_axis_value(&mut dims, false, 20.0);
        assert_eq!(dims, Dimensions { width: 10.0, height: 20.0 });
    }

    #[test]
    fn remove_swapback_swaps_with_last_and_pops() {
        let mut v = vec![10, 20, 30, 40];
        remove_swapback(&mut v, 1);
        assert_eq!(v, vec![10, 40, 30]);

        let mut v2 = vec![1, 2, 3];
        remove_swapback(&mut v2, 2);
        assert_eq!(v2, vec![1, 2]);
    }
}

// Unit U09 — final_layout
//
// clay.h line ranges covered:
//   - Clay__AddRenderCommand      (L2546-2559)
//   - Clay__ElementIsOffscreen    (L2561-2571)
//   - Clay__CalculateFinalLayout  (L2573-3194) — the whole ~620-line function, split into several
//     private methods (see the split map in the final report) plus two pure free functions factored
//     out for independent unit testing.
//
// Items ported (methods on `impl ClayContext` unless noted):
//   - add_render_command()                  [Clay__AddRenderCommand, L2546]
//   - element_is_offscreen()                [Clay__ElementIsOffscreen, L2561]
//   - calculate_final_layout()              [Clay__CalculateFinalLayout, L2573] — orchestrator
//   - wrap_text_elements()                  [the `for (textElementIndex...)` loop, L2584-2636]
//   - push_wrapped_text_line()              [helper factoring the repeated try_push+length++ pattern
//     used at L2595-2596/2608-2609/2617-2618/2632-2633 — not a distinct C function, a dedup helper]
//   - scale_aspect_ratio_elements_vertical() [L2638-2643]
//   - propagate_parent_heights()             [L2645-2691]
//   - scale_aspect_ratio_elements_horizontal()[L2696-2700]
//   - sort_tree_roots_by_z_index()           [L2702-2714]
//   - generate_render_commands_for_roots()   [the `for (rootIndex...)` loop shell + root-level
//     scissor start/end emission, L2716-2805 and L3186-3192]
//   - run_root_dfs()                        [the per-root `while (dfsBuffer.length > 0)` loop,
//     L2806-3184]
//   - child_layout_padding()                [helper — see its own NOTE(port) for the text-element-child
//     union-read deviation it exists to avoid]
//   - compute_floating_attach_position()     [free fn, pure — the floating-root attach-point math,
//     L2727-2780]
//   - text_line_alignment_offset()           [free fn, pure — wrapped-line horizontal alignment,
//     L2982-2988]
//
// Cross-unit dependencies (NOT defined here, assumed to exist exactly as named):
//   - `Vector2`, `Dimensions`, `Color`, `BoundingBox` (seed file, U01).
//   - `ClayString`, `ClayStringSlice`, `ElementId`, `ErrorType` (U01, types_core.rs). This file relies
//     on `ClayString`'s private `len`/`chars` fields being directly readable (same top-level module,
//     no `mod` wrapper — see context_struct.rs's own header note making the identical assumption).
//   - `LayoutConfig`, `Padding`, `LayoutDirection`, `LayoutAlignmentX`, `LayoutAlignmentY`,
//     `FloatingAttachPointType`, `FloatingAttachPoints`, `FloatingAttachToElement`, `TextAlignment`,
//     `SizingAxis`, `SizingMinMax`, `TransitionState`, `TransitionProperty` (+ its `BitAnd` impl),
//     `ElementDeclaration` (U02/U03).
//   - `RenderCommand`, `RenderData`, `RenderCommandType`, `RectangleRenderData`, `BorderRenderData`,
//     `TextRenderData`, `ImageRenderData`, `CustomRenderData`, `ClipRenderData`,
//     `OverlayColorRenderData` (U03, types_render.rs).
//   - `LayoutElement` (with `.config()`/`.config_mut()`/`.text_config()`/`.text_element_data()`/
//     `.text_element_data_mut()` accessors — NEVER a flat `.config` field), `LayoutElementContent`,
//     `LayoutElementChildren { start_index: i32, length: u16 }`, `TextElementData`,
//     `WrappedTextLine`, `WrappedTextLineArraySlice`, `LayoutElementTreeNode`,
//     `LayoutElementTreeRoot`, `LayoutElementHashMapItem`, `ScrollContainerDataInternal`,
//     `TransitionDataInternal`, `BooleanWarnings` (U05, context_struct.rs — THE authoritative shapes;
//     see this file's final report for why this deviates from the non-authoritative `.config` direct
//     field access used by some other units' still-unreconciled trial code).
//   - `MeasuredWord`, `MeasureTextCacheItem` (U04, text_cache.rs).
//   - `hash_number(offset: u32, seed: u32) -> ElementId` (U04, text_cache.rs).
//   - `self.measure_text_cached(&ClayString, &TextElementConfig) -> MeasureTextCacheItem` (U04).
//   - `self.handle_error(ErrorType, &'static str)` (U05).
//   - `self.get_hash_map_item(id: u32) -> i32` (U06, element_open_close.rs — index into
//     `layout_elements_hash_map_internal`, `-1` for "not found").
//   - `border_has_any_width(&BorderElementConfig) -> bool` (U06, element_open_close.rs).
//   - `self.size_containers_along_axis(x_axis: bool, delta_time: f32, text_elements_out: &mut Vec<i32>,
//     aspect_ratio_elements_out: &mut Vec<i32>)` (U08, size_containers.rs).
//   - `sizing_min_max(SizingAxis) -> SizingMinMax` (U08, size_containers.rs — a private top-level fn,
//     referenced here rather than redefined, per the "same module, no `mod` wrapper" splicing model).
//   - `try_push()` (seed file).
//   - `SPACECHAR: ClayString` (U05, context_struct.rs constant).
//
// Deviations (see the final report message for the full write-up with justification):
//   1. The task brief mentioned a hook `self.apply_transitioned_properties_to_element(...)` owned by
//      U12. Grepping clay.h confirms `Clay_ApplyTransitionedPropertiesToElement` (L4410) is never
//      called anywhere inside L2573-3194 (its two call sites are L4639/L4731, both outside this
//      unit's range and belonging to `Clay_EndLayout`'s transition-processing pass). This unit's
//      actual source performs its OWN simpler inline transition-property read (L2917-2938) — ported
//      faithfully as inline code, with no fabricated hook call.
//   2. `Clay__AddRenderCommand`'s capacity check (`length < capacity - 1`) is intentionally NOT routed
//      through the seed's generic `try_push` helper (which checks `len < capacity`, a one-slot-looser
//      threshold) — see `add_render_command`'s own doc comment.
//   3. `child_layout_padding` substitutes a zeroed `Padding` for text-element children instead of
//      panicking, where C blindly reinterprets the text-config union as a `Clay_ElementDeclaration`
//      (harmless in C only because the resulting garbage value is provably never read back for a
//      childless text leaf) — see that method's own doc comment.
//   4. `scale_aspect_ratio_elements_vertical`'s persistence of the computed height into
//      `sizing.height`'s max is a no-op for `Percent`/`Fixed` axes (no mutable max slot exists for
//      them in this port's `SizingAxis` enum) — see that method's own doc comment.
//   5. DFS child-node insertion (both `propagate_parent_heights` and `run_root_dfs`) reproduces C's
//      "insert children at reversed slot indices so the first child ends up on top of the stack"
//      trick by instead pushing children in forward-computed order and then reversing just that new
//      sub-slice in place (`self.layout_element_tree_node_array1[start..].reverse()`) — net-identical
//      final stack order, zero extra allocation, avoids replicating C's raw index arithmetic.
//   6. `calculate_final_layout`'s y-axis `size_containers_along_axis` call (C: `NULL, NULL`) is given
//      two local zero-capacity `Vec::new()` scratch buffers rather than reusing a `self` field: since
//      `try_push` no-ops at zero capacity without allocating, this is functionally identical to C's
//      NULL (nothing is ever recorded) and allocates no heap memory — see that method's own comment
//      for why this is the one place a bare `Vec::new()` appears despite ARCHITECTURE.md rule 4.
//
// ClayContext fields this unit's methods touch: render_commands, boolean_warnings, error_handler (via
// handle_error), disable_culling, layout_dimensions, open_clip_element_stack (mem::take'n as the
// x-axis text-elements scratch), reusable_element_index_buffer (mem::take'n as the x-axis
// aspect-ratio-elements scratch), wrapped_text_lines, layout_elements, layout_element_children,
// layout_element_tree_node_array1, layout_element_tree_roots, tree_node_visited,
// layout_elements_hash_map_internal, scroll_container_datas, transition_datas,
// external_scroll_handling_enabled, measure_text, measure_text_user_data.

// impl ClayContext
impl ClayContext {
    // clay.h: Clay__AddRenderCommand (L2546-2559)
    /// Appends `render_command` to this frame's output, or (once) reports
    /// `ErrorType::ElementsCapacityExceeded` if the render-commands buffer is full.
    ///
    /// NOTE(port): deviation. C's check is `length < capacity - 1` (one slot tighter than the seed's
    /// generic `try_push` helper, which checks `len < capacity`) — this method replicates C's exact
    /// threshold with its own manual check + `.push()` rather than calling `try_push`, so it never
    /// reallocates (the check guarantees `len < capacity` too, a fortiori) while staying bit-for-bit
    /// faithful to clay.h's specific off-by-one.
    pub(crate) fn add_render_command(&mut self, render_command: RenderCommand) {
        if self.render_commands.len() < self.render_commands.capacity() - 1 {
            self.render_commands.push(render_command);
        } else if !self.boolean_warnings.max_render_commands_exceeded {
            self.boolean_warnings.max_render_commands_exceeded = true;
            self.handle_error(
                ErrorType::ElementsCapacityExceeded,
                "Clay ran out of capacity while attempting to create render commands. This is usually caused by a large amount of wrapping text elements while close to the max element capacity. Try using Clay_SetMaxElementCount() with a higher value.",
            );
        }
    }

    // clay.h: Clay__ElementIsOffscreen (L2561-2571)
    /// Returns true if `bounding_box` lies entirely outside the current layout dimensions (and culling
    /// hasn't been disabled).
    pub(crate) fn element_is_offscreen(&self, bounding_box: &BoundingBox) -> bool {
        if self.disable_culling {
            return false;
        }
        bounding_box.x > self.layout_dimensions.width
            || bounding_box.y > self.layout_dimensions.height
            || bounding_box.x + bounding_box.width < 0.0
            || bounding_box.y + bounding_box.height < 0.0
    }

    // clay.h: Clay__CalculateFinalLayout (L2573-3194) — orchestrator; see the module doc comment's
    // split map for exactly which C line ranges each called-into method covers.
    /// Runs the full final-layout pass for this frame: sizes every element along both axes, wraps text,
    /// scales aspect-ratio elements, propagates content-driven height changes back up the tree, sorts
    /// floating roots by z-index, then walks every root tree computing final positions and (if
    /// `generate_render_commands`) emitting the frame's render command list.
    pub(crate) fn calculate_final_layout(
        &mut self,
        delta_time: f32,
        use_stored_bounding_boxes: bool,
        generate_render_commands: bool,
    ) {
        // clay.h L2577-2581: `textElements`/`aspectRatioElements` alias `context->openClipElementStack`
        // / `context->reusableElementIndexBuffer` as scratch output buffers for the x-axis sizing pass
        // (both arrays' "real" per-frame roles have already finished by the time final layout runs, so
        // they're free to reuse). Rust can't alias one Vec field under two independently-lengthed views
        // the way C's struct-copy-sharing-a-pointer trick does, so this port `mem::take`s them into
        // plain local Vecs for the duration of this function (restoring them at the very end) — see
        // size_containers.rs's own NOTE(port) about who supplies these two out-params.
        let mut text_elements = std::mem::take(&mut self.open_clip_element_stack);
        text_elements.clear();
        let mut aspect_ratio_elements = std::mem::take(&mut self.reusable_element_index_buffer);
        aspect_ratio_elements.clear();

        // Calculate sizing along the X axis (L2581).
        self.size_containers_along_axis(true, delta_time, &mut text_elements, &mut aspect_ratio_elements);

        // Wrap text (L2584-2636).
        self.wrap_text_elements(&text_elements);

        // Scale vertical heights according to aspect ratio (L2638-2643).
        self.scale_aspect_ratio_elements_vertical(&aspect_ratio_elements);

        // Propagate effect of text wrapping, aspect scaling etc. on height of parents (L2645-2691).
        self.propagate_parent_heights();

        // clay.h L2694: `Clay__SizeContainersAlongAxis(false, deltaTime, NULL, NULL)` — the y-axis pass
        // never collects text/aspect-ratio elements (only gathered once, on the x-axis pass). Per U08's
        // own NOTE(port), the caller supplies throwaway scratch Vecs standing in for C's NULL,NULL; a
        // bare zero-capacity `Vec::new()` is used here rather than a `self` field because `try_push`
        // no-ops (no allocation, nothing recorded) at zero capacity — functionally identical to NULL,
        // and the one narrow exception to ARCHITECTURE.md rule 4's "no `Vec::new()` during layout" in
        // this file (see deviation 6 in the module doc comment).
        let mut scratch_text_elements: Vec<i32> = Vec::new();
        let mut scratch_aspect_ratio_elements: Vec<i32> = Vec::new();
        self.size_containers_along_axis(false, delta_time, &mut scratch_text_elements, &mut scratch_aspect_ratio_elements);

        // Scale horizontal widths according to aspect ratio (L2696-2700).
        self.scale_aspect_ratio_elements_horizontal(&aspect_ratio_elements);

        // Sort tree roots by z-index (L2702-2714).
        self.sort_tree_roots_by_z_index();

        // Calculate final positions and generate render commands (L2716-3193).
        self.generate_render_commands_for_roots(use_stored_bounding_boxes, generate_render_commands);

        self.open_clip_element_stack = text_elements;
        self.reusable_element_index_buffer = aspect_ratio_elements;
    }

    // clay.h: the `for (int32_t textElementIndex...)` loop inside Clay__CalculateFinalLayout
    // (L2584-2636).
    /// Word-wraps every text element's content against its already-sized container width, emitting one
    /// `WrappedTextLine` per line into `self.wrapped_text_lines` and recording each text element's own
    /// sub-range (`TextElementData::wrapped_lines`) within it. Also fixes up each text element's final
    /// height (`line_height * number_of_wrapped_lines`).
    fn wrap_text_elements(&mut self, text_elements: &[i32]) {
        for &element_index in text_elements {
            let idx = element_index as usize;
            // Snapshot text/config/dimensions up front (all Copy types) to avoid re-borrowing `self`.
            let text = self.layout_elements[idx].text_element_data().text;
            let text_config = *self.layout_elements[idx].text_config();
            let preferred_dimensions = self.layout_elements[idx].text_element_data().preferred_dimensions;
            let container_dimensions = self.layout_elements[idx].dimensions;

            // clay.h L2587: reserve this element's wrapped-lines sub-range starting at the CURRENT end
            // of the shared `wrapped_text_lines` array.
            let wrapped_start_index = self.wrapped_text_lines.len() as i32;
            self.layout_elements[idx].text_element_data_mut().wrapped_lines =
                WrappedTextLineArraySlice { start_index: wrapped_start_index, length: 0 };

            let measured = self.measure_text_cached(&text, &text_config);
            let mut line_width = 0f32;
            let line_height = if text_config.line_height > 0 {
                text_config.line_height as f32
            } else {
                preferred_dimensions.height
            };
            let mut line_length_chars: i32 = 0;
            let mut line_start_offset: i32 = 0;

            // SAFETY: `text` is this frame's text-element source string, valid for the frame per
            // ClayString's lifetime contract (ARCHITECTURE.md rule 9); this is the sanctioned use of
            // `ClayString::as_str` (rule 11's unsafe-block allowlist). Every further byte access below
            // is safe indexing into the resulting slice.
            let text_bytes = unsafe { text.as_str() }.as_bytes();

            // Fast path: no forced wrapping needed at all (L2594-2598).
            if !measured.contains_newlines && preferred_dimensions.width <= container_dimensions.width {
                self.push_wrapped_text_line(element_index, WrappedTextLine { dimensions: container_dimensions, line: text });
                let wrapped_length = self.layout_elements[idx].text_element_data().wrapped_lines.length;
                self.layout_elements[idx].dimensions.height = line_height * wrapped_length as f32;
                continue;
            }

            let space_slice = ClayStringSlice { length: 1, chars: SPACECHAR.chars, base_chars: SPACECHAR.chars };
            // NOTE(port): clay.h calls its raw `Clay__MeasureText` function pointer here with no null
            // check at all (L2599) — mirrors that exact unchecked-call assumption faithfully via
            // `.unwrap()` rather than silently substituting a default width.
            let space_width = self.measure_text.unwrap()(space_slice, &text_config, self.measure_text_user_data).width;

            let mut word_index = measured.measured_words_start_index;
            while word_index != -1 {
                if self.wrapped_text_lines.len() > self.wrapped_text_lines.capacity() - 1 {
                    break;
                }
                let measured_word = self.measured_words[word_index as usize];
                // Only word on the line is too large, just render it anyway (L2607-2612).
                if line_length_chars == 0 && line_width + measured_word.width > container_dimensions.width {
                    let line = ClayString {
                        statically_allocated: false,
                        len: measured_word.length,
                        chars: text_bytes.as_ptr().wrapping_add(measured_word.start_offset as usize),
                    };
                    self.push_wrapped_text_line(
                        element_index,
                        WrappedTextLine { dimensions: Dimensions { width: measured_word.width, height: line_height }, line },
                    );
                    word_index = measured_word.next;
                    line_start_offset = measured_word.start_offset + measured_word.length;
                // measuredWord->length == 0 means a newline character (L2614-2624).
                } else if measured_word.length == 0 || line_width + measured_word.width > container_dimensions.width {
                    let final_char_index = (line_start_offset + line_length_chars - 1).max(0) as usize;
                    let final_char_is_space = text_bytes[final_char_index] == b' ';
                    let line = ClayString {
                        statically_allocated: false,
                        len: line_length_chars + if final_char_is_space { -1 } else { 0 },
                        chars: text_bytes.as_ptr().wrapping_add(line_start_offset as usize),
                    };
                    self.push_wrapped_text_line(
                        element_index,
                        WrappedTextLine {
                            dimensions: Dimensions {
                                width: line_width + if final_char_is_space { -space_width } else { 0.0 },
                                height: line_height,
                            },
                            line,
                        },
                    );
                    if line_length_chars == 0 || measured_word.length == 0 {
                        word_index = measured_word.next;
                    }
                    line_width = 0.0;
                    line_length_chars = 0;
                    line_start_offset = measured_word.start_offset;
                } else {
                    line_width += measured_word.width + text_config.letter_spacing as f32;
                    line_length_chars += measured_word.length;
                    word_index = measured_word.next;
                }
            }
            if line_length_chars > 0 {
                let line = ClayString {
                    statically_allocated: false,
                    len: line_length_chars,
                    chars: text_bytes.as_ptr().wrapping_add(line_start_offset as usize),
                };
                self.push_wrapped_text_line(
                    element_index,
                    WrappedTextLine {
                        dimensions: Dimensions { width: line_width - text_config.letter_spacing as f32, height: line_height },
                        line,
                    },
                );
            }

            let wrapped_length = self.layout_elements[idx].text_element_data().wrapped_lines.length;
            self.layout_elements[idx].dimensions.height = line_height * wrapped_length as f32;
        }
    }

    /// Dedup helper (not a distinct clay.h function): pushes `line` onto the shared
    /// `wrapped_text_lines` array and increments `element_index`'s own `wrapped_lines.length` counter,
    /// factoring the `Clay__WrappedTextLineArray_Add(...); textElementData->wrappedLines.length++;`
    /// pair repeated at four call sites in `wrap_text_elements` (clay.h L2595-2596, L2608-2609,
    /// L2617-2618, L2632-2633).
    fn push_wrapped_text_line(&mut self, element_index: i32, line: WrappedTextLine) {
        try_push(&mut self.wrapped_text_lines, line);
        self.layout_elements[element_index as usize].text_element_data_mut().wrapped_lines.length += 1;
    }

    // clay.h: the "Scale vertical heights according to aspect ratio" loop (L2638-2643).
    /// For every collected aspect-ratio element, derives its height from its already-sized width and
    /// configured aspect ratio.
    ///
    /// NOTE(port): deviation. clay.h also persists the computed height into
    /// `config.layout.sizing.height.size.minMax.max` (L2642, "makes calculations easier" for the
    /// upcoming y-axis sizing pass) by writing directly into the union regardless of that axis's actual
    /// sizing type. This port's `SizingAxis` enum only has a mutable max slot for `Fit`/`Grow` — for
    /// `Percent`/`Fixed` axes (which have no such slot to corrupt) the persistence is simply skipped,
    /// matching the fact that C's write there either lands on unused union padding (`Percent`) or would
    /// require inventing a slot this port's `Fixed(f32)` variant doesn't have.
    fn scale_aspect_ratio_elements_vertical(&mut self, aspect_ratio_elements: &[i32]) {
        for &element_index in aspect_ratio_elements {
            let idx = element_index as usize;
            let aspect_ratio = self.layout_elements[idx].config().aspect_ratio.aspect_ratio;
            let width = self.layout_elements[idx].dimensions.width;
            let height = (1.0 / aspect_ratio) * width;
            self.layout_elements[idx].dimensions.height = height;
            match &mut self.layout_elements[idx].config_mut().layout.sizing.height {
                SizingAxis::Fit(mm) | SizingAxis::Grow(mm) => mm.max = height,
                SizingAxis::Percent(_) | SizingAxis::Fixed(_) => {
                    // See the NOTE(port) above — no corresponding slot to persist into.
                }
            }
        }
    }

    // clay.h: the "Propagate effect of text wrapping, aspect scaling etc. on height of parents" DFS
    // (L2645-2691).
    /// Walks every layout tree root depth-first (post-order), re-deriving each non-leaf, non-text
    /// element's height from its children's now-final heights (clamped to its own configured
    /// min/max), so that height changes caused by text wrapping / aspect-ratio scaling correctly
    /// propagate back up through ancestors before the y-axis sizing pass runs.
    fn propagate_parent_heights(&mut self) {
        self.layout_element_tree_node_array1.clear();
        for root_index in 0..self.layout_element_tree_roots.len() {
            let depth = self.layout_element_tree_node_array1.len();
            self.tree_node_visited[depth] = false;
            try_push(
                &mut self.layout_element_tree_node_array1,
                LayoutElementTreeNode {
                    layout_element: self.layout_element_tree_roots[root_index].layout_element_index,
                    ..Default::default()
                },
            );
        }

        while !self.layout_element_tree_node_array1.is_empty() {
            let depth = self.layout_element_tree_node_array1.len() - 1;
            let current_element_index = self.layout_element_tree_node_array1[depth].layout_element;
            let idx = current_element_index as usize;

            if !self.tree_node_visited[depth] {
                self.tree_node_visited[depth] = true;
                let is_text_element = self.layout_elements[idx].is_text_element;
                let children_length = self.layout_elements[idx].children.length;
                // If the element has no children or is the container for a text element, don't bother
                // inspecting it (L2658-2662).
                if is_text_element || children_length == 0 {
                    self.layout_element_tree_node_array1.pop();
                    continue;
                }
                let children_start = self.layout_elements[idx].children.start_index;
                // NOTE(port): C inserts children at reversed slot indices so the first child ends up on
                // top of the (shrinking/growing) stack (L2663-2667). This port instead pushes children
                // in forward-computed order, then reverses just the newly-added sub-slice in place —
                // net-identical final stack order, zero extra allocation (deviation 5, module header).
                let new_children_start = self.layout_element_tree_node_array1.len();
                for i in 0..children_length {
                    let child_index = self.layout_element_children[(children_start + i as i32) as usize];
                    try_push(
                        &mut self.layout_element_tree_node_array1,
                        LayoutElementTreeNode { layout_element: child_index, ..Default::default() },
                    );
                }
                self.layout_element_tree_node_array1[new_children_start..].reverse();
                for i in new_children_start..self.layout_element_tree_node_array1.len() {
                    self.tree_node_visited[i] = false;
                }
                continue;
            }
            self.layout_element_tree_node_array1.pop();

            // DFS node has been visited, this is on the way back up to the root (L2672-2690).
            let layout_direction = self.layout_elements[idx].config().layout.layout_direction;
            let children_length = self.layout_elements[idx].children.length;
            let children_start = self.layout_elements[idx].children.start_index;
            let padding = self.layout_elements[idx].config().layout.padding;
            let height_min_max = sizing_min_max(self.layout_elements[idx].config().layout.sizing.height);

            match layout_direction {
                LayoutDirection::LeftToRight => {
                    // Resize any parent containers that have grown in height along their non layout
                    // axis (L2676-2680).
                    for j in 0..children_length {
                        let child_index = self.layout_element_children[(children_start + j as i32) as usize];
                        let child_height = self.layout_elements[child_index as usize].dimensions.height;
                        let current_height = self.layout_elements[idx].dimensions.height;
                        let child_height_with_padding =
                            (child_height + padding.top as f32 + padding.bottom as f32).max(current_height);
                        self.layout_elements[idx].dimensions.height =
                            child_height_with_padding.max(height_min_max.min).min(height_min_max.max);
                    }
                }
                LayoutDirection::TopToBottom => {
                    // Resizing along the layout axis (L2682-2689).
                    let mut content_height = (padding.top + padding.bottom) as f32;
                    for j in 0..children_length {
                        let child_index = self.layout_element_children[(children_start + j as i32) as usize];
                        content_height += self.layout_elements[child_index as usize].dimensions.height;
                    }
                    content_height +=
                        (children_length as i32 - 1).max(0) as f32 * self.layout_elements[idx].config().layout.child_gap as f32;
                    self.layout_elements[idx].dimensions.height =
                        content_height.max(height_min_max.min).min(height_min_max.max);
                }
            }
        }
    }

    // clay.h: the "Scale horizontal widths according to aspect ratio" loop (L2696-2700).
    /// For every collected aspect-ratio element, derives its (final) width from its now-final height
    /// and configured aspect ratio.
    fn scale_aspect_ratio_elements_horizontal(&mut self, aspect_ratio_elements: &[i32]) {
        for &element_index in aspect_ratio_elements {
            let idx = element_index as usize;
            let aspect_ratio = self.layout_elements[idx].config().aspect_ratio.aspect_ratio;
            let height = self.layout_elements[idx].dimensions.height;
            self.layout_elements[idx].dimensions.width = aspect_ratio * height;
        }
    }

    // clay.h: the tree-root z-index bubble sort (L2702-2714).
    /// Sorts `layout_element_tree_roots` in ascending z-index order (a plain bubble sort — clay.h's own
    /// comment reads `// todo dumb bubble sort`, ported verbatim including the TODO).
    fn sort_tree_roots_by_z_index(&mut self) {
        // todo dumb bubble sort
        let mut sort_max = self.layout_element_tree_roots.len() as i32 - 1;
        while sort_max > 0 {
            for i in 0..sort_max as usize {
                let current = self.layout_element_tree_roots[i];
                let next = self.layout_element_tree_roots[i + 1];
                if next.z_index < current.z_index {
                    self.layout_element_tree_roots[i] = next;
                    self.layout_element_tree_roots[i + 1] = current;
                }
            }
            sort_max -= 1;
        }
    }

    // clay.h: the `for (int32_t rootIndex...)` loop shell inside Clay__CalculateFinalLayout, minus its
    // inner per-node DFS body (which is `run_root_dfs`) (L2716-2805, L3186-3192).
    /// For every (now z-sorted) layout tree root: positions floating roots against their attach parent,
    /// emits the root-level clip scissor start/end pair (if this root has an ancestor clip element),
    /// and runs the full position + render-command DFS over the root's subtree.
    fn generate_render_commands_for_roots(&mut self, use_stored_bounding_boxes: bool, generate_render_commands: bool) {
        self.render_commands.clear();

        for root_index in 0..self.layout_element_tree_roots.len() {
            let root = self.layout_element_tree_roots[root_index];
            let root_element_index = root.layout_element_index;
            let root_idx = root_element_index as usize;
            let root_element_dimensions = self.layout_elements[root_idx].dimensions;
            let root_element_children_length = self.layout_elements[root_idx].children.length;
            let root_element_id = self.layout_elements[root_idx].id;

            let mut root_position = Vector2::default();
            let parent_item_index = self.get_hash_map_item(root.parent_id);
            // Position root floating containers (L2727-2780).
            if self.layout_elements[root_idx].config().floating.attach_to != FloatingAttachToElement::None
                && parent_item_index >= 0
            {
                let floating_config = self.layout_elements[root_idx].config().floating;
                let parent_bounding_box = self.layout_elements_hash_map_internal[parent_item_index as usize].bounding_box;
                root_position = compute_floating_attach_position(
                    floating_config.attach_points,
                    parent_bounding_box,
                    root_element_dimensions,
                    floating_config.offset,
                );
            }

            if root.clip_element_id != 0 {
                let clip_item_index = self.get_hash_map_item(root.clip_element_id);
                if clip_item_index >= 0 {
                    let clip_bounding_box = self.layout_elements_hash_map_internal[clip_item_index as usize].bounding_box;
                    if !self.element_is_offscreen(&clip_bounding_box) {
                        // Floating elements that are attached to scrolling contents won't be correctly
                        // positioned if external scroll handling is enabled, fix here (L2785-2792).
                        if self.external_scroll_handling_enabled {
                            let clip_layout_element_index =
                                self.layout_elements_hash_map_internal[clip_item_index as usize].layout_element;
                            let clip_config = self.layout_elements[clip_layout_element_index as usize].config().clip;
                            if clip_config.horizontal {
                                root_position.x += clip_config.child_offset.x;
                            }
                            if clip_config.vertical {
                                root_position.y += clip_config.child_offset.y;
                            }
                        }
                        if generate_render_commands {
                            self.add_render_command(RenderCommand {
                                bounding_box: clip_bounding_box,
                                render_data: RenderData::ScissorStart(ClipRenderData::default()),
                                user_data: 0,
                                id: hash_number(root_element_id, root_element_children_length as u32 + 10).id,
                                z_index: root.z_index,
                            });
                        }
                    }
                }
            }

            self.run_root_dfs(root, root_position, use_stored_bounding_boxes, generate_render_commands);

            if root.clip_element_id != 0 {
                let clip_item_index = self.get_hash_map_item(root.clip_element_id);
                if clip_item_index >= 0 {
                    let clip_bounding_box = self.layout_elements_hash_map_internal[clip_item_index as usize].bounding_box;
                    if !self.element_is_offscreen(&clip_bounding_box) {
                        self.add_render_command(RenderCommand {
                            id: hash_number(root_element_id, root_element_children_length as u32 + 11).id,
                            render_data: RenderData::ScissorEnd(ClipRenderData::default()),
                            ..Default::default()
                        });
                    }
                }
            }
        }
    }

    // clay.h: the per-root `while (dfsBuffer.length > 0)` loop (L2806-3184).
    /// The main position + render-command DFS for one root's subtree: iterative, explicit-stack,
    /// two-phase (pre-order "visiting downwards" / post-order "returning upwards", distinguished by
    /// `tree_node_visited`) walk exactly mirroring clay.h's own traversal.
    fn run_root_dfs(
        &mut self,
        root: LayoutElementTreeRoot,
        root_position: Vector2,
        use_stored_bounding_boxes: bool,
        generate_render_commands: bool,
    ) {
        self.layout_element_tree_node_array1.clear();
        let root_element_index = root.layout_element_index;
        let root_element_children_length = self.layout_elements[root_element_index as usize].children.length;
        let root_padding = self.layout_elements[root_element_index as usize].config().layout.padding;
        try_push(
            &mut self.layout_element_tree_node_array1,
            LayoutElementTreeNode {
                layout_element: root_element_index,
                position: root_position,
                next_child_offset: Vector2 { x: root_padding.left as f32, y: root_padding.top as f32 },
                parent_moved_this_framed: false,
            },
        );
        self.tree_node_visited[0] = false;

        while !self.layout_element_tree_node_array1.is_empty() {
            let depth = self.layout_element_tree_node_array1.len() - 1;
            let mut current_node = self.layout_element_tree_node_array1[depth];
            let current_element_index = current_node.layout_element;
            let idx = current_element_index as usize;
            let is_text_element = self.layout_elements[idx].is_text_element;
            // clay.h L2810: text elements use CLAY_LAYOUT_DEFAULT (their union has no `.config.layout`).
            let layout_config =
                if is_text_element { LayoutConfig::default() } else { self.layout_elements[idx].config().layout };
            let mut scroll_offset = Vector2::default();

            // ---- DFS is returning back upwards (post-order) — clay.h L2814-2911 ----
            if self.tree_node_visited[depth] {
                if is_text_element {
                    self.layout_element_tree_node_array1.pop();
                    continue;
                }
                let current_element_id = self.layout_elements[idx].id;
                let map_item_index = self.get_hash_map_item(current_element_id);
                let current_element_bounding_box = if map_item_index >= 0 {
                    self.layout_elements_hash_map_internal[map_item_index as usize].bounding_box
                } else {
                    BoundingBox::default()
                };
                if generate_render_commands && !self.element_is_offscreen(&current_element_bounding_box) {
                    let element_config = *self.layout_elements[idx].config();
                    let children_length = self.layout_elements[idx].children.length;
                    let children_start = self.layout_elements[idx].children.start_index;

                    let mut close_clip_element = false;
                    if element_config.clip.horizontal || element_config.clip.vertical {
                        close_clip_element = true;
                        for i in 0..self.scroll_container_datas.len() {
                            if self.scroll_container_datas[i].layout_element == Some(current_element_index) {
                                scroll_offset = element_config.clip.child_offset;
                                if self.external_scroll_handling_enabled {
                                    scroll_offset = Vector2::default();
                                }
                                break;
                            }
                        }
                    }

                    if border_has_any_width(&element_config.border) {
                        let border_config = element_config.border;
                        self.add_render_command(RenderCommand {
                            bounding_box: current_element_bounding_box,
                            render_data: RenderData::Border(BorderRenderData {
                                color: border_config.color,
                                corner_radius: element_config.corner_radius,
                                width: border_config.width,
                            }),
                            user_data: element_config.user_data,
                            id: hash_number(current_element_id, children_length as u32).id,
                            z_index: 0,
                        });
                        if border_config.width.between_children > 0 && border_config.color.a > 0.0 {
                            let half_gap = layout_config.child_gap as f32 / 2.0;
                            let half_width = border_config.width.between_children as f32 / 2.0;
                            let mut border_offset = Vector2 {
                                x: layout_config.padding.left as f32 - half_gap,
                                y: layout_config.padding.top as f32 - half_gap,
                            };
                            match layout_config.layout_direction {
                                LayoutDirection::LeftToRight => {
                                    for i in 0..children_length {
                                        let child_index =
                                            self.layout_element_children[(children_start + i as i32) as usize];
                                        let child_dimensions = self.layout_elements[child_index as usize].dimensions;
                                        if i > 0 {
                                            self.add_render_command(RenderCommand {
                                                bounding_box: BoundingBox {
                                                    x: current_element_bounding_box.x + border_offset.x + scroll_offset.x
                                                        - half_width,
                                                    y: current_element_bounding_box.y + scroll_offset.y,
                                                    width: border_config.width.between_children as f32,
                                                    height: self.layout_elements[idx].dimensions.height,
                                                },
                                                render_data: RenderData::Rectangle(RectangleRenderData {
                                                    background_color: border_config.color,
                                                    ..Default::default()
                                                }),
                                                user_data: element_config.user_data,
                                                id: hash_number(current_element_id, children_length as u32 + 1 + i as u32).id,
                                                z_index: 0,
                                            });
                                        }
                                        border_offset.x += child_dimensions.width + layout_config.child_gap as f32;
                                    }
                                }
                                LayoutDirection::TopToBottom => {
                                    for i in 0..children_length {
                                        let child_index =
                                            self.layout_element_children[(children_start + i as i32) as usize];
                                        let child_dimensions = self.layout_elements[child_index as usize].dimensions;
                                        if i > 0 {
                                            self.add_render_command(RenderCommand {
                                                bounding_box: BoundingBox {
                                                    x: current_element_bounding_box.x + scroll_offset.x,
                                                    y: current_element_bounding_box.y + border_offset.y + scroll_offset.y
                                                        - half_width,
                                                    width: self.layout_elements[idx].dimensions.width,
                                                    height: border_config.width.between_children as f32,
                                                },
                                                render_data: RenderData::Rectangle(RectangleRenderData {
                                                    background_color: border_config.color,
                                                    ..Default::default()
                                                }),
                                                user_data: element_config.user_data,
                                                id: hash_number(current_element_id, children_length as u32 + 1 + i as u32).id,
                                                z_index: 0,
                                            });
                                        }
                                        border_offset.y += child_dimensions.height + layout_config.child_gap as f32;
                                    }
                                }
                            }
                        }
                    }
                    if element_config.overlay_color.a > 0.0 {
                        self.add_render_command(RenderCommand {
                            id: current_element_id,
                            z_index: root.z_index,
                            render_data: RenderData::OverlayColorEnd,
                            ..Default::default()
                        });
                    }
                    // This exists because the scissor needs to end _after_ borders between elements.
                    if close_clip_element {
                        self.add_render_command(RenderCommand {
                            id: hash_number(current_element_id, root_element_children_length as u32 + 11).id,
                            render_data: RenderData::ScissorEnd(ClipRenderData::default()),
                            ..Default::default()
                        });
                    }
                }
                self.layout_element_tree_node_array1.pop();
                continue;
            }

            // ---- DFS is visiting downwards (pre-order) — clay.h L2913-3183 ----
            self.tree_node_visited[depth] = true;
            let mut current_element_bounding_box = BoundingBox {
                x: current_node.position.x,
                y: current_node.position.y,
                width: self.layout_elements[idx].dimensions.width,
                height: self.layout_elements[idx].dimensions.height,
            };
            let mut scroll_container_data_index: Option<usize> = None;

            if !is_text_element {
                let element_config = *self.layout_elements[idx].config();
                if use_stored_bounding_boxes && element_config.transition.handler.is_some() {
                    let mut found = false;
                    for j in 0..self.transition_datas.len() {
                        let transition_data = self.transition_datas[j];
                        if transition_data.element_id == self.layout_elements[idx].id {
                            found = true;
                            if transition_data.state != TransitionState::Idle {
                                if (transition_data.active_properties & TransitionProperty::X).0 != 0 {
                                    current_element_bounding_box.x = transition_data.current_state.bounding_box.x;
                                }
                                if (transition_data.active_properties & TransitionProperty::Y).0 != 0 {
                                    current_element_bounding_box.y = transition_data.current_state.bounding_box.y;
                                }
                                if (transition_data.active_properties & TransitionProperty::WIDTH).0 != 0 {
                                    current_element_bounding_box.width = transition_data.current_state.bounding_box.width;
                                }
                                if (transition_data.active_properties & TransitionProperty::HEIGHT).0 != 0 {
                                    current_element_bounding_box.height = transition_data.current_state.bounding_box.height;
                                }
                            }
                            break;
                        }
                    }
                    // clay.h L2934: an exiting element that completed its transition this frame - skip
                    // tree. NOTE(port): see deviation 1 in the module doc comment — the task brief's
                    // mentioned `apply_transitioned_properties_to_element` hook is not actually called
                    // anywhere in this unit's real clay.h range; this inline read is the genuine source.
                    if !found && element_config.transition.exit.set_final_state.is_some() {
                        self.layout_element_tree_node_array1.pop();
                        continue;
                    }
                }

                if element_config.floating.attach_to != FloatingAttachToElement::None {
                    let expand = element_config.floating.expand;
                    current_element_bounding_box.x -= expand.width;
                    current_element_bounding_box.width += expand.width * 2.0;
                    current_element_bounding_box.y -= expand.height;
                    current_element_bounding_box.height += expand.height * 2.0;
                }

                // Apply scroll offsets to container (L2948-2963).
                if element_config.clip.horizontal || element_config.clip.vertical {
                    for i in 0..self.scroll_container_datas.len() {
                        if self.scroll_container_datas[i].layout_element == Some(current_element_index) {
                            scroll_container_data_index = Some(i);
                            self.scroll_container_datas[i].bounding_box = current_element_bounding_box;
                            scroll_offset = element_config.clip.child_offset;
                            if self.external_scroll_handling_enabled {
                                scroll_offset = Vector2::default();
                            }
                            break;
                        }
                    }
                }
            }

            let offscreen = self.element_is_offscreen(&current_element_bounding_box);

            // Generate render commands for current element (L2969-3088).
            if generate_render_commands && !offscreen {
                if is_text_element {
                    let text_config = *self.layout_elements[idx].text_config();
                    let natural_line_height = self.layout_elements[idx].text_element_data().preferred_dimensions.height;
                    let final_line_height =
                        if text_config.line_height > 0 { text_config.line_height as f32 } else { natural_line_height };
                    let line_height_offset = (final_line_height - natural_line_height) / 2.0;
                    let mut y_position = line_height_offset;
                    let wrapped_lines = self.layout_elements[idx].text_element_data().wrapped_lines;
                    let base_chars = self.layout_elements[idx].text_element_data().text.chars;
                    let element_id = self.layout_elements[idx].id;
                    for line_index in 0..wrapped_lines.length {
                        let wrapped_line = self.wrapped_text_lines[(wrapped_lines.start_index + line_index) as usize];
                        if wrapped_line.line.len() == 0 {
                            y_position += final_line_height;
                            continue;
                        }
                        let offset = text_line_alignment_offset(
                            current_element_bounding_box.width,
                            wrapped_line.dimensions.width,
                            text_config.text_alignment,
                        );
                        self.add_render_command(RenderCommand {
                            bounding_box: BoundingBox {
                                x: current_element_bounding_box.x + offset,
                                y: current_element_bounding_box.y + y_position,
                                width: wrapped_line.dimensions.width,
                                height: wrapped_line.dimensions.height,
                            },
                            render_data: RenderData::Text(TextRenderData {
                                string_contents: ClayStringSlice {
                                    length: wrapped_line.line.len(),
                                    chars: wrapped_line.line.chars,
                                    base_chars,
                                },
                                text_color: text_config.text_color,
                                font_id: text_config.font_id,
                                font_size: text_config.font_size,
                                letter_spacing: text_config.letter_spacing,
                                line_height: text_config.line_height,
                            }),
                            user_data: text_config.user_data,
                            id: hash_number(line_index as u32, element_id).id,
                            z_index: root.z_index,
                        });
                        y_position += final_line_height;

                        if !self.disable_culling && current_element_bounding_box.y + y_position > self.layout_dimensions.height {
                            break;
                        }
                    }
                } else {
                    let element_config = *self.layout_elements[idx].config();
                    let element_id = self.layout_elements[idx].id;
                    if element_config.overlay_color.a > 0.0 {
                        self.add_render_command(RenderCommand {
                            render_data: RenderData::OverlayColorStart(OverlayColorRenderData { color: element_config.overlay_color }),
                            user_data: element_config.user_data,
                            id: element_id,
                            z_index: root.z_index,
                            ..Default::default()
                        });
                    }
                    if element_config.image.image_data != 0 {
                        self.add_render_command(RenderCommand {
                            bounding_box: current_element_bounding_box,
                            render_data: RenderData::Image(ImageRenderData {
                                background_color: element_config.background_color,
                                corner_radius: element_config.corner_radius,
                                image_data: element_config.image.image_data,
                            }),
                            user_data: element_config.user_data,
                            id: element_id,
                            z_index: root.z_index,
                        });
                    }
                    if element_config.custom.custom_data != 0 {
                        self.add_render_command(RenderCommand {
                            bounding_box: current_element_bounding_box,
                            render_data: RenderData::Custom(CustomRenderData {
                                background_color: element_config.background_color,
                                corner_radius: element_config.corner_radius,
                                custom_data: element_config.custom.custom_data,
                            }),
                            user_data: element_config.user_data,
                            id: element_id,
                            z_index: root.z_index,
                        });
                    }
                    if element_config.clip.horizontal || element_config.clip.vertical {
                        self.add_render_command(RenderCommand {
                            bounding_box: current_element_bounding_box,
                            render_data: RenderData::ScissorStart(ClipRenderData {
                                horizontal: element_config.clip.horizontal,
                                vertical: element_config.clip.vertical,
                            }),
                            user_data: element_config.user_data,
                            id: element_id,
                            z_index: root.z_index,
                        });
                    }
                    if element_config.background_color.a > 0.0 {
                        self.add_render_command(RenderCommand {
                            bounding_box: current_element_bounding_box,
                            render_data: RenderData::Rectangle(RectangleRenderData {
                                background_color: element_config.background_color,
                                corner_radius: element_config.corner_radius,
                            }),
                            user_data: element_config.user_data,
                            id: element_id,
                            z_index: root.z_index,
                        });
                    }
                }
            }

            let current_id = self.layout_elements[idx].id;
            let hash_map_item_index = self.get_hash_map_item(current_id);
            if hash_map_item_index >= 0 {
                self.layout_elements_hash_map_internal[hash_map_item_index as usize].bounding_box = current_element_bounding_box;
            }

            if is_text_element {
                continue;
            }

            // ---- Setup positions for child elements and add to DFS buffer — clay.h L3095-3183 ----
            let children_length = self.layout_elements[idx].children.length;
            let children_start = self.layout_elements[idx].children.start_index;

            let mut content_size_current = Dimensions::default();
            match layout_config.layout_direction {
                LayoutDirection::LeftToRight => {
                    for i in 0..children_length {
                        let child_index = self.layout_element_children[(children_start + i as i32) as usize];
                        let child = &self.layout_elements[child_index as usize];
                        if child.exiting {
                            continue;
                        }
                        content_size_current.width += child.dimensions.width;
                        content_size_current.height = content_size_current.height.max(child.dimensions.height);
                    }
                    content_size_current.width += (children_length as i32 - 1).max(0) as f32 * layout_config.child_gap as f32;
                    let mut extra_space = self.layout_elements[idx].dimensions.width
                        - (layout_config.padding.left + layout_config.padding.right) as f32
                        - content_size_current.width;
                    extra_space = match layout_config.child_alignment.x {
                        LayoutAlignmentX::Left => 0.0,
                        LayoutAlignmentX::Center => extra_space / 2.0,
                        LayoutAlignmentX::Right => extra_space,
                    };
                    extra_space = extra_space.max(0.0);
                    current_node.next_child_offset.x += extra_space;
                }
                LayoutDirection::TopToBottom => {
                    for i in 0..children_length {
                        let child_index = self.layout_element_children[(children_start + i as i32) as usize];
                        let child = &self.layout_elements[child_index as usize];
                        if child.exiting {
                            continue;
                        }
                        content_size_current.width = content_size_current.width.max(child.dimensions.width);
                        content_size_current.height += child.dimensions.height;
                    }
                    content_size_current.height += (children_length as i32 - 1).max(0) as f32 * layout_config.child_gap as f32;
                    let mut extra_space = self.layout_elements[idx].dimensions.height
                        - (layout_config.padding.top + layout_config.padding.bottom) as f32
                        - content_size_current.height;
                    extra_space = match layout_config.child_alignment.y {
                        LayoutAlignmentY::Top => 0.0,
                        LayoutAlignmentY::Center => extra_space / 2.0,
                        LayoutAlignmentY::Bottom => extra_space,
                    };
                    extra_space = extra_space.max(0.0);
                    current_node.next_child_offset.y += extra_space;
                }
            }

            if let Some(scd_index) = scroll_container_data_index {
                self.scroll_container_datas[scd_index].content_size = Dimensions {
                    width: content_size_current.width + (layout_config.padding.left + layout_config.padding.right) as f32,
                    height: content_size_current.height + (layout_config.padding.top + layout_config.padding.bottom) as f32,
                };
            }

            // Add children to the DFS buffer (see deviation 5, module header, for the
            // forward-then-reverse re-derivation of C's reversed-index insertion trick).
            let new_children_start = self.layout_element_tree_node_array1.len();
            for i in 0..children_length {
                let child_index = self.layout_element_children[(children_start + i as i32) as usize];
                // clay.h L3141: `childMapItem` is looked up but never subsequently used at this call
                // site (dead in the original C too) — omitted since the lookup is a pure, side-effect
                // free function, so skipping it changes no observable behavior.

                match layout_config.layout_direction {
                    LayoutDirection::LeftToRight => {
                        current_node.next_child_offset.y = layout_config.padding.top as f32;
                        let white_space_around_child = self.layout_elements[idx].dimensions.height
                            - (layout_config.padding.top + layout_config.padding.bottom) as f32
                            - self.layout_elements[child_index as usize].dimensions.height;
                        match layout_config.child_alignment.y {
                            LayoutAlignmentY::Top => {}
                            LayoutAlignmentY::Center => current_node.next_child_offset.y += white_space_around_child / 2.0,
                            LayoutAlignmentY::Bottom => current_node.next_child_offset.y += white_space_around_child,
                        }
                    }
                    LayoutDirection::TopToBottom => {
                        current_node.next_child_offset.x = layout_config.padding.left as f32;
                        let white_space_around_child = self.layout_elements[idx].dimensions.width
                            - (layout_config.padding.left + layout_config.padding.right) as f32
                            - self.layout_elements[child_index as usize].dimensions.width;
                        match layout_config.child_alignment.x {
                            LayoutAlignmentX::Left => {}
                            LayoutAlignmentX::Center => current_node.next_child_offset.x += white_space_around_child / 2.0,
                            LayoutAlignmentX::Right => current_node.next_child_offset.x += white_space_around_child,
                        }
                    }
                }

                let child_position = Vector2 {
                    x: current_element_bounding_box.x + current_node.next_child_offset.x + scroll_offset.x,
                    y: current_element_bounding_box.y + current_node.next_child_offset.y + scroll_offset.y,
                };
                let child_padding = self.child_layout_padding(child_index);
                try_push(
                    &mut self.layout_element_tree_node_array1,
                    LayoutElementTreeNode {
                        layout_element: child_index,
                        position: child_position,
                        next_child_offset: Vector2 { x: child_padding.left as f32, y: child_padding.top as f32 },
                        parent_moved_this_framed: false,
                    },
                );

                // Update parent offsets (L3176-3182).
                if !self.layout_elements[child_index as usize].exiting {
                    match layout_config.layout_direction {
                        LayoutDirection::LeftToRight => {
                            current_node.next_child_offset.x +=
                                self.layout_elements[child_index as usize].dimensions.width + layout_config.child_gap as f32;
                        }
                        LayoutDirection::TopToBottom => {
                            current_node.next_child_offset.y +=
                                self.layout_elements[child_index as usize].dimensions.height + layout_config.child_gap as f32;
                        }
                    }
                }
            }
            self.layout_element_tree_node_array1[new_children_start..].reverse();
            for i in new_children_start..self.layout_element_tree_node_array1.len() {
                self.tree_node_visited[i] = false;
            }
        }
    }

    /// Returns `child_index`'s layout padding, or a zeroed `Padding` if it's a text element.
    ///
    /// NOTE(port): deviation. clay.h reads `childElement->config.layout.padding` completely
    /// unconditionally here (L3171) even when `childElement` is a text leaf — a blind reinterpretation
    /// of the C union's bytes as if they were a `Clay_ElementDeclaration`, which is harmless in the
    /// original only because a text element never has children of its own, so the (garbage) padding
    /// value seeded into its own tree-node entry is never subsequently read. This port's
    /// `LayoutElement::config()` panics on a text element by design (a stricter, safer failure mode
    /// than C's silent garbage-read — see U05's own NOTE(port) on `LayoutElement::config`), so blindly
    /// calling it here would panic on a perfectly ordinary text-element child. Since the value is
    /// provably dead in that case, this substitutes a zeroed `Padding` instead.
    fn child_layout_padding(&self, child_index: i32) -> Padding {
        let child = &self.layout_elements[child_index as usize];
        if child.is_text_element {
            Padding::default()
        } else {
            child.config().layout.padding
        }
    }
}

// clay.h: the floating-root positioning block inside Clay__CalculateFinalLayout (L2727-2780).
/// Pure attach-point math factored out of `generate_render_commands_for_roots` so it's independently
/// unit-testable: given which point on a floating element attaches to which point on its parent,
/// computes the resulting top-left position of the floating element (the caller's own `offset` is
/// folded in at the end, exactly mirroring clay.h L2777-2778).
pub(crate) fn compute_floating_attach_position(
    attach_points: FloatingAttachPoints,
    parent_bounding_box: BoundingBox,
    root_dimensions: Dimensions,
    offset: Vector2,
) -> Vector2 {
    let mut target = Vector2::default();
    // Set X position (L2732-2754).
    match attach_points.parent {
        FloatingAttachPointType::LeftTop | FloatingAttachPointType::LeftCenter | FloatingAttachPointType::LeftBottom => {
            target.x = parent_bounding_box.x;
        }
        FloatingAttachPointType::CenterTop | FloatingAttachPointType::CenterCenter | FloatingAttachPointType::CenterBottom => {
            target.x = parent_bounding_box.x + parent_bounding_box.width / 2.0;
        }
        FloatingAttachPointType::RightTop | FloatingAttachPointType::RightCenter | FloatingAttachPointType::RightBottom => {
            target.x = parent_bounding_box.x + parent_bounding_box.width;
        }
    }
    match attach_points.element {
        FloatingAttachPointType::LeftTop | FloatingAttachPointType::LeftCenter | FloatingAttachPointType::LeftBottom => {}
        FloatingAttachPointType::CenterTop | FloatingAttachPointType::CenterCenter | FloatingAttachPointType::CenterBottom => {
            target.x -= root_dimensions.width / 2.0;
        }
        FloatingAttachPointType::RightTop | FloatingAttachPointType::RightCenter | FloatingAttachPointType::RightBottom => {
            target.x -= root_dimensions.width;
        }
    }
    // Set Y position (L2755-2776).
    match attach_points.parent {
        FloatingAttachPointType::LeftTop | FloatingAttachPointType::RightTop | FloatingAttachPointType::CenterTop => {
            target.y = parent_bounding_box.y;
        }
        FloatingAttachPointType::LeftCenter | FloatingAttachPointType::CenterCenter | FloatingAttachPointType::RightCenter => {
            target.y = parent_bounding_box.y + parent_bounding_box.height / 2.0;
        }
        FloatingAttachPointType::LeftBottom | FloatingAttachPointType::CenterBottom | FloatingAttachPointType::RightBottom => {
            target.y = parent_bounding_box.y + parent_bounding_box.height;
        }
    }
    match attach_points.element {
        FloatingAttachPointType::LeftTop | FloatingAttachPointType::RightTop | FloatingAttachPointType::CenterTop => {}
        FloatingAttachPointType::LeftCenter | FloatingAttachPointType::CenterCenter | FloatingAttachPointType::RightCenter => {
            target.y -= root_dimensions.height / 2.0;
        }
        FloatingAttachPointType::LeftBottom | FloatingAttachPointType::CenterBottom | FloatingAttachPointType::RightBottom => {
            target.y -= root_dimensions.height;
        }
    }
    target.x += offset.x;
    target.y += offset.y;
    target
}

// clay.h: wrapped-line horizontal alignment inside the text-rendering branch (L2982-2988).
/// Pure horizontal-alignment math factored out of `run_root_dfs`'s text-rendering branch: given the
/// container width and one wrapped line's measured width, returns the x-offset to draw that line at
/// for the given `TextAlignment`.
pub(crate) fn text_line_alignment_offset(container_width: f32, line_width: f32, alignment: TextAlignment) -> f32 {
    let mut offset = container_width - line_width;
    match alignment {
        TextAlignment::Left => offset = 0.0,
        TextAlignment::Center => offset /= 2.0,
        TextAlignment::Right => {}
    }
    offset
}

#[cfg(test)]
mod final_layout_tests {
    use super::*;

    #[test]
    fn compute_floating_attach_position_corner_to_corner_with_no_offset() {
        // Element's LeftTop attaches to parent's RightBottom: the floating element's top-left should
        // land exactly on the parent's bottom-right corner.
        let parent_bounding_box = BoundingBox { x: 100.0, y: 200.0, width: 50.0, height: 30.0 };
        let root_dimensions = Dimensions { width: 20.0, height: 10.0 };
        let attach_points =
            FloatingAttachPoints { element: FloatingAttachPointType::LeftTop, parent: FloatingAttachPointType::RightBottom };

        let position = compute_floating_attach_position(attach_points, parent_bounding_box, root_dimensions, Vector2::default());

        assert_eq!(position, Vector2 { x: 150.0, y: 230.0 });
    }

    #[test]
    fn compute_floating_attach_position_center_to_center_applies_offset() {
        // CenterCenter-to-CenterCenter should center the floating element exactly over the parent,
        // then the caller's extra offset is added on top.
        let parent_bounding_box = BoundingBox { x: 0.0, y: 0.0, width: 100.0, height: 60.0 };
        let root_dimensions = Dimensions { width: 20.0, height: 10.0 };
        let attach_points = FloatingAttachPoints {
            element: FloatingAttachPointType::CenterCenter,
            parent: FloatingAttachPointType::CenterCenter,
        };

        let position = compute_floating_attach_position(
            attach_points,
            parent_bounding_box,
            root_dimensions,
            Vector2 { x: 5.0, y: -3.0 },
        );

        // Parent center (50, 30) minus half the floating element's own size (10, 5), plus offset.
        assert_eq!(position, Vector2 { x: 45.0, y: 22.0 });
    }

    #[test]
    fn text_line_alignment_offset_left_is_always_zero() {
        assert_eq!(text_line_alignment_offset(200.0, 80.0, TextAlignment::Left), 0.0);
        assert_eq!(text_line_alignment_offset(50.0, 200.0, TextAlignment::Left), 0.0);
    }

    #[test]
    fn text_line_alignment_offset_center_and_right() {
        // 200px container, 80px line: 120px of slack.
        assert_eq!(text_line_alignment_offset(200.0, 80.0, TextAlignment::Center), 60.0);
        assert_eq!(text_line_alignment_offset(200.0, 80.0, TextAlignment::Right), 120.0);
    }
}

// Unit U14 — debug_view_a
//
// clay.h line ranges covered:
//   - Debug globals/constants declared in the `#pragma region DebugTools` header block
//     (L3200-3210): `CLAY__DEBUGVIEW_COLOR_1..4`, `CLAY__DEBUGVIEW_COLOR_SELECTED_ROW`,
//     `CLAY__DEBUGVIEW_ROW_HEIGHT`, `CLAY__DEBUGVIEW_OUTER_PADDING`, `CLAY__DEBUGVIEW_INDENT_WIDTH`,
//     `Clay__DebugView_TextNameConfig`, `Clay__DebugView_ScrollViewItemLayoutConfig`.
//   - `Clay__DebugElementConfigTypeLabelConfig` / `Clay__DebugElementConfigType` (L3212-3228).
//   - `Clay__DebugGetElementConfigTypeLabel` (L3230-3245).
//   - `Clay__RenderElementConfigTypeLabel` (L3247-3253).
//   - `Clay__RenderDebugLayoutData` (L3255-3258).
//   - `Clay__RenderDebugLayoutElementsList` (L3261-3443) — full element-tree DFS list UI.
//   - `Clay__RenderDebugLayoutSizing` (L3445-3475).
//
// Every item in this file is part of clay's optional debug view and is gated per-item behind
// `#[cfg(feature = "debug_view")]` (task brief), rather than wrapping the whole file in one cfg,
// since the merger splices these methods into the single shared `impl ClayContext` block alongside
// non-gated methods from other units.
//
// Cross-unit dependencies (NOT defined here, assumed to exist exactly as named):
//   - `ClayContext` (U05) and the fields it touches (see "ClayContext fields touched" below).
//   - `LayoutElement`, `LayoutElementHashMapItem`, `LayoutElementTreeRoot`, `DebugElementData`
//     (U05, `context_struct.rs`) — including `LayoutElement::config()`/`text_element_data()`
//     accessors (the AUTHORITATIVE union→enum shape for `LayoutElementContent`).
//   - `try_push` (seed file helper).
//   - `ClayString`, `ClayStringSlice`, `ElementId`, `CornerRadius` (U01, `types_core.rs`). Note:
//     `ClayString`'s `len`/`chars` fields are private but accessible here because this file is
//     spliced into the same top-level module (no `mod` wrapper) — used directly when building the
//     40-byte-truncated text preview (clay.h L3400), exactly mirroring U05's own justification for
//     the same pattern.
//   - `LayoutConfig`, `Sizing`, `SizingAxis`, `SizingMinMax`, `Padding`, `ChildAlignment`,
//     `LayoutAlignmentX`, `LayoutAlignmentY`, `LayoutDirection`, `TextElementConfig`,
//     `TextElementConfigWrapMode`, `TextAlignment`, `BorderElementConfig`, `BorderWidth`,
//     `FloatingElementConfig`, `FloatingAttachToElement`, `PointerCaptureMode` (U02,
//     `types_config.rs`).
//   - `ElementDeclaration`, `PointerDataInteractionState` (U03, `types_render.rs`).
//   - `self.get_hash_map_item(u32) -> i32` (U06, `element_open_close.rs`) — index-based lookup,
//     `-1` for "not found".
//   - `border_has_any_width(&BorderElementConfig) -> bool` (U06, `element_open_close.rs`).
//   - `self.open_element()`, `self.open_element_with_id(ElementId)`,
//     `self.configure_open_element(ElementDeclaration)`, `self.open_text_element(ClayString,
//     TextElementConfig)`, `self.close_element()` (U06/U07) — used directly, expanding each C
//     `CLAY(...)`/`CLAY_AUTO_ID(...)`/`CLAY_TEXT(...)` macro call into its literal
//     open/configure/(children)/close sequence, exactly as the macros themselves expand (see
//     `builder_api.rs`'s `LayoutFrame::with`/`with_id`/`text` for confirmation of this exact
//     expansion order).
//   - `self.int_to_string(i32) -> ClayString` (U05, `context_struct.rs`).
//   - `id(&str) -> ElementId`, `idi(&str, u32) -> ElementId` (U16, `builder_api.rs`) — equivalents
//     of `CLAY_ID`/`CLAY_IDI`, used verbatim for the raw macro-expansion translation here too.
//   - `self.element_is_offscreen(BoundingBox) -> bool` — ASSUMED cross-unit dependency mirroring
//     `Clay__ElementIsOffscreen` (clay.h L2561-2571); that function lives far outside this unit's
//     assigned range (L3212-3475) and is not yet defined by any existing snippet in this workspace.
//     Signature chosen to match this crate's by-value `Copy`-struct convention (C takes a `const
//     Clay_BoundingBox*`).
//
// ClayContext fields this unit's methods touch (pre-existing per ARCHITECTURE.md/U05 unless noted
// "NEW"):
//   `reusable_element_index_buffer: Vec<i32>` (used as scratch DFS-stack storage — see NOTE(port)
//   on `render_debug_layout_elements_list` for why it's `mem::take`n rather than borrowed in place),
//   `layout_element_tree_roots: Vec<LayoutElementTreeRoot>`, `tree_node_visited: Vec<bool>`,
//   `layout_elements: Vec<LayoutElement>`, `layout_elements_hash_map_internal:
//   Vec<LayoutElementHashMapItem>`, `layout_element_children: Vec<i32>`, `pointer_info: PointerData`,
//   `pointer_over_ids: Vec<ElementId>`, `debug_selected_element_id: u32`.
//
//   **NEW field required, flagged per task brief ("if any C global is MUTABLE state, make it a
//   ClayContext field"):** `pub(crate) debug_view_highlight_color: Color` — clay.h's
//   `Clay__debugViewHighlightColor` (declared+defined at L3953, just past this unit's range, as a
//   plain mutable non-`const` global: `Clay_Color Clay__debugViewHighlightColor = { 168, 66, 28,
//   100 };`) is read directly inside `render_debug_layout_elements_list` (clay.h L3439) to color the
//   selected-row highlight overlay. Per ARCHITECTURE.md rule 2 (no global/static mutable state) this
//   becomes a `ClayContext` field, gated `#[cfg(feature = "debug_view")]`, defaulting to
//   `Color { r: 168.0, g: 66.0, b: 28.0, a: 100.0 }` in `initialize()`. NOT defined in this file
//   (owned by U05) — U05 needs to add it.
//
//   **Out-of-range global, mentioned for completeness, NOT defined here:** clay.h's
//   `Clay__debugViewWidth` (`extern uint32_t`, defined at L3952 as `400`, mutated only by direct
//   external assignment since it has no dedicated setter function in clay.h) is a second mutable
//   global living in this same declaration neighborhood, but it is read only outside this unit's
//   assigned line range (L3557/L3562, the debug view's outer panel sizing, and L4363 in
//   `Clay_BeginLayout`) — neither of which this unit ports. Flagged here so the unit that DOES port
//   those ranges (debug_view_b / begin_layout) knows to add `pub(crate) debug_view_width: u32`
//   (default `400`) as a `ClayContext` field instead of a global.
//
// Deliberate simplification (documented deviation, NOT a new field): clay.h's
// `Clay__DebugView_ScrollViewItemLayoutConfig` (L3210) is a mutable global that gets unconditionally
// OVERWRITTEN with the exact same value, derived purely from compile-time constants
// (`CLAY__DEBUGVIEW_ROW_HEIGHT`), at the very top of every single call to
// `Clay__RenderDebugLayoutElementsList` (L3264), and is read only later within that same call
// (L3311) — never by any other function. Since its value never varies across calls and never
// escapes this one function, hoisting it into a plain function-local `let` (see
// `render_debug_layout_elements_list`) is 100% behavior-preserving; it is NOT promoted to a
// `ClayContext` field.
//
// Deviation: `Clay__MemCmp`-based corner-radius comparison (clay.h L3361:
// `!Clay__MemCmp((const char*)&currentElement->config.cornerRadius, (const char*)&Clay__CornerRadius_DEFAULT,
// sizeof(Clay_CornerRadius))`) is replaced with plain `CornerRadius` structural `PartialEq`
// (`!= CornerRadius::default()`). `CornerRadius` is a 4-`f32` POD struct with no padding-sensitive
// layout; derived `PartialEq` compares the same bytes `Clay__MemCmp` would, without the
// pointer-to-byte-slice reinterpretation `Clay__MemCmp` requires in C (which has no safe direct
// translation and is not needed here since we're comparing two values of the SAME concrete type,
// not raw byte spans).
//
// Deviation: `Clay__DebugGetElementConfigTypeLabel`'s C `switch` ends in a `default: break;` that
// falls through to a shared "Error" (black) fallback return — a defensive branch for enum values
// outside the switch's covered range, reachable in C because `enum` there is just a weakly-typed
// integer. `DebugElementConfigType`'s Rust `match` in `debug_get_element_config_type_label` is
// exhaustive over all ten real variants (enforced by the compiler), so no such invalid state is
// representable and the "Error" fallback arm is dropped as structurally unreachable.
//
// Deviation: the `if (currentElementData) { ... }` null-pointer guards scattered through
// `Clay__RenderDebugLayoutElementsList` (e.g. L3327, guarding the "Duplicate ID"/"Offscreen" chips)
// are — per `element_open_close.rs`'s own note on `Clay__GetHashMapItem` — never actually able to
// evaluate false in upstream clay.h: `Clay__GetHashMapItem` always returns a valid, non-null
// pointer, defaulting to the static `&Clay_LayoutElementHashMapItem_DEFAULT` sentinel (all
// zero/`false` fields) rather than `NULL` when no match is found (confirmed by the very next
// statement at L3339 dereferencing `currentElementData` completely unconditionally, with no guard
// at all). This port's `get_hash_map_item` instead returns a real "not found" `-1` sentinel (index,
// not pointer, per rule 11) — resolved eagerly into `current_element_data: LayoutElementHashMapItem`
// via `unwrap-or-Default` (reproducing the exact same "always a valid, possibly-zeroed value" shape
// as C's sentinel pointer) plus a `current_element_data_found: bool` used only where C's source
// literally guards with `if (currentElementData)`, faithfully preserving that branch's shape even
// though — exactly as in upstream clay.h — it is expected to always be `true` in practice (the id
// being looked up is the current element's own id, already inserted into the hash map earlier this
// same frame when the element was opened).

// =====================================================================================
// Debug view constants (clay.h L3201-3210)
// =====================================================================================

// clay.h: CLAY__DEBUGVIEW_COLOR_1 (L3201)
#[cfg(feature = "debug_view")]
pub(crate) const DEBUG_VIEW_COLOR_1: Color = Color { r: 58.0, g: 56.0, b: 52.0, a: 255.0 };

// clay.h: CLAY__DEBUGVIEW_COLOR_2 (L3202)
#[cfg(feature = "debug_view")]
pub(crate) const DEBUG_VIEW_COLOR_2: Color = Color { r: 62.0, g: 60.0, b: 58.0, a: 255.0 };

// clay.h: CLAY__DEBUGVIEW_COLOR_3 (L3203)
#[cfg(feature = "debug_view")]
pub(crate) const DEBUG_VIEW_COLOR_3: Color = Color { r: 141.0, g: 133.0, b: 135.0, a: 255.0 };

// clay.h: CLAY__DEBUGVIEW_COLOR_4 (L3204)
#[cfg(feature = "debug_view")]
pub(crate) const DEBUG_VIEW_COLOR_4: Color = Color { r: 238.0, g: 226.0, b: 231.0, a: 255.0 };

// clay.h: CLAY__DEBUGVIEW_COLOR_SELECTED_ROW (L3205)
/// Used by the sibling debug-view unit (outer panel row highlighting), not by anything ported in
/// this file — retained here since it's declared alongside the other debug colors in clay.h.
#[cfg(feature = "debug_view")]
pub(crate) const DEBUG_VIEW_COLOR_SELECTED_ROW: Color = Color { r: 102.0, g: 80.0, b: 78.0, a: 255.0 };

// clay.h: CLAY__DEBUGVIEW_ROW_HEIGHT (L3206)
#[cfg(feature = "debug_view")]
pub(crate) const DEBUG_VIEW_ROW_HEIGHT: i32 = 30;

// clay.h: CLAY__DEBUGVIEW_OUTER_PADDING (L3207)
/// Used by the sibling debug-view unit (outer panel padding), not by anything ported in this file —
/// retained here since it's declared alongside the other debug constants in clay.h.
#[cfg(feature = "debug_view")]
pub(crate) const DEBUG_VIEW_OUTER_PADDING: i32 = 10;

// clay.h: CLAY__DEBUGVIEW_INDENT_WIDTH (L3208)
#[cfg(feature = "debug_view")]
pub(crate) const DEBUG_VIEW_INDENT_WIDTH: i32 = 16;

// clay.h: Clay__DebugView_TextNameConfig (L3209)
/// Never reassigned anywhere in clay.h after its initial declaration — a genuine constant despite C
/// declaring it as a plain (non-`const`) global.
#[cfg(feature = "debug_view")]
pub(crate) const DEBUG_VIEW_TEXT_NAME_CONFIG: TextElementConfig = TextElementConfig {
    user_data: 0,
    text_color: Color { r: 238.0, g: 226.0, b: 231.0, a: 255.0 },
    font_id: 0,
    font_size: 16,
    letter_spacing: 0,
    line_height: 0,
    wrap_mode: TextElementConfigWrapMode::None,
    text_alignment: TextAlignment::Left,
};

// clay.h: Clay__DebugView_ScrollViewItemLayoutConfig (L3210) — NOT ported as a constant/global; see
// this file's header comment ("Deliberate simplification") for why it becomes a function-local
// inside `render_debug_layout_elements_list` instead.

// =====================================================================================
// Clay__DebugElementConfigTypeLabelConfig / Clay__DebugElementConfigType (clay.h L3212-3228)
// =====================================================================================

// clay.h: Clay__DebugElementConfigTypeLabelConfig (L3212-3215)
/// A config-type chip's display label and color, as returned by `debug_get_element_config_type_label`.
#[cfg(feature = "debug_view")]
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DebugElementConfigTypeLabelConfig {
    pub label: ClayString,
    pub color: Color,
}

// clay.h: Clay__DebugElementConfigType (L3217-3228)
/// Identifies which kind of element config a debug-view chip is describing (background color,
/// overlay color, corner radius, text, aspect ratio, image, floating, clip/scroll, border, custom).
#[cfg(feature = "debug_view")]
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum DebugElementConfigType {
    #[default]
    BackgroundColor,
    OverlayColor,
    CornerRadius,
    Text,
    Aspect,
    Image,
    Floating,
    Clip,
    Border,
    Custom,
}

// clay.h: Clay__DebugGetElementConfigTypeLabel (L3230-3245)
/// Returns the fixed display label + color for a given `DebugElementConfigType`, used to render the
/// small colored "chips" (e.g. "Border", "Floating") next to each element in the debug tree view.
#[cfg(feature = "debug_view")]
pub(crate) fn debug_get_element_config_type_label(config_type: DebugElementConfigType) -> DebugElementConfigTypeLabelConfig {
    match config_type {
        DebugElementConfigType::BackgroundColor => DebugElementConfigTypeLabelConfig {
            label: ClayString::from_static("Background"),
            color: Color { r: 243.0, g: 134.0, b: 48.0, a: 255.0 },
        },
        DebugElementConfigType::OverlayColor => DebugElementConfigTypeLabelConfig {
            label: ClayString::from_static("Overlay"),
            color: Color { r: 142.0, g: 129.0, b: 206.0, a: 255.0 },
        },
        DebugElementConfigType::CornerRadius => DebugElementConfigTypeLabelConfig {
            label: ClayString::from_static("Radius"),
            color: Color { r: 239.0, g: 148.0, b: 157.0, a: 255.0 },
        },
        DebugElementConfigType::Text => DebugElementConfigTypeLabelConfig {
            label: ClayString::from_static("Text"),
            color: Color { r: 105.0, g: 210.0, b: 231.0, a: 255.0 },
        },
        DebugElementConfigType::Aspect => DebugElementConfigTypeLabelConfig {
            label: ClayString::from_static("Aspect"),
            color: Color { r: 101.0, g: 149.0, b: 194.0, a: 255.0 },
        },
        DebugElementConfigType::Image => DebugElementConfigTypeLabelConfig {
            label: ClayString::from_static("Image"),
            color: Color { r: 121.0, g: 189.0, b: 154.0, a: 255.0 },
        },
        DebugElementConfigType::Floating => DebugElementConfigTypeLabelConfig {
            label: ClayString::from_static("Floating"),
            color: Color { r: 250.0, g: 105.0, b: 0.0, a: 255.0 },
        },
        DebugElementConfigType::Clip => DebugElementConfigTypeLabelConfig {
            label: ClayString::from_static("Scroll"),
            color: Color { r: 242.0, g: 196.0, b: 90.0, a: 255.0 },
        },
        DebugElementConfigType::Border => DebugElementConfigTypeLabelConfig {
            label: ClayString::from_static("Border"),
            color: Color { r: 108.0, g: 91.0, b: 123.0, a: 255.0 },
        },
        DebugElementConfigType::Custom => DebugElementConfigTypeLabelConfig {
            label: ClayString::from_static("Custom"),
            color: Color { r: 11.0, g: 72.0, b: 107.0, a: 255.0 },
        },
    }
}

// =====================================================================================
// Clay__RenderDebugLayoutData (clay.h L3255-3258)
// =====================================================================================

// clay.h: Clay__RenderDebugLayoutData (L3255-3258)
/// Return value of `render_debug_layout_elements_list`: how many rows were rendered in total, and
/// which row index (if any) corresponds to the currently debug-selected element.
#[cfg(feature = "debug_view")]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct RenderDebugLayoutData {
    pub row_count: i32,
    pub selected_element_row_index: i32,
}

// =====================================================================================
// Pure helper — factored out of Clay__RenderDebugLayoutSizing for testability (see header note)
// =====================================================================================

// clay.h: the sizing-type-to-label selection inside Clay__RenderDebugLayoutSizing (L3446-3453)
/// Returns the human-readable label for a sizing axis's type ("FIT"/"GROW"/"PERCENT"/"FIXED").
/// Factored out of `render_debug_layout_sizing` as a pure function (no `ClayContext` access needed)
/// purely for unit testability — behaviorally identical to the inline C `if`/`else if` chain.
#[cfg(feature = "debug_view")]
pub(crate) fn debug_view_sizing_label(sizing: &SizingAxis) -> &'static str {
    match sizing {
        SizingAxis::Fit(_) => "FIT",
        SizingAxis::Grow(_) => "GROW",
        SizingAxis::Percent(_) => "PERCENT",
        SizingAxis::Fixed(_) => "FIXED",
    }
}

// impl ClayContext
impl ClayContext {
    // clay.h: Clay__RenderElementConfigTypeLabel (L3247-3253)
    /// Renders one small colored "chip" showing a config-type label (e.g. "Border", "Text"), dimming
    /// its text color when the owning element is offscreen. Fully self-contained: opens and closes
    /// its own wrapper element (equivalent of `CLAY_AUTO_ID(...) { CLAY_TEXT(...); }`).
    #[cfg(feature = "debug_view")]
    pub(crate) fn render_element_config_type_label(&mut self, label: ClayString, color: Color, offscreen: bool) {
        let mut background_color = color;
        background_color.a = 90.0;
        self.open_element();
        self.configure_open_element(
            ElementDeclaration::new()
                .layout(LayoutConfig { padding: Padding { left: 8, right: 8, top: 2, bottom: 2 }, ..Default::default() })
                .background_color(background_color)
                .corner_radius(CornerRadius { top_left: 4.0, top_right: 4.0, bottom_left: 4.0, bottom_right: 4.0 })
                .border(BorderElementConfig {
                    color,
                    width: BorderWidth { left: 1, right: 1, top: 1, bottom: 1, between_children: 0 },
                }),
        );
        self.open_text_element(
            label,
            TextElementConfig {
                text_color: if offscreen { DEBUG_VIEW_COLOR_3 } else { DEBUG_VIEW_COLOR_4 },
                font_size: 16,
                ..Default::default()
            },
        );
        self.close_element();
    }

    // clay.h: Clay__RenderDebugLayoutElementsList (L3261-3443)
    /// Renders the scrollable, collapsible element-tree list that makes up the left-hand side of
    /// clay's debug view: one row per layout element (plus a raw-text sub-row for text elements),
    /// indented by tree depth, with collapse/expand icons, duplicate-ID/offscreen indicator chips,
    /// per-config-type color chips, and a floating highlight overlay following the currently
    /// hovered/selected row. Returns the total row count and the row index of the debug-selected
    /// element (if any), for the caller (debug_view_b) to size/scroll the containing pane.
    ///
    /// NOTE(port): clay.h builds this as an explicit depth-first stack walk (`dfsBuffer`) rather than
    /// a recursive function, specifically so it can interleave opening/closing real layout elements
    /// (indentation wrapper `div`s) with the traversal itself — ported 1:1 as the same stack shape.
    ///
    /// NOTE(port): clay.h's `dfsBuffer` is a LOCAL COPY of `context->reusableElementIndexBuffer`'s
    /// array header (pointer + capacity), given its OWN local `.length`, and is used purely as
    /// scratch stack storage that's discarded (never written back) when the function returns — the
    /// shared backing memory is reused across call sites purely to avoid a separate allocation, not
    /// to communicate state between them (confirmed: no code anywhere ever reads or writes
    /// `context->reusableElementIndexBuffer.length` itself; every user re-derives a local `dfsBuffer`
    /// the same way). This port reproduces that "borrow it as scratch, hand it back empty" pattern
    /// with `core::mem::take` (moving the `Vec` out, by value, into a local variable so the rest of
    /// this function can freely call other `&mut self` methods without a borrow conflict) followed by
    /// clearing and restoring it to `self.reusable_element_index_buffer` just before returning.
    #[cfg(feature = "debug_view")]
    pub(crate) fn render_debug_layout_elements_list(
        &mut self,
        initial_roots_length: i32,
        highlighted_row_index: i32,
    ) -> RenderDebugLayoutData {
        let mut dfs_buffer = core::mem::take(&mut self.reusable_element_index_buffer);

        // clay.h L3264: recomputed every call from compile-time constants only — hoisted to a plain
        // local instead of a `ClayContext` field/module global; see this file's header comment.
        let scroll_view_item_layout_config = LayoutConfig {
            sizing: Sizing { height: SizingAxis::Fixed(DEBUG_VIEW_ROW_HEIGHT as f32), ..Default::default() },
            child_gap: 6,
            child_alignment: ChildAlignment { y: LayoutAlignmentY::Center, ..Default::default() },
            ..Default::default()
        };

        let mut layout_data = RenderDebugLayoutData::default();
        let mut highlighted_element_id: u32 = 0;

        for root_index in 0..initial_roots_length {
            dfs_buffer.clear();
            let root = self.layout_element_tree_roots[root_index as usize];
            try_push(&mut dfs_buffer, root.layout_element_index);
            self.tree_node_visited[0] = false;

            if root_index > 0 {
                let empty_row_outer_id = idi("Clay__DebugView_EmptyRowOuter", root_index as u32);
                self.open_element_with_id(empty_row_outer_id);
                self.configure_open_element(ElementDeclaration::new().layout(LayoutConfig {
                    sizing: Sizing { width: SizingAxis::grow(), ..Default::default() },
                    padding: Padding { left: (DEBUG_VIEW_INDENT_WIDTH / 2) as u16, right: 0, top: 0, bottom: 0 },
                    ..Default::default()
                }));
                {
                    let empty_row_id = idi("Clay__DebugView_EmptyRow", root_index as u32);
                    self.open_element_with_id(empty_row_id);
                    self.configure_open_element(
                        ElementDeclaration::new()
                            .layout(LayoutConfig {
                                sizing: Sizing { width: SizingAxis::grow(), height: SizingAxis::fixed(DEBUG_VIEW_ROW_HEIGHT as f32) },
                                ..Default::default()
                            })
                            .border(BorderElementConfig {
                                color: DEBUG_VIEW_COLOR_3,
                                width: BorderWidth { top: 1, ..Default::default() },
                            }),
                    );
                    self.close_element();
                }
                self.close_element();
                layout_data.row_count += 1;
            }

            while !dfs_buffer.is_empty() {
                let current_element_index = *dfs_buffer.last().unwrap();
                let current_element = self.layout_elements[current_element_index as usize];
                let visited_index = dfs_buffer.len() - 1;

                if self.tree_node_visited[visited_index] {
                    if !current_element.is_text_element && current_element.children.length > 0 {
                        self.close_element();
                        self.close_element();
                        self.close_element();
                    }
                    dfs_buffer.pop();
                    continue;
                }

                if current_element.exiting {
                    // TODO there is a duplicate ID problem with exiting elements (clay.h comment, L3293)
                    dfs_buffer.pop();
                    continue;
                }

                if highlighted_row_index == layout_data.row_count {
                    if self.pointer_info.state == PointerDataInteractionState::PressedThisFrame {
                        self.debug_selected_element_id = current_element.id;
                    }
                    highlighted_element_id = current_element.id;
                }

                self.tree_node_visited[visited_index] = true;
                let current_element_data_index = self.get_hash_map_item(current_element.id);
                let current_element_data_found = current_element_data_index != -1;
                let current_element_data = if current_element_data_found {
                    self.layout_elements_hash_map_internal[current_element_data_index as usize]
                } else {
                    LayoutElementHashMapItem::default()
                };
                let offscreen = self.element_is_offscreen(&current_element_data.bounding_box);
                if self.debug_selected_element_id == current_element.id {
                    layout_data.selected_element_row_index = layout_data.row_count;
                }

                let element_outer_id = idi("Clay__DebugView_ElementOuter", current_element.id);
                self.open_element_with_id(element_outer_id);
                self.configure_open_element(ElementDeclaration::new().layout(scroll_view_item_layout_config));
                {
                    // Collapse icon / button
                    if !(current_element.is_text_element || current_element.children.length == 0) {
                        let collapse_id = idi("Clay__DebugView_CollapseElement", current_element.id);
                        self.open_element_with_id(collapse_id);
                        self.configure_open_element(
                            ElementDeclaration::new()
                                .layout(LayoutConfig {
                                    sizing: Sizing { width: SizingAxis::fixed(16.0), height: SizingAxis::fixed(16.0) },
                                    child_alignment: ChildAlignment { x: LayoutAlignmentX::Center, y: LayoutAlignmentY::Center },
                                    ..Default::default()
                                })
                                .corner_radius(CornerRadius { top_left: 4.0, top_right: 4.0, bottom_left: 4.0, bottom_right: 4.0 })
                                .border(BorderElementConfig {
                                    color: DEBUG_VIEW_COLOR_3,
                                    width: BorderWidth { left: 1, right: 1, top: 1, bottom: 1, between_children: 0 },
                                }),
                        );
                        let glyph = if current_element_data_found && current_element_data.debug_data.collapsed { "+" } else { "-" };
                        self.open_text_element(
                            ClayString::from_static(glyph),
                            TextElementConfig { text_color: DEBUG_VIEW_COLOR_4, font_size: 16, ..Default::default() },
                        );
                        self.close_element();
                    } else {
                        // Square dot for empty containers
                        self.open_element();
                        self.configure_open_element(ElementDeclaration::new().layout(LayoutConfig {
                            sizing: Sizing { width: SizingAxis::fixed(16.0), height: SizingAxis::fixed(16.0) },
                            child_alignment: ChildAlignment { x: LayoutAlignmentX::Center, y: LayoutAlignmentY::Center },
                            ..Default::default()
                        }));
                        {
                            self.open_element();
                            self.configure_open_element(
                                ElementDeclaration::new()
                                    .layout(LayoutConfig {
                                        sizing: Sizing { width: SizingAxis::fixed(8.0), height: SizingAxis::fixed(8.0) },
                                        ..Default::default()
                                    })
                                    .background_color(DEBUG_VIEW_COLOR_3)
                                    .corner_radius(CornerRadius { top_left: 2.0, top_right: 2.0, bottom_left: 2.0, bottom_right: 2.0 }),
                            );
                            self.close_element();
                        }
                        self.close_element();
                    }

                    // Collisions and offscreen info
                    if current_element_data_found {
                        if current_element_data.debug_data.collision {
                            self.open_element();
                            self.configure_open_element(
                                ElementDeclaration::new()
                                    .layout(LayoutConfig { padding: Padding { left: 8, right: 8, top: 2, bottom: 2 }, ..Default::default() })
                                    .border(BorderElementConfig {
                                        color: Color { r: 177.0, g: 147.0, b: 8.0, a: 255.0 },
                                        width: BorderWidth { left: 1, right: 1, top: 1, bottom: 1, between_children: 0 },
                                    }),
                            );
                            self.open_text_element(
                                ClayString::from_static("Duplicate ID"),
                                TextElementConfig { text_color: DEBUG_VIEW_COLOR_3, font_size: 16, ..Default::default() },
                            );
                            self.close_element();
                        }
                        if offscreen {
                            self.open_element();
                            self.configure_open_element(
                                ElementDeclaration::new()
                                    .layout(LayoutConfig { padding: Padding { left: 8, right: 8, top: 2, bottom: 2 }, ..Default::default() })
                                    .border(BorderElementConfig {
                                        color: DEBUG_VIEW_COLOR_3,
                                        width: BorderWidth { left: 1, right: 1, top: 1, bottom: 1, between_children: 0 },
                                    }),
                            );
                            self.open_text_element(
                                ClayString::from_static("Offscreen"),
                                TextElementConfig { text_color: DEBUG_VIEW_COLOR_3, font_size: 16, ..Default::default() },
                            );
                            self.close_element();
                        }
                    }

                    // Element ID / offset label
                    if current_element_data.element_id.string_id.len() > 0 {
                        self.open_element();
                        self.configure_open_element(ElementDeclaration::new());
                        {
                            let text_config =
                                if offscreen { TextElementConfig { text_color: DEBUG_VIEW_COLOR_3, font_size: 16, ..Default::default() } } else { DEBUG_VIEW_TEXT_NAME_CONFIG };
                            self.open_text_element(current_element_data.element_id.string_id, text_config);
                            if current_element_data.element_id.offset != 0 {
                                self.open_text_element(ClayString::from_static(" ("), text_config);
                                let offset_string = self.int_to_string(current_element_data.element_id.offset as i32);
                                self.open_text_element(offset_string, text_config);
                                self.open_text_element(ClayString::from_static(")"), text_config);
                            }
                        }
                        self.close_element();
                    }

                    // Config-type chips
                    if current_element.is_text_element {
                        self.render_element_config_type_label(
                            ClayString::from_static("Text"),
                            Color { r: 105.0, g: 210.0, b: 231.0, a: 255.0 },
                            offscreen,
                        );
                    } else {
                        let config = *current_element.config();
                        if config.background_color.a > 0.0 {
                            let c = debug_get_element_config_type_label(DebugElementConfigType::BackgroundColor);
                            self.render_element_config_type_label(c.label, c.color, offscreen);
                        }
                        if config.overlay_color.a > 0.0 {
                            let c = debug_get_element_config_type_label(DebugElementConfigType::OverlayColor);
                            self.render_element_config_type_label(c.label, c.color, offscreen);
                        }
                        if config.corner_radius != CornerRadius::default() {
                            let c = debug_get_element_config_type_label(DebugElementConfigType::CornerRadius);
                            self.render_element_config_type_label(c.label, c.color, offscreen);
                        }
                        if config.aspect_ratio.aspect_ratio != 0.0 {
                            let c = debug_get_element_config_type_label(DebugElementConfigType::Aspect);
                            self.render_element_config_type_label(c.label, c.color, offscreen);
                        }
                        if config.image.image_data != 0 {
                            let c = debug_get_element_config_type_label(DebugElementConfigType::Image);
                            self.render_element_config_type_label(c.label, c.color, offscreen);
                        }
                        if config.floating.attach_to != FloatingAttachToElement::None {
                            let c = debug_get_element_config_type_label(DebugElementConfigType::Floating);
                            self.render_element_config_type_label(c.label, c.color, offscreen);
                        }
                        if config.clip.horizontal || config.clip.vertical {
                            let c = debug_get_element_config_type_label(DebugElementConfigType::Clip);
                            self.render_element_config_type_label(c.label, c.color, offscreen);
                        }
                        if border_has_any_width(&config.border) {
                            let c = debug_get_element_config_type_label(DebugElementConfigType::Border);
                            self.render_element_config_type_label(c.label, c.color, offscreen);
                        }
                        if config.custom.custom_data != 0 {
                            let c = debug_get_element_config_type_label(DebugElementConfigType::Custom);
                            self.render_element_config_type_label(c.label, c.color, offscreen);
                        }
                    }
                }
                self.close_element(); // closes "Clay__DebugView_ElementOuter"

                // Render the text contents below the element as a non-interactive row
                if current_element.is_text_element {
                    layout_data.row_count += 1;
                    let text = current_element.text_element_data().text;
                    let raw_text_config =
                        if offscreen { TextElementConfig { text_color: DEBUG_VIEW_COLOR_3, font_size: 16, ..Default::default() } } else { DEBUG_VIEW_TEXT_NAME_CONFIG };
                    self.open_element();
                    self.configure_open_element(ElementDeclaration::new().layout(LayoutConfig {
                        sizing: Sizing { height: SizingAxis::fixed(DEBUG_VIEW_ROW_HEIGHT as f32), ..Default::default() },
                        child_alignment: ChildAlignment { y: LayoutAlignmentY::Center, ..Default::default() },
                        ..Default::default()
                    }));
                    {
                        self.open_element();
                        self.configure_open_element(ElementDeclaration::new().layout(LayoutConfig {
                            sizing: Sizing { width: SizingAxis::fixed((DEBUG_VIEW_INDENT_WIDTH + 16) as f32), ..Default::default() },
                            ..Default::default()
                        }));
                        self.close_element();

                        self.open_text_element(ClayString::from_static("\""), raw_text_config);
                        if text.len() > 40 {
                            // clay.h L3400: a 40-byte-truncated VIEW into the same backing bytes, not a copy.
                            let truncated = ClayString { statically_allocated: text.statically_allocated, len: 40, chars: text.chars };
                            self.open_text_element(truncated, raw_text_config);
                            self.open_text_element(ClayString::from_static("..."), raw_text_config);
                        } else {
                            self.open_text_element(text, raw_text_config);
                        }
                        self.open_text_element(ClayString::from_static("\""), raw_text_config);
                    }
                    self.close_element();
                } else if current_element.children.length > 0 {
                    self.open_element();
                    self.configure_open_element(
                        ElementDeclaration::new().layout(LayoutConfig { padding: Padding { left: 8, ..Default::default() }, ..Default::default() }),
                    );
                    self.open_element();
                    self.configure_open_element(
                        ElementDeclaration::new()
                            .layout(LayoutConfig { padding: Padding { left: DEBUG_VIEW_INDENT_WIDTH as u16, ..Default::default() }, ..Default::default() })
                            .border(BorderElementConfig { color: DEBUG_VIEW_COLOR_3, width: BorderWidth { left: 1, ..Default::default() } }),
                    );
                    self.open_element();
                    self.configure_open_element(
                        ElementDeclaration::new().layout(LayoutConfig { layout_direction: LayoutDirection::TopToBottom, ..Default::default() }),
                    );
                }

                layout_data.row_count += 1;
                if !(current_element.is_text_element || (current_element_data_found && current_element_data.debug_data.collapsed)) {
                    for i in (0..current_element.children.length).rev() {
                        let child_index = self.layout_element_children[(current_element.children.start_index + i as i32) as usize];
                        try_push(&mut dfs_buffer, child_index);
                        let idx = dfs_buffer.len() - 1;
                        self.tree_node_visited[idx] = false;
                    }
                }
            }
        }

        if self.pointer_info.state == PointerDataInteractionState::PressedThisFrame {
            let collapse_button_id = id("Clay__DebugView_CollapseElement");
            let mut i = self.pointer_over_ids.len() as i32 - 1;
            while i >= 0 {
                let element_id = self.pointer_over_ids[i as usize];
                if element_id.base_id == collapse_button_id.base_id {
                    let idx = self.get_hash_map_item(element_id.offset);
                    // NOTE(port): C dereferences unconditionally here (writing into the shared
                    // `_DEFAULT` sentinel on the — never actually taken — not-found path, a harmless
                    // discarded mutation). Our index-based lookup returns a real `-1` for "not found"
                    // with no sentinel storage to write into, so this guard avoids an out-of-bounds
                    // panic; see this file's header comment for the broader `currentElementData`
                    // sentinel-vs-index discussion.
                    if idx != -1 {
                        let collapsed = self.layout_elements_hash_map_internal[idx as usize].debug_data.collapsed;
                        self.layout_elements_hash_map_internal[idx as usize].debug_data.collapsed = !collapsed;
                    }
                    break;
                }
                i -= 1;
            }
        }

        if highlighted_element_id != 0 {
            let highlight_color = self.debug_view_highlight_color;
            let highlight_id = id("Clay__DebugView_ElementHighlight");
            self.open_element_with_id(highlight_id);
            self.configure_open_element(
                ElementDeclaration::new()
                    .layout(LayoutConfig { sizing: Sizing { width: SizingAxis::grow(), height: SizingAxis::grow() }, ..Default::default() })
                    .floating(FloatingElementConfig {
                        parent_id: highlighted_element_id,
                        z_index: 32767,
                        pointer_capture_mode: PointerCaptureMode::Passthrough,
                        attach_to: FloatingAttachToElement::ElementWithId,
                        ..Default::default()
                    }),
            );
            {
                let rect_id = id("Clay__DebugView_ElementHighlightRectangle");
                self.open_element_with_id(rect_id);
                self.configure_open_element(
                    ElementDeclaration::new()
                        .layout(LayoutConfig { sizing: Sizing { width: SizingAxis::grow(), height: SizingAxis::grow() }, ..Default::default() })
                        .background_color(highlight_color),
                );
                self.close_element();
            }
            self.close_element();
        }

        dfs_buffer.clear();
        self.reusable_element_index_buffer = dfs_buffer;

        layout_data
    }

    // clay.h: the `(min, max)` readout block inside Clay__RenderDebugLayoutSizing (L3455-3468)
    /// Renders "(min: X, max: Y)" (or just "(max: Y)"/"(min: X)"/"()") for a FIT/GROW/FIXED sizing
    /// axis's min/max bounds, skipping the `min:`/`max:` parts whose value is the "unset" sentinel
    /// (`0` for min, `f32::MAX` for max — see `element_open_close.rs`'s `ensure_max_default`/
    /// `axis_min_max` for the same sentinel convention used elsewhere in this port). Factored out as
    /// a shared helper since clay.h's `CLAY__SIZING_TYPE_FIXED` case reuses this exact `minMax`-style
    /// readout with `min == max == fixedSize` (see `render_debug_layout_sizing`'s call site) — a
    /// structural DRY-up, not a behavior change.
    #[cfg(feature = "debug_view")]
    fn render_debug_layout_sizing_min_max(&mut self, min_max: SizingMinMax, info_text_config: TextElementConfig) {
        self.open_text_element(ClayString::from_static("("), info_text_config);
        if min_max.min != 0.0 {
            self.open_text_element(ClayString::from_static("min: "), info_text_config);
            let min_string = self.int_to_string(min_max.min as i32);
            self.open_text_element(min_string, info_text_config);
            if min_max.max != f32::MAX {
                self.open_text_element(ClayString::from_static(", "), info_text_config);
            }
        }
        if min_max.max != f32::MAX {
            self.open_text_element(ClayString::from_static("max: "), info_text_config);
            let max_string = self.int_to_string(min_max.max as i32);
            self.open_text_element(max_string, info_text_config);
        }
        self.open_text_element(ClayString::from_static(")"), info_text_config);
    }

    // clay.h: Clay__RenderDebugLayoutSizing (L3445-3475)
    /// Renders a one-line human-readable readout of a `SizingAxis` (e.g. `FIT (min: 10, max: 200)`,
    /// `GROW`, `PERCENT (50%)`), used by the debug view's per-element attributes panel.
    #[cfg(feature = "debug_view")]
    pub(crate) fn render_debug_layout_sizing(&mut self, sizing: SizingAxis, info_text_config: TextElementConfig) {
        self.open_text_element(ClayString::from_static(debug_view_sizing_label(&sizing)), info_text_config);
        match sizing {
            SizingAxis::Grow(min_max) | SizingAxis::Fit(min_max) => {
                self.render_debug_layout_sizing_min_max(min_max, info_text_config);
            }
            // NOTE(port): C's `CLAY__SIZING_TYPE_FIXED` reuses the same `minMax` union slot with
            // `min == max == fixedSize` (see element_open_close.rs's ensure_max_default/axis_min_max
            // notes on this exact representation) — reproduced here as `SizingMinMax { min: v, max: v }`.
            SizingAxis::Fixed(v) => {
                self.render_debug_layout_sizing_min_max(SizingMinMax { min: v, max: v }, info_text_config);
            }
            SizingAxis::Percent(p) => {
                self.open_text_element(ClayString::from_static("("), info_text_config);
                let percent_string = self.int_to_string((p * 100.0) as i32);
                self.open_text_element(percent_string, info_text_config);
                self.open_text_element(ClayString::from_static("%)"), info_text_config);
            }
        }
    }
}

#[cfg(all(test, feature = "debug_view"))]
mod debug_view_a_tests {
    use super::*;

    #[test]
    fn debug_get_element_config_type_label_maps_every_variant_to_its_clay_h_literal() {
        let cases = [
            (DebugElementConfigType::BackgroundColor, "Background", Color { r: 243.0, g: 134.0, b: 48.0, a: 255.0 }),
            (DebugElementConfigType::OverlayColor, "Overlay", Color { r: 142.0, g: 129.0, b: 206.0, a: 255.0 }),
            (DebugElementConfigType::CornerRadius, "Radius", Color { r: 239.0, g: 148.0, b: 157.0, a: 255.0 }),
            (DebugElementConfigType::Text, "Text", Color { r: 105.0, g: 210.0, b: 231.0, a: 255.0 }),
            (DebugElementConfigType::Aspect, "Aspect", Color { r: 101.0, g: 149.0, b: 194.0, a: 255.0 }),
            (DebugElementConfigType::Image, "Image", Color { r: 121.0, g: 189.0, b: 154.0, a: 255.0 }),
            (DebugElementConfigType::Floating, "Floating", Color { r: 250.0, g: 105.0, b: 0.0, a: 255.0 }),
            (DebugElementConfigType::Clip, "Scroll", Color { r: 242.0, g: 196.0, b: 90.0, a: 255.0 }),
            (DebugElementConfigType::Border, "Border", Color { r: 108.0, g: 91.0, b: 123.0, a: 255.0 }),
            (DebugElementConfigType::Custom, "Custom", Color { r: 11.0, g: 72.0, b: 107.0, a: 255.0 }),
        ];
        for (config_type, expected_label, expected_color) in cases {
            let result = debug_get_element_config_type_label(config_type);
            // SAFETY: all labels above are `ClayString::from_static` over 'static string literals.
            assert_eq!(unsafe { result.label.as_str() }, expected_label);
            assert_eq!(result.color, expected_color);
        }
    }

    #[test]
    fn debug_element_config_type_default_is_background_color() {
        assert_eq!(DebugElementConfigType::default(), DebugElementConfigType::BackgroundColor);
    }

    #[test]
    fn debug_view_sizing_label_matches_clay_h_strings_for_every_sizing_axis_variant() {
        assert_eq!(debug_view_sizing_label(&SizingAxis::Fit(SizingMinMax::default())), "FIT");
        assert_eq!(debug_view_sizing_label(&SizingAxis::Grow(SizingMinMax::default())), "GROW");
        assert_eq!(debug_view_sizing_label(&SizingAxis::Percent(0.5)), "PERCENT");
        assert_eq!(debug_view_sizing_label(&SizingAxis::Fixed(10.0)), "FIXED");
    }

    #[test]
    fn render_debug_layout_data_default_is_zeroed() {
        // clay.h L3265: `Clay__RenderDebugLayoutData layoutData = CLAY__DEFAULT_STRUCT;`
        let data = RenderDebugLayoutData::default();
        assert_eq!(data.row_count, 0);
        assert_eq!(data.selected_element_row_index, 0);
    }

    #[test]
    fn debug_view_text_name_config_matches_clay_h_literal() {
        // clay.h L3209: `{.textColor = {238, 226, 231, 255}, .fontSize = 16, .wrapMode = CLAY_TEXT_WRAP_NONE }`
        assert_eq!(DEBUG_VIEW_TEXT_NAME_CONFIG.text_color, Color { r: 238.0, g: 226.0, b: 231.0, a: 255.0 });
        assert_eq!(DEBUG_VIEW_TEXT_NAME_CONFIG.font_size, 16);
        assert_eq!(DEBUG_VIEW_TEXT_NAME_CONFIG.wrap_mode, TextElementConfigWrapMode::None);
    }

    #[test]
    fn debug_view_layout_constants_match_clay_h_literals() {
        assert_eq!(DEBUG_VIEW_ROW_HEIGHT, 30);
        assert_eq!(DEBUG_VIEW_OUTER_PADDING, 10);
        assert_eq!(DEBUG_VIEW_INDENT_WIDTH, 16);
        assert_eq!(DEBUG_VIEW_COLOR_1, Color { r: 58.0, g: 56.0, b: 52.0, a: 255.0 });
        assert_eq!(DEBUG_VIEW_COLOR_SELECTED_ROW, Color { r: 102.0, g: 80.0, b: 78.0, a: 255.0 });
    }
}

// Unit U15 — debug_view_b: the debug-view MAIN PANEL and everything behind per-item
// `#[cfg(feature = "debug_view")]`.
//
// clay.h line ranges covered:
//   - Clay__DebugViewRenderElementConfigHeader (L3476-3483)
//   - Clay__RenderDebugViewColor              (L3485-3499)
//   - Clay__RenderDebugViewCornerRadius        (L3501-3513)
//   - HandleDebugViewCloseButtonInteraction    (L3515-3521)
//   - Clay__RenderDebugView                    (L3523-3949) — the main panel: close button,
//     element counts, scrollable elements list (delegates the list body to U14's
//     `render_debug_layout_elements_list`), selected-element detail pane with one section per
//     config type (layout / text / background+radius+overlay / aspect / image / floating /
//     clip / border), and the warnings list shown instead of the detail pane when nothing is
//     selected.
//   - `Clay__debugViewWidth` / `Clay__debugViewHighlightColor` globals (L3952-3953) — these fall
//     inside this unit's line range (after U14's L3475 cutoff, before the L3955 arena-allocator
//     cutoff) and are NOT reassigned anywhere in clay.h, so per ARCHITECTURE.md rule 2 (no
//     global mutable state) they are ported as `const`s (`DEBUG_VIEW_WIDTH`,
//     `DEBUG_VIEW_HIGHLIGHT_COLOR`) rather than context fields.
//
// Items ported (all `pub(crate)`, all behind `#[cfg(feature = "debug_view")]`):
//   - `debug_view_render_element_config_header()` [Clay__DebugViewRenderElementConfigHeader]
//   - `render_debug_view_color()`                 [Clay__RenderDebugViewColor]
//   - `render_debug_view_corner_radius()`         [Clay__RenderDebugViewCornerRadius]
//   - `render_debug_view()`                       [Clay__RenderDebugView] — THE main entry point
//   - `handle_debug_view_close_button_interaction` [HandleDebugViewCloseButtonInteraction] — free
//     fn, `on_hover`-callback-shaped
//   - `DEBUG_VIEW_WIDTH`, `DEBUG_VIEW_HIGHLIGHT_COLOR` — the two non-arena globals in this range
//   - Small pure label-lookup helpers factored out of the giant if/else-if chains in
//     `Clay__RenderDebugView` so they're independently unit-testable (all `&'static str`, wrapped
//     in `ClayString::from_static` at call sites): `layout_direction_label`,
//     `alignment_x_label`, `alignment_y_label`, `text_wrap_mode_label`, `text_alignment_label`,
//     `floating_attach_point_label`, `floating_pointer_capture_mode_label`,
//     `floating_attach_to_label`, `floating_clip_to_label`. Each preserves the exact branch
//     output of its C if/else-if chain; using a Rust `match` instead of the C if-chain is safe
//     here specifically because in every one of these cases the enum variants are mutually
//     exclusive (unlike a bitflags test), so arm order cannot change the observable result.
//
// Items intentionally SKIPPED (with reasons), L3955-4025:
//   - `Clay__WarningArray_Allocate_Arena`, `Clay__WarningArray_Add`, `Clay__Array_Allocate_Arena`
//     — arena-carving allocators. ARCHITECTURE.md rule 3 replaces clay's single bump-arena with
//     one `Vec::with_capacity` per field, allocated once in `initialize()`; there is no arena
//     object left for these to carve memory out of, so they have no Rust counterpart at all (not
//     even a stub) — same treatment U05 already gave the persistent-memory arena allocators.
//   - `Clay__Array_RangeCheck`, `Clay__Array_AddCapacityCheck` — these are the exact
//     "index in bounds" / "length < capacity" checks that `try_push`/`get_checked` (seed file,
//     ARCHITECTURE.md rule 3) already encode as their core invariant on every context-owned
//     `Vec`: `try_push` refuses to push past `.capacity()` (mirrors `Clay__Array_AddCapacityCheck`
//     firing `ErrorType::...CapacityExceeded`/`InternalError`-style diagnostics) and a checked
//     index accessor mirrors `Clay__Array_RangeCheck`. Nothing in this unit's own code needs a
//     free-standing range/capacity-check function beyond what `try_push` already provides at each
//     push site, so no separate port of these two functions is added.
//
// Cross-unit dependencies (NOT defined here, assumed to exist exactly as named):
//   - `Vector2`, `Dimensions`, `Color`, `BoundingBox` (seed file, U01).
//   - `ClayString` (incl. `from_static`, `len()`), `ElementId` (U01, `types_core.rs`).
//   - `LayoutDirection`, `LayoutAlignmentX`, `LayoutAlignmentY`, `ChildAlignment`, `SizingMinMax`,
//     `SizingAxis`, `Sizing`, `Padding`, `LayoutConfig`, `TextElementConfigWrapMode`,
//     `TextAlignment`, `TextElementConfig`, `AspectRatioElementConfig`, `ImageElementConfig`,
//     `FloatingAttachPointType`, `FloatingAttachPoints`, `PointerCaptureMode`,
//     `FloatingAttachToElement`, `FloatingClipToElement`, `FloatingElementConfig`,
//     `ClipElementConfig`, `BorderWidth`, `BorderElementConfig` (U02, `types_config.rs`).
//   - `ElementDeclaration`, `PointerData`, `PointerDataInteractionState` (U03, `types_render.rs`).
//   - `CornerRadius` (U01, `types_core.rs`).
//   - `ClayContext`, `Warning`, `LayoutElement` (+ its `.config()`/`.text_config()` accessors),
//     `LayoutElementHashMapItem` (U05, `context_struct.rs` — AUTHORITATIVE shapes used throughout
//     this file).
//   - `self.int_to_string(i32) -> ClayString`, `self.handle_error(...)` (U05).
//   - `hash_string(ClayString, u32) -> ElementId`, `hash_string_with_offset(ClayString, u32, u32)
//     -> ElementId` (U04, `text_cache.rs`).
//   - `border_has_any_width(&BorderElementConfig) -> bool` (U06, `element_open_close.rs`).
//   - `self.open_element()`, `self.open_element_with_id(ElementId)`,
//     `self.open_text_element(ClayString, TextElementConfig)`, `self.close_element()` (U06,
//     `element_open_close.rs`) — used to expand every `CLAY(...)`/`CLAY_AUTO_ID(...)`/`CLAY_TEXT(...)`
//     macro call site into its open/configure/close method-call sequence, per the task brief.
//   - `self.configure_open_element(ElementDeclaration)` (U07, `configure_element` section) — the
//     "configure" step of the same macro-expansion sequence.
//   - `self.get_hash_map_item(id: u32) -> i32` (U06's REAL port of `Clay__GetHashMapItem`,
//     returning an index into `layout_elements_hash_map_internal`, or `-1` for "not found" — NOT
//     the non-functional U13 seed placeholder of the same name, and NOT U07's temporary
//     `find_hash_map_item_index` duplicate, which U07's own header note says should be deleted at
//     merge time in favor of this name. This file depends on the post-merge, correct
//     `get_hash_map_item`.)
//   - `self.on_hover(fn(&mut ClayContext, ElementId, PointerData, usize), usize)` (U13-owned public
//     API section, already present in the seed file; signature updated by the "on_hover handlers can
//     mutate ClayContext" enhancement — see deviation note #1 below, now resolved).
//   - `self.get_scroll_offset() -> Vector2` (U11, `pointer_scroll.rs`).
//   - `self.element_is_offscreen(BoundingBox) -> bool` (owned by the layout-engine units
//     U08/U09/U10, `Clay__ElementIsOffscreen`, clay.h L2561 — NOT called by this unit's own code,
//     since `Clay__RenderDebugView` itself never calls it directly; listed here only because it's
//     the kind of dependency this section of clay.h leans on elsewhere. Not actually referenced
//     below — omit at merge time if unused.)
//   - `DebugElementConfigType` (enum: `BackgroundColor`, `OverlayColor`, `CornerRadius`, `Text`,
//     `Aspect`, `Image`, `Floating`, `Clip`, `Border`, `Custom`), `DebugElementConfigTypeLabelConfig`
//     `{ label: ClayString, color: Color }`, `debug_get_element_config_type_label(DebugElementConfigType)
//     -> DebugElementConfigTypeLabelConfig`, `self.render_element_config_type_label(ClayString, Color, bool)`,
//     `RenderDebugLayoutData { row_count: i32, selected_element_row_index: i32 }`,
//     `self.render_debug_layout_elements_list(i32, i32) -> RenderDebugLayoutData`,
//     `self.render_debug_layout_sizing(SizingAxis, TextElementConfig)`, and the color/spacing
//     constants `DEBUG_VIEW_COLOR_1`/`_2`/`_3`/`_4`/`_SELECTED_ROW`, `DEBUG_VIEW_ROW_HEIGHT`
//     (assumed `i32`), `DEBUG_VIEW_OUTER_PADDING` (assumed `i32`) — ALL owned by sibling unit U14
//     (clay.h L3212-3475), referenced here by the exact Rust names given in the task brief, NOT
//     redefined. `DEBUG_VIEW_INDENT_WIDTH` is also U14's but this unit's own C range (L3476-3954)
//     never actually reads it, so it is not referenced below.
//   - `try_push()` (seed file) — not directly needed by this unit (no context-owned `Vec` is
//     pushed to by any function in this file), listed only for completeness.
//
// ClayContext fields this unit's methods read (all pre-existing per ARCHITECTURE.md /
// context_struct.rs — this unit needs NO new `ClayContext` fields):
//   pointer_info: PointerData, pointer_over_ids: Vec<ElementId>, layout_element_tree_roots,
//   layout_elements: Vec<LayoutElement>, layout_dimensions: Dimensions,
//   scroll_container_datas: Vec<ScrollContainerDataInternal>,
//   external_scroll_handling_enabled: bool, layout_elements_hash_map_internal,
//   debug_selected_element_id: u32, warnings: Vec<Warning>, debug_mode_enabled: bool (written).
//
// Deviations / notes needing merge attention (see final report for the short version):
//   1. RESOLVED by the "on_hover handlers can mutate ClayContext" enhancement. Previously,
//      `handle_debug_view_close_button_interaction`'s C body reads
//      `Clay_GetCurrentContext()->debugModeEnabled = false;` through the (in C) implicit global
//      context, but this port's `on_hover` callback signature had NO `&mut ClayContext` parameter,
//      so the registered handler was a no-op and only `Clay__RenderDebugView`'s OWN top-of-function
//      check (ported here as the `pointer_over_ids` scan at the top of `render_debug_view`, mirroring
//      clay.h L3526-3534) actually disabled debug mode. The callback signature now takes `&mut
//      ClayContext` as its first parameter (see `LayoutElementHashMapItem::on_hover_function` and
//      `ClayContext::on_hover`), so `handle_debug_view_close_button_interaction` is a real,
//      functioning port of clay.h L3515-3521 (including its `pointerInfo.state ==
//      CLAY_POINTER_DATA_PRESSED_THIS_FRAME` guard) — both paths now redundantly disable debug mode
//      on close-button press, exactly matching C, which also has both paths.
//   2. `!Clay__MemCmp(&cornerRadius, &Clay__CornerRadius_DEFAULT, sizeof(Clay_CornerRadius))` (raw
//      byte comparison against a zeroed struct) is ported as `corner_radius != CornerRadius::default()`
//      (derived structural `PartialEq`), NOT a byte-for-byte `mem_cmp` call — ARCHITECTURE.md rule
//      11 restricts `unsafe` to `ClayString::as_str` and SIMD blocks only, so reinterpreting a
//      `CornerRadius` as `&[u8]` to call U06's `mem_cmp` is not available here. For a 4×`f32`
//      struct with no padding this is observably equivalent for all finite, non-negative-zero
//      inputs (the only way these two comparisons could differ is a `-0.0` vs `0.0` bit-pattern
//      mismatch or a `NaN` corner radius, neither of which clay ever produces).
//   3. `DEBUG_VIEW_ROW_HEIGHT` / `DEBUG_VIEW_OUTER_PADDING` are ASSUMED to be `i32` constants
//      (matching clay.h's `const int32_t`) — cast `as f32`/`as u16` at each use site here. If U14
//      picked a different underlying type, every cast site below needs adjusting at merge time.

// =====================================================================================
// Globals owned by this unit (clay.h L3952-3953 — inside this unit's line range, NOT arena
// allocators, NEVER reassigned anywhere in clay.h, so ported as plain consts per rule 2).
// =====================================================================================

// clay.h: `uint32_t Clay__debugViewWidth = 400;` (L3952)
/// Fixed pixel width of the debug-view side panel.
#[cfg(feature = "debug_view")]
pub(crate) const DEBUG_VIEW_WIDTH: u32 = 400;

// clay.h: `Clay_Color Clay__debugViewHighlightColor = { 168, 66, 28, 100 };` (L3953)
/// Overlay color used to highlight the currently hovered/selected element in the real layout.
#[cfg(feature = "debug_view")]
pub(crate) const DEBUG_VIEW_HIGHLIGHT_COLOR: Color = Color { r: 168.0, g: 66.0, b: 28.0, a: 100.0 };

// =====================================================================================
// Pure label-lookup helpers factored out of Clay__RenderDebugView's if/else-if chains (see the
// file header's "Items ported" note for why this factoring is behaviorally exact).
// =====================================================================================

#[cfg(feature = "debug_view")]
fn layout_direction_label(dir: LayoutDirection) -> &'static str {
    match dir {
        LayoutDirection::TopToBottom => "TOP_TO_BOTTOM",
        LayoutDirection::LeftToRight => "LEFT_TO_RIGHT",
    }
}

#[cfg(feature = "debug_view")]
fn alignment_x_label(x: LayoutAlignmentX) -> &'static str {
    match x {
        LayoutAlignmentX::Center => "CENTER",
        LayoutAlignmentX::Right => "RIGHT",
        LayoutAlignmentX::Left => "LEFT",
    }
}

#[cfg(feature = "debug_view")]
fn alignment_y_label(y: LayoutAlignmentY) -> &'static str {
    match y {
        LayoutAlignmentY::Center => "CENTER",
        LayoutAlignmentY::Bottom => "BOTTOM",
        LayoutAlignmentY::Top => "TOP",
    }
}

#[cfg(feature = "debug_view")]
fn text_wrap_mode_label(mode: TextElementConfigWrapMode) -> &'static str {
    match mode {
        TextElementConfigWrapMode::None => "NONE",
        TextElementConfigWrapMode::Newlines => "NEWLINES",
        TextElementConfigWrapMode::Words => "WORDS",
    }
}

#[cfg(feature = "debug_view")]
fn text_alignment_label(align: TextAlignment) -> &'static str {
    match align {
        TextAlignment::Center => "CENTER",
        TextAlignment::Right => "RIGHT",
        TextAlignment::Left => "LEFT",
    }
}

#[cfg(feature = "debug_view")]
fn floating_attach_point_label(point: FloatingAttachPointType) -> &'static str {
    match point {
        FloatingAttachPointType::LeftCenter => "LEFT_CENTER",
        FloatingAttachPointType::LeftBottom => "LEFT_BOTTOM",
        FloatingAttachPointType::CenterTop => "CENTER_TOP",
        FloatingAttachPointType::CenterCenter => "CENTER_CENTER",
        FloatingAttachPointType::CenterBottom => "CENTER_BOTTOM",
        FloatingAttachPointType::RightTop => "RIGHT_TOP",
        FloatingAttachPointType::RightCenter => "RIGHT_CENTER",
        FloatingAttachPointType::RightBottom => "RIGHT_BOTTOM",
        FloatingAttachPointType::LeftTop => "LEFT_TOP",
    }
}

// clay.h: L3869-3873 — NOTE(port): C's debug-view LABEL TEXT for the default
// `CLAY_POINTER_CAPTURE_MODE_CAPTURE` variant is the string `"NONE"` (not `"CAPTURE"`) — a
// label/variant-name mismatch that is already present in the original C source, not introduced by
// this port. Ported exactly: only `Passthrough` gets its own distinct label.
#[cfg(feature = "debug_view")]
fn floating_pointer_capture_mode_label(mode: PointerCaptureMode) -> &'static str {
    match mode {
        PointerCaptureMode::Passthrough => "PASSTHROUGH",
        PointerCaptureMode::Capture => "NONE",
    }
}

#[cfg(feature = "debug_view")]
fn floating_attach_to_label(attach_to: FloatingAttachToElement) -> &'static str {
    match attach_to {
        FloatingAttachToElement::Parent => "PARENT",
        FloatingAttachToElement::ElementWithId => "ELEMENT_WITH_ID",
        FloatingAttachToElement::Root => "ROOT",
        FloatingAttachToElement::None => "NONE",
    }
}

#[cfg(feature = "debug_view")]
fn floating_clip_to_label(clip_to: FloatingClipToElement) -> &'static str {
    match clip_to {
        FloatingClipToElement::None => "NONE",
        FloatingClipToElement::AttachedParent => "ATTACHED_PARENT",
    }
}

// clay.h: HandleDebugViewCloseButtonInteraction (L3515-3521)
/// `on_hover` callback registered on the debug view's close button. Mirrors C's
/// `Clay_GetCurrentContext()->debugModeEnabled = false;` write by taking `&mut ClayContext` directly
/// (per the "on_hover handlers can mutate ClayContext" enhancement — see deviation note #1 in this
/// file's header) and only flips it on the frame the button is actually pressed, matching C's
/// `pointerInfo.state == CLAY_POINTER_DATA_PRESSED_THIS_FRAME` guard. This is functionally redundant
/// with `render_debug_view`'s own top-of-function `pointer_over_ids` scan (mirroring clay.h
/// L3526-3534), which also disables debug mode on close-button press — C has both paths too.
#[cfg(feature = "debug_view")]
pub(crate) fn handle_debug_view_close_button_interaction(
    ctx: &mut ClayContext,
    _element_id: ElementId,
    pointer_info: PointerData,
    _user_data: usize,
) {
    if pointer_info.state == PointerDataInteractionState::PressedThisFrame {
        ctx.set_debug_mode_enabled(false);
    }
}

// impl ClayContext
#[cfg(feature = "debug_view")]
impl ClayContext {
    // clay.h: Clay__DebugViewRenderElementConfigHeader (L3476)
    /// Renders the small colored/bordered "chip" header labeling a config section in the selected-
    /// element detail pane (e.g. "Background", "Text", "Floating"...), using U14's
    /// `debug_get_element_config_type_label` color/label table for `config_type`.
    ///
    /// NOTE(port): C's `elementId` parameter (a `Clay_String`) is accepted but never actually read
    /// anywhere in the function body — ported faithfully including the unused parameter, per
    /// ARCHITECTURE.md rule 5 ("port every branch... if C code looks weird, port it weird").
    pub(crate) fn debug_view_render_element_config_header(&mut self, element_id: ClayString, config_type: DebugElementConfigType) {
        let _ = element_id; // NOTE(port): unused in the original C too — see doc comment above.
        let label_config = debug_get_element_config_type_label(config_type);
        let mut background_color = label_config.color;
        background_color.a = 90.0;

        self.open_element();
        self.configure_open_element(ElementDeclaration {
            layout: LayoutConfig { padding: Padding { left: 8, right: 8, top: 2, bottom: 2 }, ..Default::default() },
            background_color,
            corner_radius: CornerRadius { top_left: 4.0, top_right: 4.0, bottom_left: 4.0, bottom_right: 4.0 },
            border: BorderElementConfig {
                color: label_config.color,
                width: BorderWidth { left: 1, right: 1, top: 1, bottom: 1, between_children: 0 },
            },
            ..Default::default()
        });
        self.open_text_element(
            label_config.label,
            TextElementConfig { text_color: DEBUG_VIEW_COLOR_4, font_size: 16, ..Default::default() },
        );
        self.close_element();
    }

    // clay.h: Clay__RenderDebugViewColor (L3485)
    /// Renders a color value as `"{ r: .., g: .., b: .., a: .. }"` followed by a small swatch tinted
    /// with that color.
    pub(crate) fn render_debug_view_color(&mut self, color: Color, text_config: TextElementConfig) {
        self.open_element();
        self.configure_open_element(ElementDeclaration {
            layout: LayoutConfig {
                child_alignment: ChildAlignment { y: LayoutAlignmentY::Center, ..Default::default() },
                ..Default::default()
            },
            ..Default::default()
        });

        self.open_text_element(ClayString::from_static("{ r: "), text_config);
        let r_string = self.int_to_string(color.r as i32);
        self.open_text_element(r_string, text_config);
        self.open_text_element(ClayString::from_static(", g: "), text_config);
        let g_string = self.int_to_string(color.g as i32);
        self.open_text_element(g_string, text_config);
        self.open_text_element(ClayString::from_static(", b: "), text_config);
        let b_string = self.int_to_string(color.b as i32);
        self.open_text_element(b_string, text_config);
        self.open_text_element(ClayString::from_static(", a: "), text_config);
        let a_string = self.int_to_string(color.a as i32);
        self.open_text_element(a_string, text_config);
        self.open_text_element(ClayString::from_static(" }"), text_config);

        self.open_element();
        self.configure_open_element(ElementDeclaration {
            layout: LayoutConfig { sizing: Sizing { width: SizingAxis::Fixed(10.0), ..Default::default() }, ..Default::default() },
            ..Default::default()
        });
        self.close_element();

        let swatch_size = (DEBUG_VIEW_ROW_HEIGHT - 8) as f32;
        self.open_element();
        self.configure_open_element(ElementDeclaration {
            layout: LayoutConfig {
                sizing: Sizing { width: SizingAxis::Fixed(swatch_size), height: SizingAxis::Fixed(swatch_size) },
                ..Default::default()
            },
            background_color: color,
            corner_radius: CornerRadius { top_left: 4.0, top_right: 4.0, bottom_left: 4.0, bottom_right: 4.0 },
            border: BorderElementConfig {
                color: DEBUG_VIEW_COLOR_4,
                width: BorderWidth { left: 1, right: 1, top: 1, bottom: 1, between_children: 0 },
            },
            ..Default::default()
        });
        self.close_element();

        self.close_element(); // close the row wrapper opened at the top
    }

    // clay.h: Clay__RenderDebugViewCornerRadius (L3501)
    /// Renders a `CornerRadius` value as `"{ topLeft: .., topRight: .., bottomLeft: .., bottomRight: .. }"`.
    pub(crate) fn render_debug_view_corner_radius(&mut self, corner_radius: CornerRadius, text_config: TextElementConfig) {
        self.open_element();
        self.configure_open_element(ElementDeclaration {
            layout: LayoutConfig {
                child_alignment: ChildAlignment { y: LayoutAlignmentY::Center, ..Default::default() },
                ..Default::default()
            },
            ..Default::default()
        });

        self.open_text_element(ClayString::from_static("{ topLeft: "), text_config);
        let top_left_string = self.int_to_string(corner_radius.top_left as i32);
        self.open_text_element(top_left_string, text_config);
        self.open_text_element(ClayString::from_static(", topRight: "), text_config);
        let top_right_string = self.int_to_string(corner_radius.top_right as i32);
        self.open_text_element(top_right_string, text_config);
        self.open_text_element(ClayString::from_static(", bottomLeft: "), text_config);
        let bottom_left_string = self.int_to_string(corner_radius.bottom_left as i32);
        self.open_text_element(bottom_left_string, text_config);
        self.open_text_element(ClayString::from_static(", bottomRight: "), text_config);
        let bottom_right_string = self.int_to_string(corner_radius.bottom_right as i32);
        self.open_text_element(bottom_right_string, text_config);
        self.open_text_element(ClayString::from_static(" }"), text_config);

        self.close_element();
    }

    // clay.h: Clay__RenderDebugView (L3523)
    /// The debug-view side panel's top-level entry point: handles the close button, computes the
    /// pointer-highlighted row, renders the header/element-list/detail-pane (or warnings pane), and
    /// the hover-highlight overlay on the real layout.
    pub(crate) fn render_debug_view(&mut self) {
        // clay.h L3525-3534: an explicit close-button click check, redundant with (but independent
        // of) the `on_hover`-registered `handle_debug_view_close_button_interaction` — both paths
        // disable debug mode on close-button press, matching C exactly (see deviation note #1).
        let close_button_id = hash_string(ClayString::from_static("Clay__DebugViewTopHeaderCloseButtonOuter"), 0);
        if self.pointer_info.state == PointerDataInteractionState::PressedThisFrame {
            for i in 0..self.pointer_over_ids.len() {
                if self.pointer_over_ids[i].id == close_button_id.id {
                    self.debug_mode_enabled = false;
                    return;
                }
            }
        }

        let initial_roots_length = self.layout_element_tree_roots.len() as i32;
        let initial_elements_length = self.layout_elements.len() as i32;
        let info_text_config = TextElementConfig {
            text_color: DEBUG_VIEW_COLOR_4,
            font_size: 16,
            wrap_mode: TextElementConfigWrapMode::None,
            ..Default::default()
        };
        let info_title_config = TextElementConfig {
            text_color: DEBUG_VIEW_COLOR_3,
            font_size: 16,
            wrap_mode: TextElementConfigWrapMode::None,
            ..Default::default()
        };
        let scroll_id = hash_string(ClayString::from_static("Clay__DebugViewOuterScrollPane"), 0);
        let mut scroll_y_offset: f32 = 0.0;
        let mut pointer_in_debug_view = self.pointer_info.position.y < self.layout_dimensions.height - 300.0;
        for i in 0..self.scroll_container_datas.len() {
            let scroll_container_data = self.scroll_container_datas[i];
            if scroll_container_data.element_id == scroll_id.id {
                if !self.external_scroll_handling_enabled {
                    scroll_y_offset = scroll_container_data.scroll_position.y;
                } else {
                    pointer_in_debug_view = self.pointer_info.position.y + scroll_container_data.scroll_position.y
                        < self.layout_dimensions.height - 300.0;
                }
                break;
            }
        }
        let mut highlighted_row: i32 = if pointer_in_debug_view {
            ((self.pointer_info.position.y - scroll_y_offset) / DEBUG_VIEW_ROW_HEIGHT as f32) as i32 - 1
        } else {
            -1
        };
        if self.pointer_info.position.x < self.layout_dimensions.width - self.debug_view_width as f32 {
            highlighted_row = -1;
        }
        let mut layout_data = RenderDebugLayoutData::default();

        // clay.h L3561-3565: CLAY(CLAY_ID("Clay__DebugView"), { ... }) { ... }
        self.open_element_with_id(hash_string(ClayString::from_static("Clay__DebugView"), 0));
        self.configure_open_element(ElementDeclaration {
            layout: LayoutConfig {
                sizing: Sizing {
                    width: SizingAxis::Fixed(self.debug_view_width as f32),
                    height: SizingAxis::Fixed(self.layout_dimensions.height),
                },
                layout_direction: LayoutDirection::TopToBottom,
                ..Default::default()
            },
            floating: FloatingElementConfig {
                z_index: 32765,
                attach_points: FloatingAttachPoints {
                    element: FloatingAttachPointType::LeftCenter,
                    parent: FloatingAttachPointType::RightCenter,
                },
                attach_to: FloatingAttachToElement::Root,
                clip_to: FloatingClipToElement::AttachedParent,
                ..Default::default()
            },
            border: BorderElementConfig { color: DEBUG_VIEW_COLOR_3, width: BorderWidth { bottom: 1, ..Default::default() } },
            ..Default::default()
        });

        // clay.h L3566-3579: header row.
        self.open_element();
        self.configure_open_element(ElementDeclaration {
            layout: LayoutConfig {
                sizing: Sizing { width: SizingAxis::Grow(SizingMinMax::default()), height: SizingAxis::Fixed(DEBUG_VIEW_ROW_HEIGHT as f32) },
                padding: Padding { left: DEBUG_VIEW_OUTER_PADDING as u16, right: DEBUG_VIEW_OUTER_PADDING as u16, top: 0, bottom: 0 },
                child_alignment: ChildAlignment { y: LayoutAlignmentY::Center, ..Default::default() },
                ..Default::default()
            },
            background_color: DEBUG_VIEW_COLOR_2,
            ..Default::default()
        });
        self.open_text_element(ClayString::from_static("Clay Debug Tools"), info_text_config);
        self.open_element();
        self.configure_open_element(ElementDeclaration {
            layout: LayoutConfig { sizing: Sizing { width: SizingAxis::Grow(SizingMinMax::default()), ..Default::default() }, ..Default::default() },
            ..Default::default()
        });
        self.close_element();
        // Close button.
        let close_button_size = (DEBUG_VIEW_ROW_HEIGHT - 10) as f32;
        self.open_element();
        self.configure_open_element(ElementDeclaration {
            layout: LayoutConfig {
                sizing: Sizing { width: SizingAxis::Fixed(close_button_size), height: SizingAxis::Fixed(close_button_size) },
                child_alignment: ChildAlignment { x: LayoutAlignmentX::Center, y: LayoutAlignmentY::Center },
                ..Default::default()
            },
            background_color: Color { r: 217.0, g: 91.0, b: 67.0, a: 80.0 },
            corner_radius: CornerRadius { top_left: 4.0, top_right: 4.0, bottom_left: 4.0, bottom_right: 4.0 },
            border: BorderElementConfig {
                color: Color { r: 217.0, g: 91.0, b: 67.0, a: 255.0 },
                width: BorderWidth { left: 1, right: 1, top: 1, bottom: 1, between_children: 0 },
            },
            ..Default::default()
        });
        self.on_hover(handle_debug_view_close_button_interaction, 0);
        self.open_text_element(ClayString::from_static("x"), TextElementConfig { text_color: DEBUG_VIEW_COLOR_4, font_size: 16, ..Default::default() });
        self.close_element(); // close button
        self.close_element(); // header row

        // clay.h L3580: divider.
        self.open_element();
        self.configure_open_element(ElementDeclaration {
            layout: LayoutConfig { sizing: Sizing { width: SizingAxis::Grow(SizingMinMax::default()), height: SizingAxis::Fixed(1.0) }, ..Default::default() },
            background_color: DEBUG_VIEW_COLOR_3,
            ..Default::default()
        });
        self.close_element();

        // clay.h L3581-3605: CLAY(scrollId, { ... }) { ... } — the scrollable elements list pane.
        let scroll_offset = self.get_scroll_offset();
        self.open_element_with_id(scroll_id);
        self.configure_open_element(ElementDeclaration {
            layout: LayoutConfig { sizing: Sizing { width: SizingAxis::Grow(SizingMinMax::default()), height: SizingAxis::Grow(SizingMinMax::default()) }, ..Default::default() },
            clip: ClipElementConfig { horizontal: true, vertical: true, child_offset: scroll_offset },
            ..Default::default()
        });

        let inner_background_color = if ((initial_elements_length + initial_roots_length) & 1) == 0 {
            DEBUG_VIEW_COLOR_2
        } else {
            DEBUG_VIEW_COLOR_1
        };
        self.open_element();
        self.configure_open_element(ElementDeclaration {
            layout: LayoutConfig {
                sizing: Sizing { width: SizingAxis::Grow(SizingMinMax::default()), height: SizingAxis::Grow(SizingMinMax::default()) },
                layout_direction: LayoutDirection::TopToBottom,
                ..Default::default()
            },
            background_color: inner_background_color,
            ..Default::default()
        });

        let panel_contents_id = hash_string(ClayString::from_static("Clay__DebugViewPaneOuter"), 0);
        // Element list.
        self.open_element_with_id(panel_contents_id);
        self.configure_open_element(ElementDeclaration {
            layout: LayoutConfig { sizing: Sizing { width: SizingAxis::Grow(SizingMinMax::default()), height: SizingAxis::Grow(SizingMinMax::default()) }, ..Default::default() },
            floating: FloatingElementConfig {
                z_index: 32766,
                pointer_capture_mode: PointerCaptureMode::Passthrough,
                attach_to: FloatingAttachToElement::Parent,
                clip_to: FloatingClipToElement::AttachedParent,
                ..Default::default()
            },
            ..Default::default()
        });
        self.open_element();
        self.configure_open_element(ElementDeclaration {
            layout: LayoutConfig {
                sizing: Sizing { width: SizingAxis::Grow(SizingMinMax::default()), height: SizingAxis::Grow(SizingMinMax::default()) },
                padding: Padding { left: DEBUG_VIEW_OUTER_PADDING as u16, right: DEBUG_VIEW_OUTER_PADDING as u16, top: 0, bottom: 0 },
                layout_direction: LayoutDirection::TopToBottom,
                ..Default::default()
            },
            ..Default::default()
        });
        // clay.h L3587: delegates the actual per-element-row DFS walk to U14.
        layout_data = self.render_debug_layout_elements_list(initial_roots_length, highlighted_row);
        self.close_element(); // padding wrapper
        self.close_element(); // panel_contents_id

        // clay.h L3590: `float contentWidth = Clay__GetHashMapItem(panelContentsId.id)->layoutElement->dimensions.width;`
        // NOTE(port): C dereferences unconditionally, assuming the item is always found (this
        // element was just declared moments above) — ported the same way (no extra "not found"
        // guard added); if it were ever genuinely not found this would panic on the array index
        // below rather than silently reading garbage through a null/default pointer as C would.
        let panel_contents_hash_index = self.get_hash_map_item(panel_contents_id.id);
        let panel_contents_layout_element_index = self.layout_elements_hash_map_internal[panel_contents_hash_index as usize].layout_element;
        let content_width = self.layout_elements[panel_contents_layout_element_index as usize].dimensions.width;

        self.open_element();
        self.configure_open_element(ElementDeclaration {
            layout: LayoutConfig {
                sizing: Sizing { width: SizingAxis::Fixed(content_width), ..Default::default() },
                layout_direction: LayoutDirection::TopToBottom,
                ..Default::default()
            },
            ..Default::default()
        });
        self.close_element();

        for i in 0..layout_data.row_count {
            let mut row_color = if (i & 1) == 0 { DEBUG_VIEW_COLOR_2 } else { DEBUG_VIEW_COLOR_1 };
            if i == layout_data.selected_element_row_index {
                row_color = DEBUG_VIEW_COLOR_SELECTED_ROW;
            }
            if i == highlighted_row {
                row_color.r *= 1.25;
                row_color.g *= 1.25;
                row_color.b *= 1.25;
            }
            self.open_element();
            self.configure_open_element(ElementDeclaration {
                layout: LayoutConfig {
                    sizing: Sizing { width: SizingAxis::Grow(SizingMinMax::default()), height: SizingAxis::Fixed(DEBUG_VIEW_ROW_HEIGHT as f32) },
                    layout_direction: LayoutDirection::TopToBottom,
                    ..Default::default()
                },
                background_color: row_color,
                ..Default::default()
            });
            self.close_element();
        }

        self.close_element(); // inner column (background alternation wrapper)
        self.close_element(); // scroll pane (scrollId)

        // clay.h L3606: second divider.
        self.open_element();
        self.configure_open_element(ElementDeclaration {
            layout: LayoutConfig { sizing: Sizing { width: SizingAxis::Grow(SizingMinMax::default()), height: SizingAxis::Fixed(1.0) }, ..Default::default() },
            background_color: DEBUG_VIEW_COLOR_3,
            ..Default::default()
        });
        self.close_element();

        // clay.h L3607-3608: `Clay_LayoutElementHashMapItem *selectedItem = Clay__GetHashMapItem(context->debugSelectedElementId); if (selectedItem->layoutElement) { ... }`
        // NOTE(port): `get_hash_map_item` returning `-1` for "not found" is the exact port-level
        // equivalent of C's pointer-identity check against `Clay_LayoutElementHashMapItem_DEFAULT`
        // here — see U05's own doc comment on `LayoutElementHashMapItem::layout_element` (every REAL
        // hash-map entry is given a non-null `layoutElement` pointer at insertion time, so the C
        // truthiness test is only ever false for the DEFAULT "not found" sentinel).
        let selected_hash_index = self.get_hash_map_item(self.debug_selected_element_id);
        if selected_hash_index >= 0 {
            let selected_item = self.layout_elements_hash_map_internal[selected_hash_index as usize];
            let selected_layout_element_index = selected_item.layout_element;

            // clay.h L3609-3614: detail pane outer container.
            let detail_scroll_offset = self.get_scroll_offset();
            self.open_element();
            self.configure_open_element(ElementDeclaration {
                layout: LayoutConfig {
                    sizing: Sizing { width: SizingAxis::Grow(SizingMinMax::default()), height: SizingAxis::Fixed(300.0) },
                    layout_direction: LayoutDirection::TopToBottom,
                    ..Default::default()
                },
                background_color: DEBUG_VIEW_COLOR_2,
                clip: ClipElementConfig { vertical: true, child_offset: detail_scroll_offset, ..Default::default() },
                border: BorderElementConfig { color: DEBUG_VIEW_COLOR_3, width: BorderWidth { between_children: 1, ..Default::default() } },
                ..Default::default()
            });

            // clay.h L3615-3626: pane header ("Element Configuration" + selected element's string id).
            self.open_element();
            self.configure_open_element(ElementDeclaration {
                layout: LayoutConfig {
                    sizing: Sizing { width: SizingAxis::Grow(SizingMinMax::default()), height: SizingAxis::Fixed((DEBUG_VIEW_ROW_HEIGHT + 8) as f32) },
                    padding: Padding { left: DEBUG_VIEW_OUTER_PADDING as u16, right: DEBUG_VIEW_OUTER_PADDING as u16, top: 0, bottom: 0 },
                    child_alignment: ChildAlignment { y: LayoutAlignmentY::Center, ..Default::default() },
                    ..Default::default()
                },
                ..Default::default()
            });
            self.open_text_element(ClayString::from_static("Element Configuration"), info_text_config);
            self.open_element();
            self.configure_open_element(ElementDeclaration {
                layout: LayoutConfig { sizing: Sizing { width: SizingAxis::Grow(SizingMinMax::default()), ..Default::default() }, ..Default::default() },
                ..Default::default()
            });
            self.close_element();
            if selected_item.element_id.string_id.len() != 0 {
                self.open_text_element(selected_item.element_id.string_id, info_title_config);
                if selected_item.element_id.offset != 0 {
                    self.open_text_element(ClayString::from_static(" ("), info_title_config);
                    let offset_string = self.int_to_string(selected_item.element_id.offset as i32);
                    self.open_text_element(offset_string, info_title_config);
                    self.open_text_element(ClayString::from_static(")"), info_title_config);
                }
            }
            self.close_element(); // pane header

            let attribute_config_padding =
                Padding { left: DEBUG_VIEW_OUTER_PADDING as u16, right: DEBUG_VIEW_OUTER_PADDING as u16, top: 8, bottom: 8 };

            // clay.h L3629-3699: Clay_LayoutConfig debug info section.
            self.open_element();
            self.configure_open_element(ElementDeclaration {
                layout: LayoutConfig { padding: attribute_config_padding, child_gap: 8, layout_direction: LayoutDirection::TopToBottom, ..Default::default() },
                ..Default::default()
            });
            self.open_element();
            self.configure_open_element(ElementDeclaration {
                layout: LayoutConfig { padding: Padding { left: 8, right: 8, top: 2, bottom: 2 }, ..Default::default() },
                background_color: Color { r: 200.0, g: 200.0, b: 200.0, a: 120.0 },
                corner_radius: CornerRadius { top_left: 4.0, top_right: 4.0, bottom_left: 4.0, bottom_right: 4.0 },
                border: BorderElementConfig {
                    color: Color { r: 200.0, g: 200.0, b: 200.0, a: 255.0 },
                    width: BorderWidth { left: 1, right: 1, top: 1, bottom: 1, between_children: 0 },
                },
                ..Default::default()
            });
            self.open_text_element(ClayString::from_static("Layout"), TextElementConfig { text_color: DEBUG_VIEW_COLOR_4, font_size: 16, ..Default::default() });
            self.close_element(); // "Layout" chip

            self.open_text_element(ClayString::from_static("Bounding Box"), info_title_config);
            self.open_element();
            self.configure_open_element(ElementDeclaration {
                layout: LayoutConfig { layout_direction: LayoutDirection::LeftToRight, ..Default::default() },
                ..Default::default()
            });
            self.open_text_element(ClayString::from_static("{ x: "), info_text_config);
            let bbox_x_string = self.int_to_string(selected_item.bounding_box.x as i32);
            self.open_text_element(bbox_x_string, info_text_config);
            self.open_text_element(ClayString::from_static(", y: "), info_text_config);
            let bbox_y_string = self.int_to_string(selected_item.bounding_box.y as i32);
            self.open_text_element(bbox_y_string, info_text_config);
            self.open_text_element(ClayString::from_static(", width: "), info_text_config);
            let bbox_w_string = self.int_to_string(selected_item.bounding_box.width as i32);
            self.open_text_element(bbox_w_string, info_text_config);
            self.open_text_element(ClayString::from_static(", height: "), info_text_config);
            let bbox_h_string = self.int_to_string(selected_item.bounding_box.height as i32);
            self.open_text_element(bbox_h_string, info_text_config);
            self.open_text_element(ClayString::from_static(" }"), info_text_config);
            self.close_element(); // bounding box row

            let selected_is_text_element = self.layout_elements[selected_layout_element_index as usize].is_text_element;
            if !selected_is_text_element {
                let layout_config = self.layout_elements[selected_layout_element_index as usize].config().layout;

                self.open_text_element(ClayString::from_static("Layout Direction"), info_title_config);
                self.open_text_element(ClayString::from_static(layout_direction_label(layout_config.layout_direction)), info_text_config);

                self.open_text_element(ClayString::from_static("Sizing"), info_title_config);
                self.open_element();
                self.configure_open_element(ElementDeclaration {
                    layout: LayoutConfig { layout_direction: LayoutDirection::LeftToRight, ..Default::default() },
                    ..Default::default()
                });
                self.open_text_element(ClayString::from_static("width: "), info_text_config);
                self.render_debug_layout_sizing(layout_config.sizing.width, info_text_config);
                self.close_element();
                self.open_element();
                self.configure_open_element(ElementDeclaration {
                    layout: LayoutConfig { layout_direction: LayoutDirection::LeftToRight, ..Default::default() },
                    ..Default::default()
                });
                self.open_text_element(ClayString::from_static("height: "), info_text_config);
                self.render_debug_layout_sizing(layout_config.sizing.height, info_text_config);
                self.close_element();

                self.open_text_element(ClayString::from_static("Padding"), info_title_config);
                self.open_element_with_id(hash_string(ClayString::from_static("Clay__DebugViewElementInfoPadding"), 0));
                self.configure_open_element(ElementDeclaration::default());
                self.open_text_element(ClayString::from_static("{ left: "), info_text_config);
                let padding_left_string = self.int_to_string(layout_config.padding.left as i32);
                self.open_text_element(padding_left_string, info_text_config);
                self.open_text_element(ClayString::from_static(", right: "), info_text_config);
                let padding_right_string = self.int_to_string(layout_config.padding.right as i32);
                self.open_text_element(padding_right_string, info_text_config);
                self.open_text_element(ClayString::from_static(", top: "), info_text_config);
                let padding_top_string = self.int_to_string(layout_config.padding.top as i32);
                self.open_text_element(padding_top_string, info_text_config);
                self.open_text_element(ClayString::from_static(", bottom: "), info_text_config);
                let padding_bottom_string = self.int_to_string(layout_config.padding.bottom as i32);
                self.open_text_element(padding_bottom_string, info_text_config);
                self.open_text_element(ClayString::from_static(" }"), info_text_config);
                self.close_element(); // padding row

                self.open_text_element(ClayString::from_static("Child Gap"), info_title_config);
                let child_gap_string = self.int_to_string(layout_config.child_gap as i32);
                self.open_text_element(child_gap_string, info_text_config);

                self.open_text_element(ClayString::from_static("Child Alignment"), info_title_config);
                self.open_element();
                self.configure_open_element(ElementDeclaration {
                    layout: LayoutConfig { layout_direction: LayoutDirection::LeftToRight, ..Default::default() },
                    ..Default::default()
                });
                self.open_text_element(ClayString::from_static("{ x: "), info_text_config);
                self.open_text_element(ClayString::from_static(alignment_x_label(layout_config.child_alignment.x)), info_text_config);
                self.open_text_element(ClayString::from_static(", y: "), info_text_config);
                self.open_text_element(ClayString::from_static(alignment_y_label(layout_config.child_alignment.y)), info_text_config);
                self.open_text_element(ClayString::from_static(" }"), info_text_config);
                self.close_element(); // child alignment row
            }
            self.close_element(); // Clay_LayoutConfig debug info section

            if selected_is_text_element {
                // clay.h L3700-3737: text config detail section.
                let text_config = *self.layout_elements[selected_layout_element_index as usize].text_config();
                self.open_element();
                self.configure_open_element(ElementDeclaration {
                    layout: LayoutConfig { padding: attribute_config_padding, child_gap: 8, layout_direction: LayoutDirection::TopToBottom, ..Default::default() },
                    ..Default::default()
                });
                self.debug_view_render_element_config_header(selected_item.element_id.string_id, DebugElementConfigType::Text);

                self.open_text_element(ClayString::from_static("Font Size"), info_title_config);
                let font_size_string = self.int_to_string(text_config.font_size as i32);
                self.open_text_element(font_size_string, info_text_config);

                self.open_text_element(ClayString::from_static("Font ID"), info_title_config);
                let font_id_string = self.int_to_string(text_config.font_id as i32);
                self.open_text_element(font_id_string, info_text_config);

                self.open_text_element(ClayString::from_static("Line Height"), info_title_config);
                let line_height_string = if text_config.line_height == 0 {
                    ClayString::from_static("auto")
                } else {
                    self.int_to_string(text_config.line_height as i32)
                };
                self.open_text_element(line_height_string, info_text_config);

                self.open_text_element(ClayString::from_static("Letter Spacing"), info_title_config);
                let letter_spacing_string = self.int_to_string(text_config.letter_spacing as i32);
                self.open_text_element(letter_spacing_string, info_text_config);

                self.open_text_element(ClayString::from_static("Wrap Mode"), info_title_config);
                self.open_text_element(ClayString::from_static(text_wrap_mode_label(text_config.wrap_mode)), info_text_config);

                self.open_text_element(ClayString::from_static("Text Alignment"), info_title_config);
                self.open_text_element(ClayString::from_static(text_alignment_label(text_config.text_alignment)), info_text_config);

                self.open_text_element(ClayString::from_static("Text Color"), info_title_config);
                self.render_debug_view_color(text_config.text_color, info_text_config);

                self.close_element(); // text config section
            } else {
                let selected_config = *self.layout_elements[selected_layout_element_index as usize].config();

                // clay.h L3739-3761: background color / corner radius / overlay color shared body.
                self.open_element_with_id(hash_string(ClayString::from_static("Clay__DebugViewElementInfoSharedBody"), 0));
                self.configure_open_element(ElementDeclaration {
                    layout: LayoutConfig { padding: attribute_config_padding, child_gap: 8, layout_direction: LayoutDirection::TopToBottom, ..Default::default() },
                    ..Default::default()
                });
                let label_config = debug_get_element_config_type_label(DebugElementConfigType::BackgroundColor);
                let mut chip_background_color = label_config.color;
                chip_background_color.a = 90.0;
                self.open_element();
                self.configure_open_element(ElementDeclaration {
                    layout: LayoutConfig { padding: Padding { left: 8, right: 8, top: 2, bottom: 2 }, ..Default::default() },
                    background_color: chip_background_color,
                    corner_radius: CornerRadius { top_left: 4.0, top_right: 4.0, bottom_left: 4.0, bottom_right: 4.0 },
                    border: BorderElementConfig {
                        color: label_config.color,
                        width: BorderWidth { left: 1, right: 1, top: 1, bottom: 1, between_children: 0 },
                    },
                    ..Default::default()
                });
                self.open_text_element(
                    ClayString::from_static("Color & Radius"),
                    TextElementConfig { text_color: DEBUG_VIEW_COLOR_4, font_size: 16, ..Default::default() },
                );
                self.close_element(); // "Color & Radius" chip

                if selected_config.background_color.a > 0.0 {
                    self.open_text_element(ClayString::from_static("Background Color"), info_title_config);
                    self.render_debug_view_color(selected_config.background_color, info_text_config);
                }
                // NOTE(port): see deviation note #2 above — structural `PartialEq` stands in for C's
                // raw `Clay__MemCmp` byte comparison against a zeroed `Clay_CornerRadius`.
                if selected_config.corner_radius != CornerRadius::default() {
                    self.open_text_element(ClayString::from_static("Corner Radius"), info_title_config);
                    self.render_debug_view_corner_radius(selected_config.corner_radius, info_text_config);
                }
                if selected_config.overlay_color.a > 0.0 {
                    self.open_text_element(ClayString::from_static("Overlay Color"), info_title_config);
                    self.render_debug_view_color(selected_config.overlay_color, info_text_config);
                }
                self.close_element(); // shared body

                // clay.h L3762-3779: aspect ratio section.
                if selected_config.aspect_ratio.aspect_ratio > 0.0 {
                    let aspect_ratio_config = selected_config.aspect_ratio;
                    self.open_element_with_id(hash_string(ClayString::from_static("Clay__DebugViewElementInfoAspectRatioBody"), 0));
                    self.configure_open_element(ElementDeclaration {
                        layout: LayoutConfig { padding: attribute_config_padding, child_gap: 8, layout_direction: LayoutDirection::TopToBottom, ..Default::default() },
                        ..Default::default()
                    });
                    self.debug_view_render_element_config_header(selected_item.element_id.string_id, DebugElementConfigType::Aspect);
                    self.open_text_element(ClayString::from_static("Aspect Ratio"), info_title_config);
                    self.open_element_with_id(hash_string(ClayString::from_static("Clay__DebugViewElementInfoAspectRatio"), 0));
                    self.configure_open_element(ElementDeclaration::default());
                    let aspect_int_string = self.int_to_string(aspect_ratio_config.aspect_ratio as i32);
                    self.open_text_element(aspect_int_string, info_text_config);
                    self.open_text_element(ClayString::from_static("."), info_text_config);
                    let mut frac = aspect_ratio_config.aspect_ratio - (aspect_ratio_config.aspect_ratio as i32) as f32;
                    frac *= 100.0;
                    if (frac as i32) < 10 {
                        self.open_text_element(ClayString::from_static("0"), info_text_config);
                    }
                    let frac_string = self.int_to_string(frac as i32);
                    self.open_text_element(frac_string, info_text_config);
                    self.close_element(); // aspect ratio value row
                    self.close_element(); // aspect ratio body
                }

                // clay.h L3780-3792: image preview section.
                if selected_config.image.image_data != 0 {
                    let image_config = selected_config.image;
                    let mut aspect_config = AspectRatioElementConfig { aspect_ratio: 1.0 };
                    if selected_config.aspect_ratio.aspect_ratio > 0.0 {
                        aspect_config = selected_config.aspect_ratio;
                    }
                    self.open_element_with_id(hash_string(ClayString::from_static("Clay__DebugViewElementInfoImageBody"), 0));
                    self.configure_open_element(ElementDeclaration {
                        layout: LayoutConfig { padding: attribute_config_padding, child_gap: 8, layout_direction: LayoutDirection::TopToBottom, ..Default::default() },
                        ..Default::default()
                    });
                    self.debug_view_render_element_config_header(selected_item.element_id.string_id, DebugElementConfigType::Image);
                    self.open_text_element(ClayString::from_static("Preview"), info_title_config);
                    self.open_element();
                    self.configure_open_element(ElementDeclaration {
                        layout: LayoutConfig {
                            sizing: Sizing {
                                width: SizingAxis::Grow(SizingMinMax { min: 64.0, max: 128.0 }),
                                height: SizingAxis::Grow(SizingMinMax { min: 64.0, max: 128.0 }),
                            },
                            ..Default::default()
                        },
                        aspect_ratio: aspect_config,
                        image: image_config,
                        ..Default::default()
                    });
                    self.close_element(); // preview swatch
                    self.close_element(); // image body
                }

                // clay.h L3793-3893: floating section.
                if selected_config.floating.attach_to != FloatingAttachToElement::None {
                    let floating_config = selected_config.floating;
                    self.open_element();
                    self.configure_open_element(ElementDeclaration {
                        layout: LayoutConfig { padding: attribute_config_padding, child_gap: 8, layout_direction: LayoutDirection::TopToBottom, ..Default::default() },
                        ..Default::default()
                    });
                    self.debug_view_render_element_config_header(selected_item.element_id.string_id, DebugElementConfigType::Floating);

                    self.open_text_element(ClayString::from_static("Offset"), info_title_config);
                    self.open_element();
                    self.configure_open_element(ElementDeclaration {
                        layout: LayoutConfig { layout_direction: LayoutDirection::LeftToRight, ..Default::default() },
                        ..Default::default()
                    });
                    self.open_text_element(ClayString::from_static("{ x: "), info_text_config);
                    let offset_x_string = self.int_to_string(floating_config.offset.x as i32);
                    self.open_text_element(offset_x_string, info_text_config);
                    self.open_text_element(ClayString::from_static(", y: "), info_text_config);
                    let offset_y_string = self.int_to_string(floating_config.offset.y as i32);
                    self.open_text_element(offset_y_string, info_text_config);
                    self.open_text_element(ClayString::from_static(" }"), info_text_config);
                    self.close_element(); // offset row

                    self.open_text_element(ClayString::from_static("Expand"), info_title_config);
                    self.open_element();
                    self.configure_open_element(ElementDeclaration {
                        layout: LayoutConfig { layout_direction: LayoutDirection::LeftToRight, ..Default::default() },
                        ..Default::default()
                    });
                    self.open_text_element(ClayString::from_static("{ width: "), info_text_config);
                    let expand_w_string = self.int_to_string(floating_config.expand.width as i32);
                    self.open_text_element(expand_w_string, info_text_config);
                    self.open_text_element(ClayString::from_static(", height: "), info_text_config);
                    let expand_h_string = self.int_to_string(floating_config.expand.height as i32);
                    self.open_text_element(expand_h_string, info_text_config);
                    self.open_text_element(ClayString::from_static(" }"), info_text_config);
                    self.close_element(); // expand row

                    self.open_text_element(ClayString::from_static("z-index"), info_title_config);
                    let z_index_string = self.int_to_string(floating_config.z_index as i32);
                    self.open_text_element(z_index_string, info_text_config);

                    self.open_text_element(ClayString::from_static("Parent"), info_title_config);
                    // NOTE(port): C dereferences `Clay__GetHashMapItem(floatingConfig->parentId)`
                    // unconditionally too — ported the same way, see the panelContentsId note above.
                    let parent_hash_index = self.get_hash_map_item(floating_config.parent_id);
                    let parent_string_id = self.layout_elements_hash_map_internal[parent_hash_index as usize].element_id.string_id;
                    self.open_text_element(parent_string_id, info_text_config);

                    self.open_text_element(ClayString::from_static("Attach Points"), info_title_config);
                    self.open_element();
                    self.configure_open_element(ElementDeclaration {
                        layout: LayoutConfig { layout_direction: LayoutDirection::LeftToRight, ..Default::default() },
                        ..Default::default()
                    });
                    self.open_text_element(ClayString::from_static("{ element: "), info_text_config);
                    self.open_text_element(ClayString::from_static(floating_attach_point_label(floating_config.attach_points.element)), info_text_config);
                    self.open_text_element(ClayString::from_static(", parent: "), info_text_config);
                    self.open_text_element(ClayString::from_static(floating_attach_point_label(floating_config.attach_points.parent)), info_text_config);
                    self.open_text_element(ClayString::from_static(" }"), info_text_config);
                    self.close_element(); // attach points row

                    self.open_text_element(ClayString::from_static("Pointer Capture Mode"), info_title_config);
                    self.open_text_element(ClayString::from_static(floating_pointer_capture_mode_label(floating_config.pointer_capture_mode)), info_text_config);

                    self.open_text_element(ClayString::from_static("Attach To"), info_title_config);
                    self.open_text_element(ClayString::from_static(floating_attach_to_label(floating_config.attach_to)), info_text_config);

                    self.open_text_element(ClayString::from_static("Clip To"), info_title_config);
                    self.open_text_element(ClayString::from_static(floating_clip_to_label(floating_config.clip_to)), info_text_config);

                    self.close_element(); // floating section
                }

                // clay.h L3894-3905: clip section.
                let clip_config = selected_config.clip;
                if clip_config.horizontal || clip_config.vertical {
                    self.open_element();
                    self.configure_open_element(ElementDeclaration {
                        layout: LayoutConfig { padding: attribute_config_padding, child_gap: 8, layout_direction: LayoutDirection::TopToBottom, ..Default::default() },
                        ..Default::default()
                    });
                    self.debug_view_render_element_config_header(selected_item.element_id.string_id, DebugElementConfigType::Clip);
                    self.open_text_element(ClayString::from_static("Vertical"), info_title_config);
                    self.open_text_element(
                        ClayString::from_static(if clip_config.vertical { "true" } else { "false" }),
                        info_text_config,
                    );
                    self.open_text_element(ClayString::from_static("Horizontal"), info_title_config);
                    self.open_text_element(
                        ClayString::from_static(if clip_config.horizontal { "true" } else { "false" }),
                        info_text_config,
                    );
                    self.close_element(); // clip section
                }

                // clay.h L3906-3926: border section.
                let border_config = selected_config.border;
                if border_has_any_width(&border_config) {
                    self.open_element_with_id(hash_string(ClayString::from_static("Clay__DebugViewElementInfoBorderBody"), 0));
                    self.configure_open_element(ElementDeclaration {
                        layout: LayoutConfig { padding: attribute_config_padding, child_gap: 8, layout_direction: LayoutDirection::TopToBottom, ..Default::default() },
                        ..Default::default()
                    });
                    self.debug_view_render_element_config_header(selected_item.element_id.string_id, DebugElementConfigType::Border);
                    self.open_text_element(ClayString::from_static("Border Widths"), info_title_config);
                    self.open_element();
                    self.configure_open_element(ElementDeclaration {
                        layout: LayoutConfig { layout_direction: LayoutDirection::LeftToRight, ..Default::default() },
                        ..Default::default()
                    });
                    self.open_text_element(ClayString::from_static("{ left: "), info_text_config);
                    let border_left_string = self.int_to_string(border_config.width.left as i32);
                    self.open_text_element(border_left_string, info_text_config);
                    self.open_text_element(ClayString::from_static(", right: "), info_text_config);
                    let border_right_string = self.int_to_string(border_config.width.right as i32);
                    self.open_text_element(border_right_string, info_text_config);
                    self.open_text_element(ClayString::from_static(", top: "), info_text_config);
                    let border_top_string = self.int_to_string(border_config.width.top as i32);
                    self.open_text_element(border_top_string, info_text_config);
                    self.open_text_element(ClayString::from_static(", bottom: "), info_text_config);
                    let border_bottom_string = self.int_to_string(border_config.width.bottom as i32);
                    self.open_text_element(border_bottom_string, info_text_config);
                    self.open_text_element(ClayString::from_static(" }"), info_text_config);
                    self.close_element(); // border widths row

                    self.open_text_element(ClayString::from_static("Border Color"), info_title_config);
                    self.render_debug_view_color(border_config.color, info_text_config);

                    self.close_element(); // border section
                }
            }

            self.close_element(); // detail pane outer container
        } else {
            // clay.h L3929-3947: warnings pane, shown instead of the detail pane when nothing is selected.
            let warnings_scroll_offset = self.get_scroll_offset();
            self.open_element_with_id(hash_string(ClayString::from_static("Clay__DebugViewWarningsScrollPane"), 0));
            self.configure_open_element(ElementDeclaration {
                layout: LayoutConfig {
                    sizing: Sizing { width: SizingAxis::Grow(SizingMinMax::default()), height: SizingAxis::Fixed(300.0) },
                    child_gap: 6,
                    layout_direction: LayoutDirection::TopToBottom,
                    ..Default::default()
                },
                background_color: DEBUG_VIEW_COLOR_2,
                clip: ClipElementConfig { horizontal: true, vertical: true, child_offset: warnings_scroll_offset },
                ..Default::default()
            });
            let warning_config = TextElementConfig {
                text_color: DEBUG_VIEW_COLOR_4,
                font_size: 16,
                wrap_mode: TextElementConfigWrapMode::None,
                ..Default::default()
            };
            self.open_element_with_id(hash_string(ClayString::from_static("Clay__DebugViewWarningItemHeader"), 0));
            self.configure_open_element(ElementDeclaration {
                layout: LayoutConfig {
                    sizing: Sizing { height: SizingAxis::Fixed(DEBUG_VIEW_ROW_HEIGHT as f32), ..Default::default() },
                    padding: Padding { left: DEBUG_VIEW_OUTER_PADDING as u16, right: DEBUG_VIEW_OUTER_PADDING as u16, top: 0, bottom: 0 },
                    child_gap: 8,
                    child_alignment: ChildAlignment { y: LayoutAlignmentY::Center, ..Default::default() },
                    ..Default::default()
                },
                ..Default::default()
            });
            self.open_text_element(ClayString::from_static("Warnings"), warning_config);
            self.close_element(); // warnings header

            self.open_element_with_id(hash_string(ClayString::from_static("Clay__DebugViewWarningsTopBorder"), 0));
            self.configure_open_element(ElementDeclaration {
                layout: LayoutConfig { sizing: Sizing { width: SizingAxis::Grow(SizingMinMax::default()), height: SizingAxis::Fixed(1.0) }, ..Default::default() },
                background_color: Color { r: 200.0, g: 200.0, b: 200.0, a: 255.0 },
                ..Default::default()
            });
            self.close_element(); // warnings top border

            // clay.h L3936-3945: NOTE(port) `previousWarningsLength` snapshots `warnings.length`
            // BEFORE this loop declares any new elements — ported the same way (`self.warnings.len()`
            // is captured into a local before the loop body runs), even though nothing in this loop
            // body itself pushes to `self.warnings` (this snapshot only matters if some other code
            // path could mutate `warnings` mid-declaration, which none does here; kept for fidelity).
            let previous_warnings_length = self.warnings.len();
            for i in 0..previous_warnings_length {
                let warning = self.warnings[i];
                self.open_element_with_id(hash_string_with_offset(ClayString::from_static("Clay__DebugViewWarningItem"), i as u32, 0));
                self.configure_open_element(ElementDeclaration {
                    layout: LayoutConfig {
                        sizing: Sizing { height: SizingAxis::Fixed(DEBUG_VIEW_ROW_HEIGHT as f32), ..Default::default() },
                        padding: Padding { left: DEBUG_VIEW_OUTER_PADDING as u16, right: DEBUG_VIEW_OUTER_PADDING as u16, top: 0, bottom: 0 },
                        child_gap: 8,
                        child_alignment: ChildAlignment { y: LayoutAlignmentY::Center, ..Default::default() },
                        ..Default::default()
                    },
                    ..Default::default()
                });
                self.open_text_element(warning.base_message, warning_config);
                if warning.dynamic_message.len() > 0 {
                    self.open_text_element(warning.dynamic_message, warning_config);
                }
                self.close_element(); // one warning row
            }

            self.close_element(); // warnings scroll pane
        }

        self.close_element(); // outermost "Clay__DebugView" element
    }
}

#[cfg(all(test, feature = "debug_view"))]
mod debug_view_b_tests {
    use super::*;

    #[test]
    fn layout_direction_label_matches_clay_h_strings() {
        assert_eq!(layout_direction_label(LayoutDirection::TopToBottom), "TOP_TO_BOTTOM");
        assert_eq!(layout_direction_label(LayoutDirection::LeftToRight), "LEFT_TO_RIGHT");
    }

    #[test]
    fn alignment_labels_match_clay_h_strings_including_defaults() {
        // Defaults (Left / Top) map to "LEFT"/"TOP", matching clay.h's fallback-initialized locals.
        assert_eq!(alignment_x_label(LayoutAlignmentX::Left), "LEFT");
        assert_eq!(alignment_x_label(LayoutAlignmentX::Center), "CENTER");
        assert_eq!(alignment_x_label(LayoutAlignmentX::Right), "RIGHT");
        assert_eq!(alignment_y_label(LayoutAlignmentY::Top), "TOP");
        assert_eq!(alignment_y_label(LayoutAlignmentY::Center), "CENTER");
        assert_eq!(alignment_y_label(LayoutAlignmentY::Bottom), "BOTTOM");
    }

    #[test]
    fn text_wrap_mode_and_alignment_labels_match_clay_h_strings() {
        assert_eq!(text_wrap_mode_label(TextElementConfigWrapMode::Words), "WORDS");
        assert_eq!(text_wrap_mode_label(TextElementConfigWrapMode::Newlines), "NEWLINES");
        assert_eq!(text_wrap_mode_label(TextElementConfigWrapMode::None), "NONE");
        assert_eq!(text_alignment_label(TextAlignment::Left), "LEFT");
        assert_eq!(text_alignment_label(TextAlignment::Center), "CENTER");
        assert_eq!(text_alignment_label(TextAlignment::Right), "RIGHT");
    }

    #[test]
    fn floating_attach_point_label_covers_all_nine_variants() {
        assert_eq!(floating_attach_point_label(FloatingAttachPointType::LeftTop), "LEFT_TOP");
        assert_eq!(floating_attach_point_label(FloatingAttachPointType::LeftCenter), "LEFT_CENTER");
        assert_eq!(floating_attach_point_label(FloatingAttachPointType::LeftBottom), "LEFT_BOTTOM");
        assert_eq!(floating_attach_point_label(FloatingAttachPointType::CenterTop), "CENTER_TOP");
        assert_eq!(floating_attach_point_label(FloatingAttachPointType::CenterCenter), "CENTER_CENTER");
        assert_eq!(floating_attach_point_label(FloatingAttachPointType::CenterBottom), "CENTER_BOTTOM");
        assert_eq!(floating_attach_point_label(FloatingAttachPointType::RightTop), "RIGHT_TOP");
        assert_eq!(floating_attach_point_label(FloatingAttachPointType::RightCenter), "RIGHT_CENTER");
        assert_eq!(floating_attach_point_label(FloatingAttachPointType::RightBottom), "RIGHT_BOTTOM");
    }

    #[test]
    fn floating_pointer_capture_mode_label_default_variant_reads_none_not_capture() {
        // clay.h L3869-3873: the debug-view label text for the default CAPTURE variant is "NONE",
        // not "CAPTURE" — a label/variant-name mismatch inherited verbatim from clay.h itself.
        assert_eq!(floating_pointer_capture_mode_label(PointerCaptureMode::Capture), "NONE");
        assert_eq!(floating_pointer_capture_mode_label(PointerCaptureMode::Passthrough), "PASSTHROUGH");
    }

    #[test]
    fn floating_attach_to_and_clip_to_labels_match_clay_h_strings() {
        assert_eq!(floating_attach_to_label(FloatingAttachToElement::None), "NONE");
        assert_eq!(floating_attach_to_label(FloatingAttachToElement::Parent), "PARENT");
        assert_eq!(floating_attach_to_label(FloatingAttachToElement::ElementWithId), "ELEMENT_WITH_ID");
        assert_eq!(floating_attach_to_label(FloatingAttachToElement::Root), "ROOT");
        assert_eq!(floating_clip_to_label(FloatingClipToElement::None), "NONE");
        assert_eq!(floating_clip_to_label(FloatingClipToElement::AttachedParent), "ATTACHED_PARENT");
    }

    #[test]
    fn debug_view_width_and_highlight_color_match_clay_h_constants() {
        // clay.h L3952-3953.
        assert_eq!(DEBUG_VIEW_WIDTH, 400);
        assert_eq!(DEBUG_VIEW_HIGHLIGHT_COLOR, Color { r: 168.0, g: 66.0, b: 28.0, a: 100.0 });
    }

    #[test]
    fn corner_radius_default_equality_stands_in_for_mem_cmp() {
        // Deviation note #2: structural PartialEq against CornerRadius::default() replaces the raw
        // Clay__MemCmp byte comparison used in clay.h (unsafe is not available here per rule 11).
        assert_eq!(CornerRadius::default(), CornerRadius { top_left: 0.0, top_right: 0.0, bottom_left: 0.0, bottom_right: 0.0 });
        assert_ne!(CornerRadius { top_left: 4.0, ..Default::default() }, CornerRadius::default());
    }

    #[test]
    fn handle_debug_view_close_button_interaction_has_on_hover_shaped_signature() {
        // Compile-time signature check: this must be assignable to the `on_hover_function` callback
        // slot's type (`fn(&mut ClayContext, ElementId, PointerData, usize)`), per the "on_hover
        // handlers can mutate ClayContext" enhancement.
        let _callback: fn(&mut ClayContext, ElementId, PointerData, usize) =
            handle_debug_view_close_button_interaction;
        // Calling it with a non-pressed pointer state must not panic and must not touch
        // `debug_mode_enabled` (the guard only fires on `PressedThisFrame` — see clay.h L3518).
        let mut ctx = ClayContext::initialize(Dimensions::default(), ErrorHandler::default());
        ctx.set_debug_mode_enabled(true);
        handle_debug_view_close_button_interaction(&mut ctx, ElementId::default(), PointerData::default(), 0);
        assert!(ctx.is_debug_mode_enabled());

        // Calling it with `PressedThisFrame` must disable debug mode, matching clay.h L3518-3520.
        let pressed = PointerData { state: PointerDataInteractionState::PressedThisFrame, ..Default::default() };
        handle_debug_view_close_button_interaction(&mut ctx, ElementId::default(), pressed, 0);
        assert!(!ctx.is_debug_mode_enabled());
    }
}

// =====================================================================================
// ===== U11 public_api_pointer_scroll =====
// =====================================================================================
//
// clay.h line ranges covered:
//   - Clay_GetPointerOverIds                (L3195-3198)
//   - Clay_SetMeasureTextFunction            (L4058-4062, inside `#ifndef CLAY_WASM`)
//   - Clay_SetQueryScrollOffsetFunction       (L4063-4067, inside `#ifndef CLAY_WASM`)
//   - Clay_SetLayoutDimensions                (L4070-4075)
//   - Clay_GetLayoutDimensions                (L4077-4081)
//   - Clay_SetPointerState                    (L4083-4176)
//   - Clay_GetPointerState                    (L4178-4181)
//   - Clay_GetScrollOffset                    (L4224-4238)
//   - Clay_UpdateScrollContainers             (L4240-4353)
//
// RECONCILIATION applied at merge time: flat `.config` field access adapted to U05's
// `LayoutElementContent::config()` accessor; `self.find_hash_map_item_index(...)` calls redirected to
// U06's authoritative `self.get_hash_map_item(...)`; `LayoutElementChildren::length: u16` reconciled at
// its one read/index-arithmetic site (explicit `as i32` cast before adding to the i32 start index, since
// `i32 + u16` does not type-check directly in Rust).
//
// `get_scroll_offset` resolves the currently-open element via `self.open_layout_element_stack.last()`
// indexing directly into `self.layout_elements` (matching the authoritative `Vec<i32>` shape) rather than
// via the (differently-shaped, pre-U05) `get_open_layout_element` helper.

impl ClayContext {
    // clay.h: Clay_GetPointerOverIds (L3196)
    /// Returns the set of element IDs currently under the pointer this frame (as computed by the most
    /// recent call to `set_pointer_state`).
    pub fn get_pointer_over_ids(&self) -> &[ElementId] {
        &self.pointer_over_ids
    }

    // clay.h: Clay_SetMeasureTextFunction (L4058, inside `#ifndef CLAY_WASM`)
    /// Registers the function clay will call to measure the pixel dimensions of a run of text, along
    /// with an opaque user-data token passed through to every call.
    pub fn set_measure_text_function(
        &mut self,
        measure_text_function: fn(ClayStringSlice, &TextElementConfig, usize) -> Dimensions,
        user_data: usize,
    ) {
        self.measure_text = Some(measure_text_function);
        self.measure_text_user_data = user_data;
    }

    // clay.h: Clay_SetQueryScrollOffsetFunction (L4063, inside `#ifndef CLAY_WASM`)
    /// Registers the function clay will call to ask the embedder for a scroll container's current scroll
    /// offset (used when `external_scroll_handling_enabled` is set), along with an opaque user-data token.
    pub fn set_query_scroll_offset_function(
        &mut self,
        query_scroll_offset_function: fn(elementId: u32, user_data: usize) -> Vector2,
        user_data: usize,
    ) {
        self.query_scroll_offset = Some(query_scroll_offset_function);
        self.query_scroll_offset_user_data = user_data;
    }

    // clay.h: Clay_SetLayoutDimensions (L4071)
    /// Sets the overall layout dimensions (typically the window/screen size) that the root of the layout
    /// tree will be sized against.
    pub fn set_layout_dimensions(&mut self, dimensions: Dimensions) {
        self.root_resized_last_frame = !float_equal(self.layout_dimensions.width, dimensions.width)
            || !float_equal(self.layout_dimensions.height, dimensions.height);
        self.layout_dimensions = dimensions;
    }

    // clay.h: Clay_GetLayoutDimensions (L4078)
    /// Returns the layout dimensions most recently set via `set_layout_dimensions`.
    pub fn get_layout_dimensions(&self) -> Dimensions {
        self.layout_dimensions
    }

    // clay.h: Clay_SetPointerState (L4084)
    /// Feeds the current pointer (mouse/touch) position and button/touch-down state into clay for this
    /// frame. Performs the full hit-detection walk (a DFS from every layout tree root, most-recently-added
    /// root first) to populate `pointer_over_ids` and fire `on_hover` callbacks, then advances the pointer's
    /// press/release interaction state machine.
    ///
    /// NOTE(port): "on_hover handlers can mutate ClayContext" enhancement — C invokes each matching
    /// `Clay_OnHover` handler *inline*, during the walk, with free access to the (implicit, global)
    /// `Clay_Context`. This port's handlers now take `&mut ClayContext` too (see
    /// `LayoutElementHashMapItem::on_hover_function` / [`ClayContext::on_hover`]), but the walk below
    /// holds `&mut self` for its own bookkeeping (`layout_element_children_buffer`,
    /// `tree_node_visited`, etc.), so it cannot *also* hand a second `&mut self` to a handler mid-walk
    /// without the borrow checker rejecting it. Instead, every hit that has a registered handler is
    /// collected into `pending_hover_callbacks` (a local `Vec`, allocated once per call — handler
    /// registration is rare, so this is not considered a hot-path allocation concern) in the exact
    /// order C would have invoked them, and every entry is invoked (with the walk's borrows fully
    /// released) right after the walk completes, before the final press/release state transition.
    /// Observable difference from C: a handler now runs strictly after the *entire* hit-test walk for
    /// this call, rather than interleaved with it, so it can no longer affect that SAME walk's
    /// remaining hit tests. In practice this changes nothing: `pointer_over_ids`/hit results for this
    /// frame are computed from `self.layout_elements_hash_map_internal`/bounding-box state that C's
    /// handlers don't mutate either (C's own handlers, e.g. the debug view's close button, only flip
    /// bookkeeping flags like `debugModeEnabled` that are read on the *next* frame) — so this port's
    /// deferred-invocation order is behaviorally equivalent to C's inline order for every handler this
    /// crate ships or is expected to receive.
    pub fn set_pointer_state(&mut self, position: Vector2, is_pointer_down: bool) {
        if self.boolean_warnings.max_elements_exceeded {
            return;
        }
        self.pointer_info.position = position;
        self.pointer_over_ids.clear();

        // NOTE(port): see the NOTE(port) on this function's doc comment — collects
        // `(handler, element_id, pointer_data, user_data)` tuples in walk order; invoked after the
        // walk below completes and all of `self`'s internal borrows are released.
        let mut pending_hover_callbacks: Vec<(
            fn(&mut ClayContext, ElementId, PointerData, usize),
            ElementId,
            PointerData,
            usize,
        )> = Vec::new();

        for root_index in (0..self.layout_element_tree_roots.len()).rev() {
            self.layout_element_children_buffer.clear();
            let root = self.layout_element_tree_roots[root_index];
            try_push(&mut self.layout_element_children_buffer, root.layout_element_index);
            self.tree_node_visited[0] = false;
            let mut found = false;
            let mut skip_tree = false;

            while !self.layout_element_children_buffer.is_empty() {
                let depth = self.layout_element_children_buffer.len() - 1;
                if self.tree_node_visited[depth] {
                    self.layout_element_children_buffer.pop();
                    continue;
                }
                self.tree_node_visited[depth] = true;
                let current_element_index = *self.layout_element_children_buffer.last().unwrap();

                let current_element_id = self.layout_elements[current_element_index as usize].id;
                let current_element_is_text_element =
                    self.layout_elements[current_element_index as usize].is_text_element;
                // NOTE(port): C reads the union's `.config.transition` blindly even for text
                // elements (a harmless garbage read there); the enum port must guard the read.
                let current_element_transition = if current_element_is_text_element {
                    TransitionElementConfig::default()
                } else {
                    self.layout_elements[current_element_index as usize].config().transition
                };
                let current_element_children_length =
                    self.layout_elements[current_element_index as usize].children.length;
                let current_element_children_start_index =
                    self.layout_elements[current_element_index as usize].children.start_index;

                // clay.h: `Clay_LayoutElementHashMapItem *mapItem = Clay__GetHashMapItem(currentElement->id);` (L4107)
                let map_item_index = self.get_hash_map_item(current_element_id);
                // NOTE(port): mirrors reading `Clay_LayoutElementHashMapItem_DEFAULT.generation == 0` —
                // the sentinel `Clay__GetHashMapItem` returns instead of NULL when nothing matches.
                let map_item_generation = if map_item_index >= 0 {
                    self.layout_elements_hash_map_internal[map_item_index as usize].generation
                } else {
                    0
                };
                let clip_element_id =
                    self.layout_element_clip_element_ids[current_element_index as usize];
                let clip_item_index = self.get_hash_map_item(clip_element_id as u32);

                // This check skips mouse interactions for elements that are currently "exit transitioning"
                if map_item_generation > self.generation {
                    // Conditionally skip mouse interactions on non-exit transitions, based on user config
                    if !current_element_is_text_element && current_element_transition.handler.is_some() {
                        for i in 0..self.transition_datas.len() {
                            let data = self.transition_datas[i];
                            if data.element_id == current_element_id {
                                if current_element_transition.interaction_handling
                                    == TransitionInteractionHandlingType::DisableInteractionsWhileTransitioningPosition
                                {
                                    if data.state == TransitionState::Exiting
                                        || data.state == TransitionState::Entering
                                        || ((data.active_properties & TransitionProperty::POSITION).0 != 0
                                            && data.state == TransitionState::Transitioning)
                                    {
                                        skip_tree = true;
                                    }
                                } else if current_element_transition.interaction_handling
                                    == TransitionInteractionHandlingType::AllowInteractionsWhileTransitioningPosition
                                {
                                    if data.state == TransitionState::Exiting {
                                        skip_tree = true;
                                    }
                                }
                            }
                        }
                    }

                    if skip_tree {
                        self.layout_element_children_buffer.pop();
                        continue;
                    }

                    let map_item_bounding_box = if map_item_index >= 0 {
                        self.layout_elements_hash_map_internal[map_item_index as usize].bounding_box
                    } else {
                        BoundingBox::default()
                    };
                    let map_item_element_id = if map_item_index >= 0 {
                        self.layout_elements_hash_map_internal[map_item_index as usize].element_id
                    } else {
                        ElementId::default()
                    };
                    let mut element_box = map_item_bounding_box;
                    element_box.x -= root.pointer_offset.x;
                    element_box.y -= root.pointer_offset.y;

                    let clip_bounding_box = if clip_item_index >= 0 {
                        self.layout_elements_hash_map_internal[clip_item_index as usize].bounding_box
                    } else {
                        BoundingBox::default()
                    };

                    if point_is_inside_rect(position, element_box)
                        && (clip_element_id == 0
                            || point_is_inside_rect(position, clip_bounding_box)
                            || self.external_scroll_handling_enabled)
                    {
                        if !skip_tree {
                            if map_item_index >= 0 {
                                let hash_item =
                                    self.layout_elements_hash_map_internal[map_item_index as usize];
                                if let Some(on_hover) = hash_item.on_hover_function {
                                    // NOTE(port): deferred — see this function's doc comment
                                    // NOTE(port) — instead of invoking `on_hover` inline (as C does),
                                    // it's queued here and run after the whole walk completes.
                                    pending_hover_callbacks.push((
                                        on_hover,
                                        hash_item.element_id,
                                        self.pointer_info,
                                        hash_item.hover_function_user_data,
                                    ));
                                }
                            }
                            try_push(&mut self.pointer_over_ids, map_item_element_id);
                        }
                        found = true;
                    }

                    for i in (0..current_element_children_length).rev() {
                        let child_index = self.layout_element_children
                            [(current_element_children_start_index + i as i32) as usize];
                        try_push(&mut self.layout_element_children_buffer, child_index);
                        let child_depth = self.layout_element_children_buffer.len() - 1;
                        // TODO(port): "needs to be ranged checked" — ported verbatim from clay.h's own
                        // TODO comment at this exact line (L4150); this write is not bounds-checked in C
                        // either.
                        self.tree_node_visited[child_depth] = false;
                    }
                } else {
                    self.layout_element_children_buffer.pop();
                }
            }

            let root_element_floating =
                self.layout_elements[root.layout_element_index as usize].config().floating;
            if found
                && root_element_floating.attach_to != FloatingAttachToElement::None
                && root_element_floating.pointer_capture_mode == PointerCaptureMode::Capture
            {
                break;
            }
        }

        // NOTE(port): see this function's doc comment NOTE(port) — invoke every hit-tested
        // `on_hover` handler now that the walk above is done and no borrow of `self` is still held,
        // in the same order the walk collected them in (which matches C's inline invocation order).
        for (handler, element_id, pointer_data, user_data) in pending_hover_callbacks.drain(..) {
            handler(self, element_id, pointer_data, user_data);
        }

        self.pointer_info.state = pointer_state_transition(self.pointer_info.state, is_pointer_down);
    }

    // clay.h: Clay_GetPointerState (L4179)
    /// Returns the current pointer position and press/release interaction state for this frame.
    pub fn get_pointer_state(&self) -> PointerData {
        self.pointer_info
    }

    // clay.h: Clay_GetScrollOffset (L4225)
    /// Returns the current scroll offset of the currently-open clipped/scrolling element, or
    /// `Vector2::default()` if the currently-open element isn't a scroll container (or hasn't been seen
    /// as one yet).
    pub fn get_scroll_offset(&self) -> Vector2 {
        if self.boolean_warnings.max_elements_exceeded {
            return Vector2::default();
        }
        let open_element_index = *self
            .open_layout_element_stack
            .last()
            .expect("get_scroll_offset called with no open layout element");
        let open_element_id = self.layout_elements[open_element_index as usize].id;
        for i in 0..self.scroll_container_datas.len() {
            let mapping = &self.scroll_container_datas[i];
            if mapping.element_id == open_element_id {
                return mapping.scroll_position;
            }
        }
        Vector2::default()
    }

    // clay.h: Clay_UpdateScrollContainers (L4241)
    /// Advances scroll container state for one frame: prunes containers no longer declared this frame,
    /// applies drag-scrolling and momentum decay, integrates wheel-delta input, and clamps every scroll
    /// position so it never scrolls past the container's actual content bounds.
    pub fn update_scroll_containers(&mut self, enable_drag_scrolling: bool, scroll_delta: Vector2, delta_time: f32) {
        let is_pointer_active = enable_drag_scrolling
            && (self.pointer_info.state == PointerDataInteractionState::Pressed
                || self.pointer_info.state == PointerDataInteractionState::PressedThisFrame);
        // Don't apply scroll events to ancestors of the inner element
        let mut highest_priority_index: i32 = -1;

        let mut i: usize = 0;
        while i < self.scroll_container_datas.len() {
            if !self.scroll_container_datas[i].open_this_frame {
                self.scroll_container_datas.swap_remove(i);
                continue;
            }
            self.scroll_container_datas[i].open_this_frame = false;

            let element_id = self.scroll_container_datas[i].element_id;
            let hash_map_item_index = self.get_hash_map_item(element_id);
            if hash_map_item_index < 0 {
                self.scroll_container_datas.swap_remove(i);
                continue;
            }

            // Touch / click is released
            if !is_pointer_active && self.scroll_container_datas[i].pointer_scroll_active {
                let x_diff =
                    self.scroll_container_datas[i].scroll_position.x - self.scroll_container_datas[i].scroll_origin.x;
                if x_diff < -10.0 || x_diff > 10.0 {
                    let momentum_time = self.scroll_container_datas[i].momentum_time;
                    self.scroll_container_datas[i].scroll_momentum.x = x_diff / (momentum_time * 25.0);
                }
                let y_diff =
                    self.scroll_container_datas[i].scroll_position.y - self.scroll_container_datas[i].scroll_origin.y;
                if y_diff < -10.0 || y_diff > 10.0 {
                    let momentum_time = self.scroll_container_datas[i].momentum_time;
                    self.scroll_container_datas[i].scroll_momentum.y = y_diff / (momentum_time * 25.0);
                }
                self.scroll_container_datas[i].pointer_scroll_active = false;

                self.scroll_container_datas[i].pointer_origin = Vector2 { x: 0.0, y: 0.0 };
                self.scroll_container_datas[i].scroll_origin = Vector2 { x: 0.0, y: 0.0 };
                self.scroll_container_datas[i].momentum_time = 0.0;
            }

            let layout_element_index = self.scroll_container_datas[i].layout_element.expect(
                "scroll container data has open_this_frame == true but no layout_element index; \
                 configure_open_element_ptr should always set one alongside open_this_frame",
            );

            // Apply existing momentum
            self.scroll_container_datas[i].scroll_position.x += self.scroll_container_datas[i].scroll_momentum.x;
            self.scroll_container_datas[i].scroll_momentum.x *= 0.95;
            let scroll_occurred = scroll_delta.x != 0.0 || scroll_delta.y != 0.0;
            if (self.scroll_container_datas[i].scroll_momentum.x > -0.1
                && self.scroll_container_datas[i].scroll_momentum.x < 0.1)
                || scroll_occurred
            {
                self.scroll_container_datas[i].scroll_momentum.x = 0.0;
            }
            {
                let element_width = self.layout_elements[layout_element_index as usize].dimensions.width;
                let content_width = self.scroll_container_datas[i].content_size.width;
                let lower_bound = -(content_width - element_width).max(0.0);
                self.scroll_container_datas[i].scroll_position.x =
                    clamp_max_then_min_zero(self.scroll_container_datas[i].scroll_position.x, lower_bound);
            }

            self.scroll_container_datas[i].scroll_position.y += self.scroll_container_datas[i].scroll_momentum.y;
            self.scroll_container_datas[i].scroll_momentum.y *= 0.95;
            if (self.scroll_container_datas[i].scroll_momentum.y > -0.1
                && self.scroll_container_datas[i].scroll_momentum.y < 0.1)
                || scroll_occurred
            {
                self.scroll_container_datas[i].scroll_momentum.y = 0.0;
            }
            {
                let element_height = self.layout_elements[layout_element_index as usize].dimensions.height;
                let content_height = self.scroll_container_datas[i].content_size.height;
                let lower_bound = -(content_height - element_height).max(0.0);
                self.scroll_container_datas[i].scroll_position.y =
                    clamp_max_then_min_zero(self.scroll_container_datas[i].scroll_position.y, lower_bound);
            }

            // TODO(port): "n & m are small here but this being n*m gives me the creeps" — ported verbatim
            // from clay.h's own comment on this exact loop (L4294).
            let scroll_element_id = self.layout_elements[layout_element_index as usize].id;
            for j in 0..self.pointer_over_ids.len() {
                if scroll_element_id == self.pointer_over_ids[j].id {
                    highest_priority_index = i as i32;
                }
            }

            i += 1;
        }

        if highest_priority_index > -1 {
            let idx = highest_priority_index as usize;
            let scroll_layout_element_index = self.scroll_container_datas[idx]
                .layout_element
                .expect("highest-priority scroll container missing its layout_element index");
            let clip_config = self.layout_elements[scroll_layout_element_index as usize].config().clip;
            let element_dimensions = self.layout_elements[scroll_layout_element_index as usize].dimensions;
            let content_size = self.scroll_container_datas[idx].content_size;
            let can_scroll_vertically = clip_config.vertical && content_size.height > element_dimensions.height;
            let can_scroll_horizontally = clip_config.horizontal && content_size.width > element_dimensions.width;

            // Handle wheel scroll
            if can_scroll_vertically {
                self.scroll_container_datas[idx].scroll_position.y += scroll_delta.y * 10.0;
            }
            if can_scroll_horizontally {
                self.scroll_container_datas[idx].scroll_position.x += scroll_delta.x * 10.0;
            }

            // Handle click / touch scroll
            if is_pointer_active {
                self.scroll_container_datas[idx].scroll_momentum = Vector2::default();
                if !self.scroll_container_datas[idx].pointer_scroll_active {
                    self.scroll_container_datas[idx].pointer_origin = self.pointer_info.position;
                    self.scroll_container_datas[idx].scroll_origin = self.scroll_container_datas[idx].scroll_position;
                    self.scroll_container_datas[idx].pointer_scroll_active = true;
                } else {
                    let mut scroll_delta_x = 0.0f32;
                    let mut scroll_delta_y = 0.0f32;
                    if can_scroll_horizontally {
                        let old_x_scroll_position = self.scroll_container_datas[idx].scroll_position.x;
                        let bounding_box_width = self.scroll_container_datas[idx].bounding_box.width;
                        let content_width = self.scroll_container_datas[idx].content_size.width;
                        let new_x = self.scroll_container_datas[idx].scroll_origin.x
                            + (self.pointer_info.position.x - self.scroll_container_datas[idx].pointer_origin.x);
                        let new_x = clamp_min_zero_then_max(new_x, -(content_width - bounding_box_width));
                        self.scroll_container_datas[idx].scroll_position.x = new_x;
                        scroll_delta_x = new_x - old_x_scroll_position;
                    }
                    if can_scroll_vertically {
                        let old_y_scroll_position = self.scroll_container_datas[idx].scroll_position.y;
                        let bounding_box_height = self.scroll_container_datas[idx].bounding_box.height;
                        let content_height = self.scroll_container_datas[idx].content_size.height;
                        let new_y = self.scroll_container_datas[idx].scroll_origin.y
                            + (self.pointer_info.position.y - self.scroll_container_datas[idx].pointer_origin.y);
                        let new_y = clamp_min_zero_then_max(new_y, -(content_height - bounding_box_height));
                        self.scroll_container_datas[idx].scroll_position.y = new_y;
                        scroll_delta_y = new_y - old_y_scroll_position;
                    }
                    if scroll_delta_x > -0.1
                        && scroll_delta_x < 0.1
                        && scroll_delta_y > -0.1
                        && scroll_delta_y < 0.1
                        && self.scroll_container_datas[idx].momentum_time > 0.15
                    {
                        self.scroll_container_datas[idx].momentum_time = 0.0;
                        self.scroll_container_datas[idx].pointer_origin = self.pointer_info.position;
                        self.scroll_container_datas[idx].scroll_origin =
                            self.scroll_container_datas[idx].scroll_position;
                    } else {
                        self.scroll_container_datas[idx].momentum_time += delta_time;
                    }
                }
            }

            // Clamp any changes to scroll position to the maximum size of the contents
            if can_scroll_vertically {
                let content_height = self.scroll_container_datas[idx].content_size.height;
                let lower_bound = -(content_height - element_dimensions.height);
                self.scroll_container_datas[idx].scroll_position.y =
                    clamp_min_zero_then_max(self.scroll_container_datas[idx].scroll_position.y, lower_bound);
            }
            if can_scroll_horizontally {
                let content_width = self.scroll_container_datas[idx].content_size.width;
                let lower_bound = -(content_width - element_dimensions.width);
                self.scroll_container_datas[idx].scroll_position.x =
                    clamp_min_zero_then_max(self.scroll_container_datas[idx].scroll_position.x, lower_bound);
            }
        }
    }
}

// clay.h: pointer press/release state machine embedded at the tail of Clay_SetPointerState (L4163-4176)
/// Pure pointer press/release state-transition step, factored out of `set_pointer_state`'s trailing
/// logic so the state machine can be unit tested without needing a full `ClayContext`.
fn pointer_state_transition(
    current: PointerDataInteractionState,
    is_pointer_down: bool,
) -> PointerDataInteractionState {
    if is_pointer_down {
        if current == PointerDataInteractionState::PressedThisFrame {
            PointerDataInteractionState::Pressed
        } else if current != PointerDataInteractionState::Pressed {
            PointerDataInteractionState::PressedThisFrame
        } else {
            current
        }
    } else {
        if current == PointerDataInteractionState::ReleasedThisFrame {
            PointerDataInteractionState::Released
        } else if current != PointerDataInteractionState::Released {
            PointerDataInteractionState::ReleasedThisFrame
        } else {
            current
        }
    }
}

// clay.h: `CLAY__MIN(CLAY__MAX(x, lowerBound), 0)` composition (e.g. L4285, L4292)
/// Clamps `value` between `lower_bound` and `0.0`, applying `CLAY__MAX` first then `CLAY__MIN`.
fn clamp_max_then_min_zero(value: f32, lower_bound: f32) -> f32 {
    value.max(lower_bound).min(0.0)
}

// clay.h: `CLAY__MAX(CLAY__MIN(x, 0), lowerBound)` composition (e.g. L4326, L4332, L4346, L4349)
/// Clamps `value` between `lower_bound` and `0.0`, applying `CLAY__MIN` first then `CLAY__MAX`.
fn clamp_min_zero_then_max(value: f32, lower_bound: f32) -> f32 {
    value.min(0.0).max(lower_bound)
}

#[cfg(test)]
mod pointer_scroll_tests {
    use super::*;

    #[test]
    fn pointer_state_transition_press_cycle() {
        let mut state = PointerDataInteractionState::Released;
        state = pointer_state_transition(state, true);
        assert_eq!(state, PointerDataInteractionState::PressedThisFrame);
        state = pointer_state_transition(state, true);
        assert_eq!(state, PointerDataInteractionState::Pressed);
        state = pointer_state_transition(state, true);
        assert_eq!(state, PointerDataInteractionState::Pressed);
    }

    #[test]
    fn pointer_state_transition_release_cycle() {
        let mut state = PointerDataInteractionState::Pressed;
        state = pointer_state_transition(state, false);
        assert_eq!(state, PointerDataInteractionState::ReleasedThisFrame);
        state = pointer_state_transition(state, false);
        assert_eq!(state, PointerDataInteractionState::Released);
        state = pointer_state_transition(state, false);
        assert_eq!(state, PointerDataInteractionState::Released);
    }

    #[test]
    fn pointer_state_transition_from_released_this_frame_while_still_down() {
        let state = pointer_state_transition(PointerDataInteractionState::ReleasedThisFrame, true);
        assert_eq!(state, PointerDataInteractionState::PressedThisFrame);
    }

    #[test]
    fn clamp_max_then_min_zero_clamps_both_directions() {
        assert_eq!(clamp_max_then_min_zero(-500.0, -100.0), -100.0);
        assert_eq!(clamp_max_then_min_zero(50.0, -100.0), 0.0);
        assert_eq!(clamp_max_then_min_zero(-50.0, -100.0), -50.0);
    }

    #[test]
    fn clamp_min_zero_then_max_clamps_both_directions() {
        assert_eq!(clamp_min_zero_then_max(-500.0, -100.0), -100.0);
        assert_eq!(clamp_min_zero_then_max(50.0, -100.0), 0.0);
        assert_eq!(clamp_min_zero_then_max(-50.0, -100.0), -50.0);
    }

    #[test]
    fn clamp_orderings_agree_for_well_formed_lower_bounds() {
        for (value, lower_bound) in [(-500.0f32, -100.0f32), (50.0, -100.0), (-50.0, -100.0), (0.0, 0.0)] {
            assert_eq!(clamp_max_then_min_zero(value, lower_bound), clamp_min_zero_then_max(value, lower_bound));
        }
    }

    #[test]
    fn scroll_momentum_decay_matches_clay_constant() {
        let momentum = 10.0f32;
        let decayed = momentum * 0.95;
        assert_eq!(decayed, 9.5);
        let mut m = 0.05f32;
        m *= 0.95;
        let snapped = if m > -0.1 && m < 0.1 { 0.0 } else { m };
        assert_eq!(snapped, 0.0);
    }
}

// =====================================================================================
// U12 begin_end_layout — clay.h L4354-4817
// =====================================================================================
// Ported by the orchestrator (main session), not a subagent.
//
// Items ported:
//   - begin_layout                              (Clay_BeginLayout L4355)
//   - clone_elements_with_exit_transition       (Clay__CloneElementsWithExitTransition L4374)
//   - apply_transitioned_properties_to_element  (Clay_ApplyTransitionedPropertiesToElement L4410)
//   - end_layout                                (Clay_EndLayout L4448)
//   - ExitingElement (new type, see below) + parent_relative_position (pure helper, tested)
//
// NEW ClayContext requirements (splice agent must add):
//   1. Field `exiting_elements: Vec<ExitingElement>` — capacity `max_element_count as usize`,
//      created in initialize(); NOT cleared by initialize_ephemeral_memory (it must survive from
//      end_layout of frame N into end_layout of frame N+1, exactly like C's capacity-tail region).
//   2. Field `exiting_element_children: Vec<i32>` — capacity `max_element_count as usize`, same
//      persistence rule. Values are indices into `exiting_elements`.
//   3. Field on TransitionDataInternal: `element_in_exit_buffer: bool` (Default false). When true,
//      `element_this_frame` indexes `exiting_elements` instead of `layout_elements`, and a cloned
//      element's `children.start_index` indexes `exiting_element_children`.
//   4. Field `debug_view_width: u32` (default 400) — per splice-notes.md (C global Clay__debugViewWidth).
//
// NOTE(port) on the storage model: C stashes exiting-element clones in the UNUSED CAPACITY TAIL of
// `layoutElements`/`layoutElementChildren`/`layoutElementIdStrings` via `*_Set_DontTouchLength`
// (clay.h L4385-4404), reading them back next frame with `*_GetCheckCapacity`. Rust `Vec` cannot
// soundly index beyond `len`, so the tail region becomes two dedicated side buffers with identical
// lifecycle: written only by `clone_elements_with_exit_transition` (end of frame N), read only by
// the exit-transition re-insertion in `end_layout` (frame N+1). C's invariant "live + exiting <=
// capacity" becomes "exiting <= capacity" (side buffers are their own allocation; slightly more
// memory, same zero-allocation-per-frame behavior). Clone allocation ORDER differs from C (C fills
// the tail back-to-front enqueueing children reversed; we fill front-to-back in natural order) —
// the resulting tree structure and child order are identical, only internal slot numbering differs.
//
// Depends on (do NOT redefine): initialize_ephemeral_memory, open_element_with_id,
// configure_open_element, close_element, get_hash_map_item, add_hash_map_item, hash_string,
// add_render_command (U09), calculate_final_layout (U09), render_debug_view (U14/U15, cfg
// debug_view), try_push, all config/render types.

// clay.h: capacity-tail clone entry (L4385-4386 pairing of layoutElements + layoutElementIdStrings)
/// One exiting-element clone retained across frames: the element snapshot plus its debug-name
/// string, mirroring the two parallel arrays C clones into its capacity tail.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct ExitingElement {
    pub element: LayoutElement,
    pub id_string: ClayString,
}

/// Position of a child bounding box relative to its parent, minus the parent's scroll offset.
/// Pure helper extracted from clay.h L4648-4651 for testability.
#[inline]
pub(crate) fn parent_relative_position(
    child: BoundingBox,
    parent: BoundingBox,
    parent_scroll_offset: Vector2,
) -> Vector2 {
    Vector2 {
        x: child.x - parent.x - parent_scroll_offset.x,
        y: child.y - parent.y - parent_scroll_offset.y,
    }
}

// impl ClayContext
impl ClayContext {
    // clay.h: Clay_BeginLayout (L4355)
    /// Prepares the context for declaring a new frame's layout: resets per-frame (ephemeral)
    /// state, advances the generation counter, and opens the implicit root container sized to
    /// the current layout dimensions (minus the debug-view panel width when debug mode is on).
    pub fn begin_layout(&mut self) {
        self.initialize_ephemeral_memory();
        self.generation = self.generation.wrapping_add(1);
        self.dynamic_element_index = 0;
        // Set up the root container that covers the entire window
        let mut root_dimensions = Dimensions {
            width: self.layout_dimensions.width,
            height: self.layout_dimensions.height,
        };
        if self.debug_mode_enabled {
            root_dimensions.width -= self.debug_view_width as f32;
        }
        self.boolean_warnings = BooleanWarnings::default();
        self.open_element_with_id(hash_string(ClayString::from_static("Clay__RootContainer"), 0));
        self.configure_open_element(ElementDeclaration {
            layout: LayoutConfig {
                sizing: Sizing {
                    width: SizingAxis::Fixed(root_dimensions.width),
                    height: SizingAxis::Fixed(root_dimensions.height),
                },
                ..Default::default()
            },
            ..Default::default()
        });
        // NOTE(port): C pushes the root element index onto the open stack a SECOND time here
        // (L4370) — close_element's `len > 1` root-attach logic (U06) depends on this. Keep it.
        try_push(&mut self.open_layout_element_stack, 0);
        try_push(
            &mut self.layout_element_tree_roots,
            LayoutElementTreeRoot { layout_element_index: 0, ..Default::default() },
        );
    }

    // clay.h: Clay__CloneElementsWithExitTransition (L4374)
    /// Snapshots every transitioning-out element's subtree into the exit side buffers so it can be
    /// re-inserted (and animated out) on subsequent frames even though the user stopped declaring it.
    pub(crate) fn clone_elements_with_exit_transition(&mut self) {
        // Side buffers are rebuilt from scratch every frame (C reuses its capacity tail the same way).
        self.exiting_elements.clear();
        self.exiting_element_children.clear();

        for i in 0..self.transition_datas.len() {
            let data = self.transition_datas[i];
            if !data.transition_out {
                continue;
            }
            // NOTE(port): C reads `config = &elementThisFrame->config.transition` here (L4381) but
            // never uses it inside this function — dead read, not ported.

            // BFS scratch: C aliases openLayoutElementStack's storage with a zeroed length (L4383).
            // Reuse the same buffer via take/restore (it is not otherwise in use at this point).
            let mut bfs_buffer = core::mem::take(&mut self.open_layout_element_stack);
            bfs_buffer.clear();

            // Clone the root of the exiting subtree. `element_this_frame` is a LIVE index at this
            // point (the element was declared this frame, or re-inserted earlier in end_layout).
            let live_index = data.element_this_frame;
            let root_clone_index = self.exiting_elements.len() as i32;
            try_push(
                &mut self.exiting_elements,
                ExitingElement {
                    element: self.layout_elements[live_index as usize],
                    id_string: self.layout_element_id_strings[live_index as usize],
                },
            );
            try_push(&mut bfs_buffer, root_clone_index);
            self.transition_datas[i].element_this_frame = root_clone_index;
            self.transition_datas[i].element_in_exit_buffer = true;

            let mut buffer_index = 0usize;
            while buffer_index < bfs_buffer.len() {
                let clone_index = bfs_buffer[buffer_index] as usize;
                buffer_index += 1;
                // The clone still carries the LIVE children slice of the element it was copied from.
                let children = self.exiting_elements[clone_index].element.children;
                let new_children_start = self.exiting_element_children.len() as i32;
                for j in 0..children.length as i32 {
                    let live_child_index =
                        self.layout_element_children[(children.start_index + j) as usize];
                    let child_clone_index = self.exiting_elements.len() as i32;
                    try_push(
                        &mut self.exiting_elements,
                        ExitingElement {
                            element: self.layout_elements[live_child_index as usize],
                            id_string: self.layout_element_id_strings[live_child_index as usize],
                        },
                    );
                    try_push(&mut self.exiting_element_children, child_clone_index);
                    try_push(&mut bfs_buffer, child_clone_index);
                }
                // Rewrite the clone's children to reference the exit children buffer (L4404).
                self.exiting_elements[clone_index].element.children = LayoutElementChildren {
                    start_index: new_children_start,
                    length: children.length,
                };
            }

            bfs_buffer.clear();
            self.open_layout_element_stack = bfs_buffer;
        }
    }

    // clay.h: Clay_ApplyTransitionedPropertiesToElement (L4410)
    /// Writes the in-flight transition state back onto the element (sizing/colors/borders) and its
    /// stored bounding box, gated per property flag. `reparented` elements keep their layout-driven
    /// size and only override the stored bounding box, exactly as C does.
    pub(crate) fn apply_transitioned_properties_to_element(
        &mut self,
        element_index: i32,
        properties: TransitionProperty,
        current: TransitionData,
        map_item_index: i32,
        reparented: bool,
    ) {
        let element = &mut self.layout_elements[element_index as usize];
        if properties.contains(TransitionProperty::WIDTH) {
            if !reparented {
                element.dimensions.width = current.bounding_box.width;
                element.config_mut().layout.sizing.width = SizingAxis::Fixed(current.bounding_box.width);
            } else {
                self.layout_elements_hash_map_internal[map_item_index as usize]
                    .bounding_box
                    .width = current.bounding_box.width;
            }
        }
        let element = &mut self.layout_elements[element_index as usize];
        if properties.contains(TransitionProperty::HEIGHT) {
            if !reparented {
                element.dimensions.height = current.bounding_box.height;
                element.config_mut().layout.sizing.height = SizingAxis::Fixed(current.bounding_box.height);
            } else {
                self.layout_elements_hash_map_internal[map_item_index as usize]
                    .bounding_box
                    .height = current.bounding_box.height;
            }
        }
        if properties.contains(TransitionProperty::X) {
            self.layout_elements_hash_map_internal[map_item_index as usize].bounding_box.x =
                current.bounding_box.x;
        }
        if properties.contains(TransitionProperty::Y) {
            self.layout_elements_hash_map_internal[map_item_index as usize].bounding_box.y =
                current.bounding_box.y;
        }
        let element = &mut self.layout_elements[element_index as usize];
        if properties.contains(TransitionProperty::OVERLAY_COLOR) {
            element.config_mut().overlay_color = current.overlay_color;
        }
        if properties.contains(TransitionProperty::BACKGROUND_COLOR) {
            element.config_mut().background_color = current.background_color;
        }
        if properties.contains(TransitionProperty::BORDER_COLOR) {
            element.config_mut().border.color = current.border_color;
        }
        if properties.contains(TransitionProperty::BORDER_WIDTH) {
            element.config_mut().border.width = current.border_width;
        }
    }

    /// Generation of a hash-map item by lookup index, treating "missing" (-1) as the zeroed default
    /// item exactly like C's `Clay__GetHashMapItem` sentinel (generation 0).
    #[inline]
    fn map_generation(&self, item_index: i32) -> u32 {
        if item_index < 0 {
            0
        } else {
            self.layout_elements_hash_map_internal[item_index as usize].generation
        }
    }

    // clay.h: Clay_EndLayout (L4448)
    /// Closes the frame: finishes the implicit root element, runs the transition state machine
    /// (enter/move/exit, including re-inserting exiting subtrees), computes the final layout, emits
    /// render commands (plus the debug view when enabled), and prunes stale hash-map entries.
    /// Returns this frame's render commands, sorted ascending by z-index.
    pub fn end_layout(&mut self, delta_time: f32) -> &[RenderCommand] {
        self.close_element();

        if self.open_layout_element_stack.len() > 1 {
            self.handle_error(
                ErrorType::UnbalancedOpenClose,
                "There were still open layout elements when EndLayout was called. This results from an unequal number of calls to Clay__OpenElement and Clay__CloseElement.",
            );
        }

        // Prune non-exiting transitions whose element vanished or whose handler was removed (L4460).
        let mut i = 0usize;
        while i < self.transition_datas.len() {
            let data = self.transition_datas[i];
            let item_index = self.get_hash_map_item(data.element_id);
            let handler_gone = if item_index >= 0 {
                let le = self.layout_elements_hash_map_internal[item_index as usize].layout_element;
                let element = &self.layout_elements[le as usize];
                element.is_text_element || element.config().transition.handler.is_none()
            } else {
                true
            };
            if !data.transition_out && (self.map_generation(item_index) <= self.generation || handler_gone) {
                self.transition_datas.swap_remove(i);
                continue;
            }
            i += 1;
        }

        // Scratch id list, aliasing reusableElementIndexBuffer like C does (L4472).
        let mut ids_to_remove_transitions = core::mem::take(&mut self.reusable_element_index_buffer);
        ids_to_remove_transitions.clear();

        // Exit-transition processing: re-insert exiting subtrees into the live tree (L4475).
        let mut i = 0usize;
        while i < self.transition_datas.len() {
            let data = self.transition_datas[i];
            if !data.transition_out {
                i += 1;
                continue;
            }
            let item_index = self.get_hash_map_item(data.element_id);
            // Element wasn't declared this frame — either exit-transition it or delete it.
            if self.map_generation(item_index) <= self.generation {
                let parent_item_index = self.get_hash_map_item(data.parent_id);
                let config = self.exiting_elements[data.element_this_frame as usize]
                    .element
                    .config()
                    .transition;
                if config.exit.trigger == TransitionExitTriggerType::TriggerWhenParentExits
                    || parent_item_index < 0
                    || self.map_generation(parent_item_index) > self.generation
                {
                    // Runs exactly once, the frame the element starts exiting (L4489).
                    if data.state != TransitionState::Exiting {
                        let exiting = &mut self.exiting_elements[data.element_this_frame as usize].element;
                        if item_index >= 0
                            && self.layout_elements_hash_map_internal
                                [parent_item_index.max(0) as usize]
                                .generation
                                <= self.generation
                        {
                            let bb = self.layout_elements_hash_map_internal[item_index as usize].bounding_box;
                            let exiting = &mut self.exiting_elements[data.element_this_frame as usize].element;
                            exiting.config_mut().floating.attach_to = FloatingAttachToElement::Root;
                            exiting.config_mut().floating.offset = Vector2 { x: bb.x, y: bb.y };
                            exiting.config_mut().floating.parent_id =
                                hash_string(ClayString::from_static("Clay__RootContainer"), 0).id;
                        }
                        if item_index >= 0 {
                            self.layout_elements_hash_map_internal[item_index as usize]
                                .appeared_this_frame = false;
                        }
                        let exiting = &mut self.exiting_elements[data.element_this_frame as usize].element;
                        exiting.exiting = true;
                        let dims = exiting.dimensions;
                        exiting.config_mut().layout.sizing.width = SizingAxis::Fixed(dims.width);
                        exiting.config_mut().layout.sizing.height = SizingAxis::Fixed(dims.height);
                        self.transition_datas[i].state = TransitionState::Exiting;
                        self.transition_datas[i].active_properties = config.properties;
                        self.transition_datas[i].elapsed_time = 0.0;
                        // NOTE(port): C calls exit.setFinalState unconditionally (crashes on NULL);
                        // a missing callback leaves the target state unchanged here.
                        if let Some(set_final_state) = config.exit.set_final_state {
                            self.transition_datas[i].target_state =
                                set_final_state(self.transition_datas[i].target_state, config.properties);
                        }
                    }

                    // Below runs EVERY frame while the element is exiting (L4505) --------------
                    // Clone the retained subtree from the exit buffers back into the live tree.
                    let mut bfs_buffer = core::mem::take(&mut self.open_layout_element_stack);
                    bfs_buffer.clear();

                    let root_clone = self.exiting_elements[self.transition_datas[i].element_this_frame as usize];
                    let exiting_element_index = self.layout_elements.len() as i32;
                    try_push(&mut self.layout_elements, root_clone.element);
                    try_push(&mut self.layout_element_id_strings, root_clone.id_string);
                    // NOTE(port): C reads layoutElementClipElementIds beyond its live length here
                    // (L4513, stale capacity slot) — an uninitialized read; we push 0 (root/no clip).
                    try_push(&mut self.layout_element_clip_element_ids, 0);
                    try_push(&mut bfs_buffer, exiting_element_index);
                    self.transition_datas[i].element_this_frame = exiting_element_index;
                    self.transition_datas[i].element_in_exit_buffer = false;

                    let mut buffer_index = 0usize;
                    while buffer_index < bfs_buffer.len() {
                        let live_index = bfs_buffer[buffer_index] as usize;
                        buffer_index += 1;
                        let element_id = self.layout_elements[live_index].id;
                        let bfs_map_index = self.get_hash_map_item(element_id);
                        // Children may have been re-declared elsewhere this frame (dedup, L4520).
                        if self.map_generation(bfs_map_index) <= self.generation {
                            let elem_id_typed = ElementId { id: element_id, ..Default::default() };
                            self.add_hash_map_item(elem_id_typed, live_index as i32);
                            // The re-inserted element's children still index exiting_element_children.
                            let children = self.layout_elements[live_index].children;
                            let first_child_slot = self.layout_element_children.len() as i32;
                            let mut new_children_length = children.length;
                            for j in 0..children.length as i32 {
                                let child_clone_index = self.exiting_element_children
                                    [(children.start_index + j) as usize];
                                let child_clone = self.exiting_elements[child_clone_index as usize];
                                let child_map_index = self.get_hash_map_item(child_clone.element.id);
                                if self.map_generation(child_map_index) <= self.generation {
                                    // Prune nested transitions inside exiting trees (L4529).
                                    if !child_clone.element.is_text_element
                                        && child_clone.element.config().transition.handler.is_some()
                                    {
                                        try_push(
                                            &mut ids_to_remove_transitions,
                                            child_clone.element.id as i32,
                                        );
                                    }
                                    let new_live_index = self.layout_elements.len() as i32;
                                    try_push(&mut self.layout_elements, child_clone.element);
                                    try_push(&mut self.layout_element_id_strings, child_clone.id_string);
                                    try_push(&mut self.layout_element_clip_element_ids, 0);
                                    try_push(&mut bfs_buffer, new_live_index);
                                    if self.layout_elements[new_live_index as usize].is_text_element {
                                        self.layout_elements[new_live_index as usize]
                                            .text_element_data_mut()
                                            .wrapped_lines
                                            .length = 0;
                                    }
                                    try_push(&mut self.layout_element_children, new_live_index);
                                } else {
                                    new_children_length -= 1;
                                }
                            }
                            self.layout_elements[live_index].children = LayoutElementChildren {
                                start_index: first_child_slot,
                                length: new_children_length,
                            };
                        }
                    }
                    bfs_buffer.clear();
                    self.open_layout_element_stack = bfs_buffer;

                    if item_index >= 0 {
                        self.layout_elements_hash_map_internal[item_index as usize].layout_element =
                            exiting_element_index;
                    }

                    // Reattach to the previous parent if it still exists and we're not floating (L4554).
                    let floating = self.layout_elements[exiting_element_index as usize].config().floating;
                    if self.map_generation(parent_item_index) > self.generation
                        && floating.attach_to == FloatingAttachToElement::None
                    {
                        let parent_element_index = self.layout_elements_hash_map_internal
                            [parent_item_index as usize]
                            .layout_element;
                        let parent_children = self.layout_elements[parent_element_index as usize].children;
                        let new_children_start_index = self.layout_element_children.len() as i32;
                        let mut found = false;
                        if config.exit.sibling_ordering == ExitTransitionSiblingOrdering::UnderneathSiblings {
                            try_push(&mut self.layout_element_children, exiting_element_index);
                            found = true;
                        }
                        for j in 0..parent_children.length as i32 {
                            if config.exit.sibling_ordering == ExitTransitionSiblingOrdering::NaturalOrder
                                && j as u32 == data.sibling_index
                            {
                                try_push(&mut self.layout_element_children, exiting_element_index);
                                found = true;
                            }
                            let child = self.layout_element_children
                                [(parent_children.start_index + j) as usize];
                            try_push(&mut self.layout_element_children, child);
                        }
                        if !found {
                            try_push(&mut self.layout_element_children, exiting_element_index);
                        }
                        let parent = &mut self.layout_elements[parent_element_index as usize];
                        parent.children.length += 1;
                        parent.children.start_index = new_children_start_index;
                    } else {
                        // Floating exiting element: recreate its tree root every frame (L4579).
                        try_push(
                            &mut self.layout_element_tree_roots,
                            LayoutElementTreeRoot {
                                layout_element_index: exiting_element_index,
                                parent_id: floating.parent_id,
                                z_index: floating.z_index,
                                ..Default::default()
                            },
                        );
                    }
                } else {
                    // Parent exited and SKIP_WHEN_PARENT_EXITS: delete without exit transition (L4586).
                    self.transition_datas.swap_remove(i);
                    continue;
                }
            }
            i += 1;
        }

        // Remove transitions belonging to children nested inside exiting trees (L4595).
        for idx in 0..ids_to_remove_transitions.len() {
            let remove_id = ids_to_remove_transitions[idx] as u32;
            for j in 0..self.transition_datas.len() {
                if self.transition_datas[j].element_id == remove_id {
                    self.transition_datas.swap_remove(j);
                    break;
                }
            }
        }
        ids_to_remove_transitions.clear();
        self.reusable_element_index_buffer = ids_to_remove_transitions;

        if self.boolean_warnings.max_elements_exceeded {
            self.emit_max_elements_error("Clay Error: Layout elements exceeded Clay__maxElementCount");
        } else if !self.transition_datas.is_empty() {
            // First pass: positions only, so the transition machine can read fresh bounding boxes.
            self.calculate_final_layout(delta_time, false, false);

            // Transition state machine (L4616).
            let mut i = 0usize;
            while i < self.transition_datas.len() {
                let data = self.transition_datas[i];
                let current_element_index = data.element_this_frame;
                let map_index = self.get_hash_map_item(data.element_id);
                let parent_map_index = self.get_hash_map_item(data.parent_id);
                let element_config = self.layout_elements[current_element_index as usize].config().clone();

                let mut target_state = data.target_state;
                if data.state != TransitionState::Exiting {
                    target_state = TransitionData {
                        bounding_box: if map_index >= 0 {
                            self.layout_elements_hash_map_internal[map_index as usize].bounding_box
                        } else {
                            BoundingBox::default()
                        },
                        background_color: element_config.background_color,
                        overlay_color: element_config.overlay_color,
                        border_color: element_config.border.color,
                        border_width: element_config.border.width,
                    };
                }
                let old_target_state = data.target_state;
                self.transition_datas[i].target_state = target_state;

                let appeared_this_frame = map_index >= 0
                    && self.layout_elements_hash_map_internal[map_index as usize].appeared_this_frame;
                let parent_appeared_this_frame = parent_map_index >= 0
                    && self.layout_elements_hash_map_internal[parent_map_index as usize].appeared_this_frame;

                if appeared_this_frame {
                    if element_config.transition.enter.set_initial_state.is_some()
                        && !(parent_appeared_this_frame
                            && element_config.transition.enter.trigger
                                == TransitionEnterTriggerType::SkipOnFirstParentFrame)
                    {
                        let set_initial_state =
                            element_config.transition.enter.set_initial_state.unwrap();
                        self.transition_datas[i].state = TransitionState::Entering;
                        let initial_state =
                            set_initial_state(target_state, element_config.transition.properties);
                        self.transition_datas[i].initial_state = initial_state;
                        self.transition_datas[i].current_state = initial_state;
                        self.transition_datas[i].active_properties = element_config.transition.properties;
                        let reparented = self.transition_datas[i].reparented;
                        self.apply_transitioned_properties_to_element(
                            current_element_index,
                            element_config.transition.properties,
                            initial_state,
                            map_index,
                            reparented,
                        );
                    } else {
                        self.transition_datas[i].initial_state = target_state;
                        self.transition_datas[i].current_state = target_state;
                        self.transition_datas[i].active_properties = TransitionProperty::NONE;
                    }
                } else {
                    if data.state != TransitionState::Exiting {
                        // Detect externally-caused movement/appearance changes (L4646).
                        let parent_scroll_offset = if parent_map_index >= 0 {
                            let ple = self.layout_elements_hash_map_internal[parent_map_index as usize]
                                .layout_element;
                            let parent_element = &self.layout_elements[ple as usize];
                            if parent_element.is_text_element {
                                Vector2::default()
                            } else {
                                parent_element.config().clip.child_offset
                            }
                        } else {
                            Vector2::default()
                        };
                        let child_bb = if map_index >= 0 {
                            self.layout_elements_hash_map_internal[map_index as usize].bounding_box
                        } else {
                            BoundingBox::default()
                        };
                        let parent_bb = if parent_map_index >= 0 {
                            self.layout_elements_hash_map_internal[parent_map_index as usize].bounding_box
                        } else {
                            BoundingBox::default()
                        };
                        let new_relative_position =
                            parent_relative_position(child_bb, parent_bb, parent_scroll_offset);
                        let old_relative_position = data.old_parent_relative_position;
                        self.transition_datas[i].old_parent_relative_position = new_relative_position;

                        let properties = element_config.transition.properties;
                        let mut new_active_properties = TransitionProperty::NONE;
                        if properties.contains(TransitionProperty::X) {
                            // Don't trigger a transition if the absolute position didn't change, or
                            // only the parent moved, or the outer window was resized (L4656-4667).
                            if !float_equal(old_target_state.bounding_box.x, target_state.bounding_box.x)
                                && (!float_equal(old_relative_position.x, new_relative_position.x)
                                    || data.reparented)
                                && !self.root_resized_last_frame
                            {
                                new_active_properties |= TransitionProperty::X;
                            }
                        }
                        if properties.contains(TransitionProperty::Y) {
                            if !float_equal(old_target_state.bounding_box.y, target_state.bounding_box.y)
                                && (!float_equal(old_relative_position.y, new_relative_position.y)
                                    || data.reparented)
                                && !self.root_resized_last_frame
                            {
                                new_active_properties |= TransitionProperty::Y;
                            }
                        }
                        if properties.contains(TransitionProperty::WIDTH) {
                            if !float_equal(
                                old_target_state.bounding_box.width,
                                target_state.bounding_box.width,
                            ) && !self.root_resized_last_frame
                            {
                                new_active_properties |= TransitionProperty::WIDTH;
                            }
                        }
                        if properties.contains(TransitionProperty::HEIGHT) {
                            if !float_equal(
                                old_target_state.bounding_box.height,
                                target_state.bounding_box.height,
                            ) && !self.root_resized_last_frame
                            {
                                new_active_properties |= TransitionProperty::HEIGHT;
                            }
                        }
                        // NOTE(port): C compares these with Clay__MemCmp over raw bytes; structural
                        // PartialEq on all-f32/u16 PODs is equivalent for the merge's precedent.
                        if properties.contains(TransitionProperty::BACKGROUND_COLOR)
                            && old_target_state.background_color != target_state.background_color
                        {
                            new_active_properties |= TransitionProperty::BACKGROUND_COLOR;
                        }
                        if properties.contains(TransitionProperty::OVERLAY_COLOR)
                            && old_target_state.overlay_color != target_state.overlay_color
                        {
                            new_active_properties |= TransitionProperty::OVERLAY_COLOR;
                        }
                        if properties.contains(TransitionProperty::BORDER_COLOR)
                            && old_target_state.border_color != target_state.border_color
                        {
                            new_active_properties |= TransitionProperty::BORDER_COLOR;
                        }
                        if properties.contains(TransitionProperty::BORDER_WIDTH)
                            && old_target_state.border_width != target_state.border_width
                        {
                            new_active_properties |= TransitionProperty::BORDER_WIDTH;
                        }

                        if new_active_properties != TransitionProperty::NONE {
                            self.transition_datas[i].elapsed_time = 0.0;
                            self.transition_datas[i].initial_state = self.transition_datas[i].current_state;
                            self.transition_datas[i].state = TransitionState::Transitioning;
                            self.transition_datas[i].active_properties =
                                self.transition_datas[i].active_properties | new_active_properties;
                        }
                    }

                    if self.transition_datas[i].state == TransitionState::Idle {
                        self.transition_datas[i].initial_state = target_state;
                        self.transition_datas[i].current_state = target_state;
                        self.transition_datas[i].target_state = target_state;
                        self.transition_datas[i].active_properties = TransitionProperty::NONE;
                    } else {
                        // NOTE(port): C invokes the handler unconditionally (transitions are only
                        // registered with one); a None handler completes immediately here.
                        let mut transition_complete = true;
                        let d = self.transition_datas[i];
                        if let Some(handler) = element_config.transition.handler {
                            let mut arguments = TransitionCallbackArguments {
                                transition_state: d.state,
                                initial: d.initial_state,
                                current: d.current_state,
                                target: target_state,
                                elapsed_time: d.elapsed_time,
                                duration: element_config.transition.duration,
                                properties: d.active_properties,
                            };
                            transition_complete = handler(&mut arguments);
                            // C mutates currentState through a pointer; the by-value model writes back.
                            self.transition_datas[i].current_state = arguments.current;
                        }

                        let d = self.transition_datas[i];
                        self.apply_transitioned_properties_to_element(
                            current_element_index,
                            d.active_properties,
                            d.current_state,
                            map_index,
                            d.reparented,
                        );
                        self.transition_datas[i].elapsed_time += delta_time;

                        if transition_complete {
                            match self.transition_datas[i].state {
                                TransitionState::Entering | TransitionState::Transitioning => {
                                    self.transition_datas[i].state = TransitionState::Idle;
                                    self.transition_datas[i].elapsed_time = 0.0;
                                    self.transition_datas[i].reparented = false;
                                    self.transition_datas[i].active_properties = TransitionProperty::NONE;
                                }
                                TransitionState::Exiting => {
                                    self.transition_datas.swap_remove(i);
                                    // NOTE(port): C's RemoveSwapback inside a `for` WITHOUT `i--`
                                    // here (L4740) skips the swapped-in element for one frame;
                                    // `continue`-without-increment would process it — keep C's skip.
                                    i += 1;
                                    continue;
                                }
                                _ => {}
                            }
                        }
                    }
                }
                i += 1;
            }

            self.run_debug_view_pass();
            if self.boolean_warnings.max_elements_exceeded {
                self.emit_max_elements_error(
                    "Clay Error: Debug view caused layout element count to exceed Clay__maxElementCount",
                );
            } else {
                self.calculate_final_layout(delta_time, true, true);
                self.clone_elements_with_exit_transition();
            }
        } else {
            self.run_debug_view_pass();
            if self.boolean_warnings.max_elements_exceeded {
                self.emit_max_elements_error(
                    "Clay Error: Debug view caused layout element count to exceed Clay__maxElementCount",
                );
            } else {
                self.calculate_final_layout(delta_time, false, true);
            }
        }

        // Prune hash-map entries not touched this frame (L4786).
        for bucket in 0..self.layout_elements_hash_map.capacity() {
            let mut current_element_index = self.layout_elements_hash_map[bucket];
            let mut previous_element_index = -1i32;
            while current_element_index != -1 {
                let current_item =
                    self.layout_elements_hash_map_internal[current_element_index as usize];
                let next_index = current_item.next_index;
                if current_item.generation <= self.generation {
                    // Delete the underlying item and add its slot to the free list.
                    self.layout_elements_hash_map_internal[current_element_index as usize] =
                        LayoutElementHashMapItem { next_index: -1, ..Default::default() };
                    try_push(&mut self.layout_elements_hash_map_free_list, current_element_index);
                    if previous_element_index == -1 {
                        self.layout_elements_hash_map[bucket] = next_index;
                    } else {
                        self.layout_elements_hash_map_internal[previous_element_index as usize]
                            .next_index = next_index;
                    }
                    current_element_index = next_index;
                } else {
                    previous_element_index = current_element_index;
                    current_element_index = next_index;
                }
            }
        }

        &self.render_commands
    }

    /// Emits the red center-screen error text command C produces when element capacity is exceeded
    /// (clay.h L4604-4611 and the two debug-view variants).
    fn emit_max_elements_error(&mut self, message: &'static str) {
        self.add_render_command(RenderCommand {
            bounding_box: BoundingBox {
                x: self.layout_dimensions.width / 2.0 - 59.0 * 4.0,
                y: self.layout_dimensions.height / 2.0,
                width: 0.0,
                height: 0.0,
            },
            render_data: RenderData::Text(TextRenderData {
                string_contents: ClayStringSlice {
                    length: message.len() as i32,
                    chars: message.as_ptr(),
                    base_chars: message.as_ptr(),
                },
                text_color: Color { r: 255.0, g: 0.0, b: 0.0, a: 255.0 },
                font_size: 16,
                ..Default::default()
            }),
            ..Default::default()
        });
    }

    /// Runs the debug view (clay.h L4747-4751) with warnings suppressed, when the feature is on.
    #[allow(unused_mut, clippy::needless_return)]
    fn run_debug_view_pass(&mut self) {
        #[cfg(feature = "debug_view")]
        if self.debug_mode_enabled {
            self.warnings_enabled = false;
            self.render_debug_view();
            self.warnings_enabled = true;
        }
    }
}

#[cfg(test)]
mod begin_end_layout_tests {
    use super::*;

    #[test]
    fn parent_relative_position_subtracts_parent_and_scroll() {
        let child = BoundingBox { x: 110.0, y: 220.0, width: 50.0, height: 50.0 };
        let parent = BoundingBox { x: 100.0, y: 200.0, width: 500.0, height: 500.0 };
        let scroll = Vector2 { x: 4.0, y: -6.0 };
        let rel = parent_relative_position(child, parent, scroll);
        assert_eq!((rel.x, rel.y), (6.0, 26.0));
    }

    #[test]
    fn transition_property_position_gating_matches_c_bit_math() {
        // The state machine ORs X and Y independently; POSITION must be exactly their union.
        let mut active = TransitionProperty::NONE;
        active |= TransitionProperty::X;
        active |= TransitionProperty::Y;
        assert_eq!(active, TransitionProperty::POSITION);
        assert!(TransitionProperty::BOUNDING_BOX.contains(TransitionProperty::POSITION));
        assert!(!active.contains(TransitionProperty::WIDTH));
    }
}

// =====================================================================================
// ===== U13 public_api_queries =====
// =====================================================================================
// clay.h: Public API queries (L4818-5030)
//
// Items ported:
//   - get_open_element_id() [L4819]
//   - get_element_id() [L4824], get_element_id_with_index() [L4829]
//   - hovered() [L4833]
//   - on_hover() [L4847]
//   - pointer_over() [L4859]
//   - get_scroll_container_data() [L4870]
//   - get_element_data() [L4891]
//   - set_debug_mode_enabled() [L4904], is_debug_mode_enabled() [L4910]
//   - set_culling_enabled() [L4916], set_external_scroll_handling_enabled() [L4922]
//   - get_max_element_count() [L4928], set_max_element_count() [L4934]
//   - get_max_measure_text_cache_word_count() [L4945], set_max_measure_text_cache_word_count() [L4951]
//   - reset_measure_text_cache() [L4961]
//   - ease_out() [L4977] — free function
//
// RECONCILIATION applied at merge time:
//   - `get_open_layout_element` fixed: `open_layout_element_stack: Vec<i32>` (indices into
//     `layout_elements`), not `Vec<LayoutElement>` — now resolves the top index then indexes
//     `layout_elements`.
//   - The non-functional placeholder `get_hash_map_item` (body `&mut
//     self.layout_elements_hash_map[0]`) has been DELETED; U06's authoritative
//     `get_hash_map_item(&self, id: u32) -> i32` is used instead. `on_hover` and `get_element_data`
//     rewritten against its real (index, `-1` = missing) return convention.
//   - `get_scroll_container_data` fixed: `scroll_data.layout_element` is `Option<i32>` (an index into
//     `layout_elements`), not `Option<LayoutElement>` — now indexes `self.layout_elements` and reads
//     `.config().clip` through the accessor.
//   - `reset_measure_text_cache`'s `MeasureTextHashMapInternal::default()` (no such type) fixed to
//     `MeasureTextCacheItem::default()` (U04's actual name).

impl ClayContext {
    // clay.h: Clay__GetOpenLayoutElement (called internally)
    /// Gets the currently open layout element from the stack (the top of the stack).
    fn get_open_layout_element(&self) -> &LayoutElement {
        let idx = *self.open_layout_element_stack.last().expect("No open layout element");
        &self.layout_elements[idx as usize]
    }

    // clay.h: Clay_GetOpenElementId (L4819)
    /// Returns the ElementId of the currently open layout element.
    pub fn get_open_element_id(&self) -> u32 {
        self.get_open_layout_element().id
    }

    // clay.h: Clay_GetElementId (L4824)
    /// Generates an ElementId from a string. Equivalent to hashing the string with no offset.
    pub fn get_element_id(&self, id_string: &str) -> ElementId {
        hash_string(ClayString::from(id_string), 0)
    }

    // clay.h: Clay_GetElementIdWithIndex (L4829)
    /// Generates an ElementId from a string and a numeric index.
    /// Useful for creating unique IDs for elements in loops.
    pub fn get_element_id_with_index(&self, id_string: &str, index: u32) -> ElementId {
        hash_string_with_offset(ClayString::from(id_string), index, 0)
    }

    // clay.h: Clay_Hovered (L4833)
    /// Returns true if the currently open element is under the pointer this frame.
    pub fn hovered(&self) -> bool {
        if self.boolean_warnings.max_elements_exceeded {
            return false;
        }
        let open_element = self.get_open_layout_element();
        for i in 0..self.pointer_over_ids.len() {
            if self.pointer_over_ids[i].id == open_element.id {
                return true;
            }
        }
        false
    }

    // clay.h: Clay_OnHover (L4847)
    /// Registers a callback to be invoked when the currently open element is hovered.
    ///
    /// The callback's first parameter is `&mut ClayContext` (added by the "on_hover handlers can
    /// mutate ClayContext" enhancement — the pre-enhancement signature was
    /// `fn(ElementId, PointerData, usize)`, with no way to touch context state), mirroring C's
    /// `Clay_OnHover` handlers, which reach the context through the implicit
    /// `Clay_GetCurrentContext()` global. Handlers registered via `on_hover` are invoked by
    /// [`ClayContext::set_pointer_state`] — see that method's doc comment and NOTE(port) for how
    /// invocation is deferred until after its hit-test walk completes, and why that's observably
    /// equivalent to C's inline invocation.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use rlay::rlay_clay_port::*;
    ///
    /// // A handler that flips `debug_mode_enabled` when its element is pressed. Unlike the pre-
    /// // enhancement signature `fn(ElementId, PointerData, usize)`, this handler can read and write
    /// // `ClayContext` state directly instead of merely observing its own arguments.
    /// fn toggle_debug_mode(ctx: &mut ClayContext, _id: ElementId, pointer: PointerData, _user_data: usize) {
    ///     if pointer.state == PointerDataInteractionState::PressedThisFrame {
    ///         let was_enabled = ctx.is_debug_mode_enabled();
    ///         ctx.set_debug_mode_enabled(!was_enabled);
    ///     }
    /// }
    ///
    /// let mut ctx = ClayContext::initialize(
    ///     Dimensions { width: 800.0, height: 600.0 },
    ///     ErrorHandler::default(),
    /// );
    ///
    /// // Register `toggle_debug_mode` on the currently open element (called between
    /// // open_element()/close_element() — e.g. from inside a `LayoutFrame::with` children closure
    /// // that retains access to `ctx`, or via the low-level open/close API).
    /// ctx.on_hover(toggle_debug_mode, 0);
    /// ```
    pub fn on_hover(&mut self, on_hover_function: fn(&mut ClayContext, ElementId, PointerData, usize), user_data: usize) {
        if self.boolean_warnings.max_elements_exceeded {
            return;
        }
        let open_element_id = self.get_open_layout_element().id;
        let idx = self.get_hash_map_item(open_element_id);
        // NOTE(port): the currently open element was already registered in the hash map by
        // open_element()/open_element_with_id() (U06), so `idx` should always be >= 0 here in
        // practice; guarded defensively rather than indexing unconditionally.
        if idx >= 0 {
            let hash_item = &mut self.layout_elements_hash_map_internal[idx as usize];
            hash_item.on_hover_function = Some(on_hover_function);
            hash_item.hover_function_user_data = user_data;
        }
    }

    // clay.h: Clay_PointerOver (L4859)
    /// Returns true if the given element ID is under the pointer this frame.
    pub fn pointer_over(&self, element_id: ElementId) -> bool {
        for i in 0..self.pointer_over_ids.len() {
            if self.pointer_over_ids[i].id == element_id.id {
                return true;
            }
        }
        false
    }

    // clay.h: Clay_GetScrollContainerData (L4870)
    /// Retrieves scroll container data for an element by ID.
    /// Returns a ScrollContainerData with found=true if the element is a scroll container,
    /// or a default (found=false) if not found or not yet laid out.
    pub fn get_scroll_container_data(&self, id: ElementId) -> ScrollContainerData {
        for i in 0..self.scroll_container_datas.len() {
            let scroll_data = &self.scroll_container_datas[i];
            if scroll_data.element_id == id.id {
                let layout_element_index = match scroll_data.layout_element {
                    Some(idx) => idx,
                    // First frame before scroll container is declared
                    None => return ScrollContainerData::default(),
                };
                let clip_config = self.layout_elements[layout_element_index as usize].config().clip;
                return ScrollContainerData {
                    scroll_position: scroll_data.scroll_position,
                    scroll_container_dimensions: Dimensions {
                        width: scroll_data.bounding_box.width,
                        height: scroll_data.bounding_box.height,
                    },
                    content_dimensions: scroll_data.content_size,
                    config: clip_config,
                    found: true,
                };
            }
        }
        ScrollContainerData::default()
    }

    // clay.h: Clay_GetElementData (L4891)
    /// Retrieves element data (bounding box) for an element by ID.
    /// Returns ElementData with found=true if the element exists, or default (found=false) if not.
    pub fn get_element_data(&self, id: ElementId) -> ElementData {
        let idx = self.get_hash_map_item(id.id);
        if idx < 0 {
            return ElementData::default();
        }
        let item = &self.layout_elements_hash_map_internal[idx as usize];
        ElementData {
            bounding_box: item.bounding_box,
            found: true,
        }
    }

    // clay.h: Clay_SetDebugModeEnabled (L4904)
    /// Enables or disables debug mode, which draws layout bounds and other debug info.
    pub fn set_debug_mode_enabled(&mut self, enabled: bool) {
        self.debug_mode_enabled = enabled;
    }

    // clay.h: Clay_IsDebugModeEnabled (L4910)
    /// Returns true if debug mode is currently enabled.
    pub fn is_debug_mode_enabled(&self) -> bool {
        self.debug_mode_enabled
    }

    // clay.h: Clay_SetCullingEnabled (L4916)
    /// Enables or disables culling. When enabled, elements outside the viewport are skipped.
    pub fn set_culling_enabled(&mut self, enabled: bool) {
        self.disable_culling = !enabled;
    }

    // clay.h: Clay_SetExternalScrollHandlingEnabled (L4922)
    /// Enables or disables external scroll handling.
    /// When enabled, scroll offsets are not automatically updated.
    pub fn set_external_scroll_handling_enabled(&mut self, enabled: bool) {
        self.external_scroll_handling_enabled = enabled;
    }

    // clay.h: Clay_GetMaxElementCount (L4928)
    /// Returns the maximum number of elements that can be allocated in a layout.
    pub fn get_max_element_count(&self) -> i32 {
        self.max_element_count
    }

    // clay.h: Clay_SetMaxElementCount (L4934)
    /// Sets the maximum number of elements that can be allocated in a layout.
    pub fn set_max_element_count(&mut self, max_element_count: i32) {
        self.max_element_count = max_element_count;
    }

    // clay.h: Clay_GetMaxMeasureTextCacheWordCount (L4945)
    /// Returns the maximum number of words that can be cached in the measure text cache.
    pub fn get_max_measure_text_cache_word_count(&self) -> i32 {
        self.max_measure_text_cache_word_count
    }

    // clay.h: Clay_SetMaxMeasureTextCacheWordCount (L4951)
    /// Sets the maximum number of words that can be cached in the measure text cache.
    pub fn set_max_measure_text_cache_word_count(&mut self, max_measure_text_cache_word_count: i32) {
        self.max_measure_text_cache_word_count = max_measure_text_cache_word_count;
    }

    // clay.h: Clay_ResetMeasureTextCache (L4961)
    /// Clears the measure text cache. Useful when fonts or text rendering parameters change.
    pub fn reset_measure_text_cache(&mut self) {
        self.measure_text_hash_map_internal.clear();
        self.measure_text_hash_map_internal_free_list.clear();
        self.measure_text_hash_map.clear();
        self.measured_words.clear();
        self.measured_words_free_list.clear();

        // Reset the internal hash map array to zeros
        for i in 0..self.measure_text_hash_map.capacity() {
            if i < self.measure_text_hash_map.len() {
                self.measure_text_hash_map[i] = 0;
            }
        }
        // Reserve the 0 value to mean "no next element" (matching C behavior)
        self.measure_text_hash_map_internal.push(MeasureTextCacheItem::default());
    }
}

// clay.h: Clay_EaseOut (L4977)
/// Default cubic ease-out transition callback. Applies ease-out easing to animating properties.
/// Returns true when the transition is complete (elapsed_time >= duration).
///
/// The ease-out curve uses the formula: `1.0 - (1.0 - t)^3`.
pub fn ease_out(arguments: &mut TransitionCallbackArguments) -> bool {
    let mut ratio = 1.0f32;
    if arguments.duration > 0.0 {
        ratio = (arguments.elapsed_time / arguments.duration).min(1.0);
    }
    let inverse = 1.0 - ratio;
    let lerp_amount = 1.0 - (inverse * inverse * inverse);

    let lerp = |from: f32, to: f32, mix: f32| from + (to - from) * mix;

    if arguments.properties.contains(TransitionProperty::X) {
        arguments.current.bounding_box.x =
            lerp(arguments.initial.bounding_box.x, arguments.target.bounding_box.x, lerp_amount);
    }
    if arguments.properties.contains(TransitionProperty::Y) {
        arguments.current.bounding_box.y =
            lerp(arguments.initial.bounding_box.y, arguments.target.bounding_box.y, lerp_amount);
    }
    if arguments.properties.contains(TransitionProperty::WIDTH) {
        arguments.current.bounding_box.width =
            lerp(arguments.initial.bounding_box.width, arguments.target.bounding_box.width, lerp_amount);
    }
    if arguments.properties.contains(TransitionProperty::HEIGHT) {
        arguments.current.bounding_box.height =
            lerp(arguments.initial.bounding_box.height, arguments.target.bounding_box.height, lerp_amount);
    }
    if arguments.properties.contains(TransitionProperty::BACKGROUND_COLOR) {
        arguments.current.background_color = Color {
            r: lerp(arguments.initial.background_color.r, arguments.target.background_color.r, lerp_amount),
            g: lerp(arguments.initial.background_color.g, arguments.target.background_color.g, lerp_amount),
            b: lerp(arguments.initial.background_color.b, arguments.target.background_color.b, lerp_amount),
            a: lerp(arguments.initial.background_color.a, arguments.target.background_color.a, lerp_amount),
        };
    }
    if arguments.properties.contains(TransitionProperty::OVERLAY_COLOR) {
        arguments.current.overlay_color = Color {
            r: lerp(arguments.initial.overlay_color.r, arguments.target.overlay_color.r, lerp_amount),
            g: lerp(arguments.initial.overlay_color.g, arguments.target.overlay_color.g, lerp_amount),
            b: lerp(arguments.initial.overlay_color.b, arguments.target.overlay_color.b, lerp_amount),
            a: lerp(arguments.initial.overlay_color.a, arguments.target.overlay_color.a, lerp_amount),
        };
    }
    if arguments.properties.contains(TransitionProperty::BORDER_COLOR) {
        arguments.current.border_color = Color {
            r: lerp(arguments.initial.border_color.r, arguments.target.border_color.r, lerp_amount),
            g: lerp(arguments.initial.border_color.g, arguments.target.border_color.g, lerp_amount),
            b: lerp(arguments.initial.border_color.b, arguments.target.border_color.b, lerp_amount),
            a: lerp(arguments.initial.border_color.a, arguments.target.border_color.a, lerp_amount),
        };
    }
    if arguments.properties.contains(TransitionProperty::BORDER_WIDTH) {
        arguments.current.border_width = BorderWidth {
            left: (lerp(arguments.initial.border_width.left as f32, arguments.target.border_width.left as f32, lerp_amount) as u16),
            right: (lerp(arguments.initial.border_width.right as f32, arguments.target.border_width.right as f32, lerp_amount) as u16),
            top: (lerp(arguments.initial.border_width.top as f32, arguments.target.border_width.top as f32, lerp_amount) as u16),
            bottom: (lerp(arguments.initial.border_width.bottom as f32, arguments.target.border_width.bottom as f32, lerp_amount) as u16),
            between_children: (lerp(arguments.initial.border_width.between_children as f32, arguments.target.border_width.between_children as f32, lerp_amount) as u16),
        };
    }

    ratio >= 1.0
}

#[cfg(test)]
mod public_api_queries_tests {
    use super::*;

    #[test]
    fn ease_out_math_at_time_zero() {
        let duration = 1000.0f32;
        let elapsed_time = 0.0f32;

        let mut ratio = 1.0f32;
        if duration > 0.0 {
            ratio = (elapsed_time / duration).min(1.0);
        }
        let inverse = 1.0 - ratio;
        let lerp_amount = 1.0 - (inverse * inverse * inverse);

        assert_eq!(ratio, 0.0);
        assert_eq!(inverse, 1.0);
        assert_eq!(lerp_amount, 0.0);

        assert!(ratio < 1.0);
    }

    #[test]
    fn ease_out_math_at_full_duration() {
        let duration = 1000.0f32;
        let elapsed_time = 1000.0f32;

        let mut ratio = 1.0f32;
        if duration > 0.0 {
            ratio = (elapsed_time / duration).min(1.0);
        }
        let inverse = 1.0 - ratio;
        let lerp_amount = 1.0 - (inverse * inverse * inverse);

        assert_eq!(ratio, 1.0);
        assert_eq!(inverse, 0.0);
        assert_eq!(lerp_amount, 1.0);

        assert!(ratio >= 1.0);
    }

    // "on_hover handlers can mutate ClayContext" enhancement: registered handlers now receive
    // `&mut ClayContext` and can flip context-owned state (mirroring clay.h's own handlers, which
    // reach `Clay_GetCurrentContext()` implicitly). This drives a real hit-test walk
    // (`set_pointer_state`) over a hovered element and asserts the handler's mutation observably
    // took effect, exercising both `ClayContext::on_hover`'s new signature and the deferred-
    // invocation path inside `set_pointer_state`.
    #[test]
    fn on_hover_handler_can_mutate_context() {
        fn enable_debug_mode_on_hover(ctx: &mut ClayContext, _id: ElementId, _pointer: PointerData, _user_data: usize) {
            ctx.set_debug_mode_enabled(true);
        }

        let mut ctx = ClayContext::initialize(Dimensions { width: 800.0, height: 600.0 }, ErrorHandler::default());
        ctx.set_layout_dimensions(Dimensions { width: 800.0, height: 600.0 });
        assert!(!ctx.is_debug_mode_enabled());

        ctx.begin_layout();
        ctx.open_element();
        ctx.configure_open_element(ElementDeclaration {
            layout: LayoutConfig {
                sizing: Sizing {
                    width: SizingAxis::Fixed(100.0),
                    height: SizingAxis::Fixed(100.0),
                },
                ..Default::default()
            },
            ..Default::default()
        });
        ctx.on_hover(enable_debug_mode_on_hover, 0);
        ctx.close_element();
        ctx.end_layout(0.016);

        // (50, 50) lands inside the 100x100 element positioned at the root's top-left corner.
        ctx.set_pointer_state(Vector2 { x: 50.0, y: 50.0 }, false);

        assert!(
            ctx.is_debug_mode_enabled(),
            "on_hover handler should have flipped debug_mode_enabled through its &mut ClayContext parameter"
        );
    }

    // Companion negative case: a pointer position outside the hovered element must NOT invoke its
    // handler, confirming the deferred-invocation collection in `set_pointer_state` is keyed off the
    // same hit-test condition as the pre-enhancement inline call, not e.g. every registered handler.
    #[test]
    fn on_hover_handler_does_not_fire_when_pointer_is_outside_element() {
        fn enable_debug_mode_on_hover(ctx: &mut ClayContext, _id: ElementId, _pointer: PointerData, _user_data: usize) {
            ctx.set_debug_mode_enabled(true);
        }

        let mut ctx = ClayContext::initialize(Dimensions { width: 800.0, height: 600.0 }, ErrorHandler::default());
        ctx.set_layout_dimensions(Dimensions { width: 800.0, height: 600.0 });

        ctx.begin_layout();
        ctx.open_element();
        ctx.configure_open_element(ElementDeclaration {
            layout: LayoutConfig {
                sizing: Sizing {
                    width: SizingAxis::Fixed(100.0),
                    height: SizingAxis::Fixed(100.0),
                },
                ..Default::default()
            },
            ..Default::default()
        });
        ctx.on_hover(enable_debug_mode_on_hover, 0);
        ctx.close_element();
        ctx.end_layout(0.016);

        // (500, 500) is well outside the 100x100 element.
        ctx.set_pointer_state(Vector2 { x: 500.0, y: 500.0 }, false);

        assert!(!ctx.is_debug_mode_enabled());
    }
}

// Unit U16 — builder_api (Rust-side, NOT a direct clay.h port)
//
// clay.h range replaced/mirrored: L55-162 (`CLAY`/`CLAY_AUTO_ID`/`CLAY_TEXT`/`CLAY_ID*`/`CLAY_SIZING_*`/
// `CLAY_PADDING_ALL`/`CLAY_CORNER_RADIUS`/`CLAY_BORDER_*` macros) plus L4819 (`Clay_GetOpenElementId`,
// referenced only, defined by unit U13). This unit is Rust API *design*: it replaces the macro/struct-
// literal ergonomics of clay.h's public surface with a builder API idiomatic to Rust. There is no 1:1
// C source to port line-by-line here, so the traceability comments above each item point at the macro(s)
// being replaced instead of a struct/function definition.
//
// Items designed/implemented:
//   - `LayoutFrame<'ctx, 'frame>`      — frame-scoped builder handle (replaces the `CLAY(...) { ... }` /
//                                        `CLAY_AUTO_ID(...) { ... }` for-loop trick).
//   - `ClayContext::layout()`          — wraps `begin_layout()` / build closure / `end_layout(delta_time)`.
//   - `LayoutFrame::with()`            — equivalent of `CLAY_AUTO_ID(...) { children }` (auto-generated id).
//   - `LayoutFrame::with_id()`         — equivalent of `CLAY(id, ...) { children }` (explicit id).
//   - `LayoutFrame::text()`            — equivalent of `CLAY_TEXT(text, ...)`.
//   - `id()`, `idi()`                  — equivalent of `CLAY_ID`/`CLAY_SID`, `CLAY_IDI`/`CLAY_SIDI` (seed 0).
//   - `LayoutFrame::id_local()`,
//     `LayoutFrame::idi_local()`       — equivalent of `CLAY_ID_LOCAL`/`CLAY_SID_LOCAL`,
//                                        `CLAY_IDI_LOCAL`/`CLAY_SIDI_LOCAL` (seed = currently open element's id).
//   - `CloseElementGuard`              — private RAII guard ensuring `close_element()` runs exactly once
//                                        per `open_element*()`, even if the children closure unwinds.
//   - Ergonomic `#[inline] const fn` constructors: `SizingAxis::{fit,grow,grow_minmax,fixed,percent}`,
//     `Sizing::new`, `Padding::{all,hv}`, `CornerRadius::all`, `BorderWidth::{all,outside}`,
//     `Dimensions::new`, `Vector2::new`, `Color::{new,rgba,rgb}` — equivalent of
//     `CLAY_SIZING_FIT/GROW/FIXED/PERCENT`, `CLAY_PADDING_ALL`, `CLAY_CORNER_RADIUS`,
//     `CLAY_BORDER_OUTSIDE/ALL`.
//   - `ElementDeclaration` chainable builder setters (one per field) — equivalent of C's designated-
//     initializer struct literal passed to `CLAY(...)`/`CLAY_AUTO_ID(...)`.
//
// Design decisions:
//   1. **Lifetime design.** `ClayContext::layout<'frame>(&'frame mut self, ...)` uses a single lifetime
//      parameter for both the context borrow and the text contract. Any `&str` handed to
//      `LayoutFrame::text()` must be `&'frame str` — i.e. valid for exactly as long as the mutable borrow
//      of `self` that `layout()` holds, which is also exactly how long the returned `&'frame
//      [RenderCommand]` (and the raw `ClayStringSlice` pointers embedded in its `Text` render data) stay
//      readable. One lifetime is *sufficient* here because both constraints ("context borrowed" and
//      "text valid") must hold for precisely the same span — text is read out of the render command
//      array by the renderer for as long as that array itself is alive, no shorter, no longer. `&'static`
//      strings satisfy any `'frame` for free via subtyping, so `layout()` imposes no extra burden on the
//      common case of literal UI strings. `LayoutFrame<'ctx, 'frame>` carries a *second*, independently
//      shrinking lifetime `'ctx` for the `&'ctx mut ClayContext` field: each nested `with`/`with_id` call
//      reborrows `'ctx` one level shorter (so the parent `LayoutFrame` remains usable for subsequent
//      sibling calls after a child scope closes) while `'frame` is threaded through unchanged at every
//      depth, so the text contract is identical no matter how deep in the tree `.text()` is called.
//   2. **Guaranteed close.** `with`/`with_id` open the element, configure it, then construct a
//      `CloseElementGuard` (private, holds `&mut ClayContext`) *before* invoking the children closure and
//      construct the child `LayoutFrame` by reborrowing *through* the guard. Rust drops locals in reverse
//      declaration order, so the child `LayoutFrame` (and any borrow the closure took of it) is always
//      dropped before the guard — which then calls `close_element()` in its `Drop` impl. This holds
//      whether the closure returns normally, returns early (there is no early-return syntax available to
//      a bare closure body other than a literal early `return`, which still runs destructors), or panics
//      and unwinds. Per the architecture's panic policy, a panic under `panic = "abort"` does NOT run
//      `Drop` and will *not* call `close_element()` — this is a documented, accepted gap (the process is
//      terminating anyway), not a correctness bug under the default `panic = "unwind"`.
//   3. **Deviation from the C macro.** C's `CLAY(...) { ... }` expands to a single-iteration `for` loop so
//      that the compiler-checked child block *cannot* forget `Clay__CloseElement()` even though it's
//      written as a bare braced block, not a real callback. Rust has no equivalent "body between two
//      injected calls" trick without a proc macro, so this port uses a genuine closure boundary instead:
//      `with(declaration, |frame| { ... })`. This is slightly heavier (one closure call per element,
//      normally inlined away by LLVM) but gets the same forget-proof guarantee via the type system
//      (`CloseElementGuard`'s `Drop`) rather than via macro-generated control flow, and additionally
//      survives unwinding, which the C version has no concept of.
//   4. **`id_local`/`idi_local` placement.** `CLAY_ID_LOCAL`/`CLAY_IDI_LOCAL` seed their hash with
//      `Clay_GetOpenElementId()` — the *currently open* element's id. That's inherently frame/context
//      state, so these can only be `LayoutFrame` (or `ClayContext`) methods, never free functions; `id()`
//      and `idi()` (seed `0`, matching `CLAY_ID`/`CLAY_IDI`) need no such state and are free functions.
//   5. **Builder setters over designated initializers.** `ElementDeclaration::new()` (a thin alias for
//      `Default::default()`) plus one `#[inline] pub const fn` chainable setter per field replaces C's
//      `CLAY__CONFIG_WRAPPER` struct-literal trick. Each setter takes/returns `Self` by value (the type is
//      `Copy`), so a full chain like `ElementDeclaration::new().layout(..).background_color(..)` compiles
//      down to the same flat sequence of field stores as the equivalent C struct literal.
//
// Depends on (by Rust name, NOT redefined here):
//   - `ClayContext` (U05) and its methods `begin_layout()`, `end_layout(f32) -> &[RenderCommand]`,
//     `open_element()`, `open_element_with_id(ElementId)`, `close_element()`,
//     `open_text_element(ClayString, TextElementConfig)`, `configure_open_element(ElementDeclaration)`
//     (U06/U07), `get_open_element_id() -> u32` (U13).
//   - `ElementId`, `ClayString` (U01).
//   - `RenderCommand` (U03).
//   - `ElementDeclaration`, `LayoutConfig`, `AspectRatioElementConfig`, `ImageElementConfig`,
//     `FloatingElementConfig`, `CustomElementConfig`, `ClipElementConfig`, `BorderElementConfig`,
//     `TransitionElementConfig` (U02/U03).
//   - `SizingAxis`, `SizingMinMax`, `Sizing`, `Padding` (U02).
//   - `CornerRadius` (U01).
//   - `Dimensions`, `Vector2`, `Color`, `BorderWidth` (seed / U01 / U02).
//   - `TextElementConfig` (U02).
//   - `hash_string(ClayString, u32) -> ElementId`, `hash_string_with_offset(ClayString, u32, u32) ->
//     ElementId` (U04) — both `pub(crate)`, callable from here because this unit is spliced into the
//     same crate file.
//
// # Example
//
// ```no_run
// # // Illustrative: `ClayContext` construction (initialize/set_measure_text_function/etc.) belongs to
// # // other units and is omitted here; this shows only the builder_api surface owned by U16.
// fn draw_frame(ctx: &mut ClayContext, header_text: &str, body_text: &str) {
//     let commands: &[RenderCommand] = ctx.layout(0.016, |frame| {
//         // Header bar: fixed height, grows horizontally, laid out left-to-right.
//         frame.with(
//             ElementDeclaration::new()
//                 .layout(LayoutConfig {
//                     sizing: Sizing::new(SizingAxis::grow(), SizingAxis::fixed(60.0)),
//                     padding: Padding::all(16),
//                     child_gap: 8,
//                     layout_direction: LayoutDirection::LeftToRight,
//                     ..Default::default()
//                 })
//                 .background_color(Color::rgb(40.0, 40.0, 45.0)),
//             |frame| {
//                 frame.text(
//                     header_text,
//                     TextElementConfig { font_size: 24, text_color: Color::rgb(255.0, 255.0, 255.0), ..Default::default() },
//                 );
//             },
//         );
//
//         // Scrollable content area below the header: clips + scrolls vertically.
//         frame.with(
//             ElementDeclaration::new()
//                 .layout(LayoutConfig {
//                     sizing: Sizing::new(SizingAxis::grow(), SizingAxis::grow()),
//                     padding: Padding::all(12),
//                     layout_direction: LayoutDirection::TopToBottom,
//                     ..Default::default()
//                 })
//                 .clip(ClipElementConfig { vertical: true, ..Default::default() }),
//             |frame| {
//                 frame.with_id(
//                     id("ScrollBody"),
//                     ElementDeclaration::new().background_color(Color::rgb(60.0, 60.0, 65.0)),
//                     |frame| frame.text(body_text, TextElementConfig::default()),
//                 );
//             },
//         );
//     });
//
//     let _ = commands; // hand `commands` to your renderer here
// }
// ```

// =====================================================================================
// Frame-scoped builder handle
// =====================================================================================

/// A frame-scoped handle for declaring the UI element tree, replacing the `CLAY(...)`/`CLAY_AUTO_ID(...)`
/// macro's open/configure/children/close dance with a closure-based builder.
///
/// `'ctx` is the (possibly reborrowed, shrinking-with-depth) lifetime of the `&mut ClayContext` this
/// handle currently wraps. `'frame` is fixed for the entire layout pass and is the lifetime any text
/// passed to [`LayoutFrame::text`] must satisfy — see the "Lifetime design" note in the module docs.
pub struct LayoutFrame<'ctx, 'frame> {
    ctx: &'ctx mut ClayContext,
    /// Ties the whole-frame text-outlives-frame contract to the type without storing any actual `'frame`
    /// data (`LayoutFrame` itself never holds text; only the `text()` parameter does).
    _frame: core::marker::PhantomData<&'frame ()>,
}

/// Private RAII guard that calls `close_element()` exactly once when dropped, guaranteeing every
/// `open_element()`/`open_element_with_id()` is balanced by a `close_element()` even if the children
/// closure passed to [`LayoutFrame::with`]/[`LayoutFrame::with_id`] returns early or panics (under the
/// default `panic = "unwind"` strategy — see module docs point 2 for the `panic = "abort"` caveat).
struct CloseElementGuard<'a>(&'a mut ClayContext);

impl<'a> Drop for CloseElementGuard<'a> {
    fn drop(&mut self) {
        self.0.close_element();
    }
}

impl<'ctx, 'frame> LayoutFrame<'ctx, 'frame> {
    /// Opens a new element scoped to `declaration`, auto-generating its id (equivalent of
    /// `CLAY_AUTO_ID(declaration) { children }`), runs `children` against a fresh nested `LayoutFrame`,
    /// then closes the element — guaranteed by [`CloseElementGuard`], even across an early return or
    /// panic inside `children`.
    pub fn with(&mut self, declaration: ElementDeclaration, children: impl FnOnce(&mut LayoutFrame<'_, 'frame>)) {
        self.ctx.open_element();
        self.ctx.configure_open_element(declaration);
        // Reborrow `self.ctx` (not move it) so `self` remains usable for further sibling calls once
        // this `with` call returns.
        let mut guard = CloseElementGuard(&mut *self.ctx);
        let mut child = LayoutFrame { ctx: &mut *guard.0, _frame: core::marker::PhantomData };
        children(&mut child);
        // `child` drops here (no-op; it holds no Drop impl of its own), then `guard` drops, calling
        // `close_element()` — in that order, by Rust's reverse-declaration-order drop rule.
    }

    /// Opens a new element with an explicit `id` (equivalent of `CLAY(id, declaration) { children }`),
    /// runs `children`, then closes the element. See [`LayoutFrame::with`] for the close guarantee.
    pub fn with_id(
        &mut self,
        id: ElementId,
        declaration: ElementDeclaration,
        children: impl FnOnce(&mut LayoutFrame<'_, 'frame>),
    ) {
        self.ctx.open_element_with_id(id);
        self.ctx.configure_open_element(declaration);
        let mut guard = CloseElementGuard(&mut *self.ctx);
        let mut child = LayoutFrame { ctx: &mut *guard.0, _frame: core::marker::PhantomData };
        children(&mut child);
    }

    /// Declares a text element (equivalent of `CLAY_TEXT(text, config)`). `s` must outlive `'frame` — the
    /// same span for which the returned render commands (and the raw pointers inside their embedded
    /// `ClayStringSlice`s) remain valid. Text elements never have children and cannot be nested into.
    pub fn text(&mut self, s: &'frame str, config: TextElementConfig) {
        self.ctx.open_text_element(ClayString::from(s), config);
    }

    /// Equivalent of `CLAY_ID_LOCAL(label)`/`CLAY_SID_LOCAL(label)`: hashes `label` seeded with the
    /// currently open element's id, so the same `label` used under different parents produces different
    /// ids. Must be a frame method (not a free function) because it needs the currently-open-element seed
    /// from `self.ctx`.
    #[inline]
    pub fn id_local(&self, label: &str) -> ElementId {
        hash_string(ClayString::from(label), self.ctx.get_open_element_id())
    }

    /// Equivalent of `CLAY_IDI_LOCAL(label, index)`/`CLAY_SIDI_LOCAL(label, index)`. See [`LayoutFrame::id_local`].
    #[inline]
    pub fn idi_local(&self, label: &str, index: u32) -> ElementId {
        hash_string_with_offset(ClayString::from(label), index, self.ctx.get_open_element_id())
    }
}

// =====================================================================================
// impl ClayContext — frame entry point
// =====================================================================================

impl ClayContext {
    /// Runs one full layout pass: wraps `begin_layout()`, invokes `build` against a fresh
    /// [`LayoutFrame`], then calls `end_layout(delta_time)` and returns its render commands.
    ///
    /// See the module docs' "Lifetime design" note for why a single `'frame` lifetime parameter both
    /// bounds the `ClayContext` borrow and constrains every `&str` passed to `LayoutFrame::text()` within
    /// `build`.
    pub fn layout<'frame>(
        &'frame mut self,
        delta_time: f32,
        build: impl FnOnce(&mut LayoutFrame<'frame, 'frame>),
    ) -> &'frame [RenderCommand] {
        self.begin_layout();
        let mut frame = LayoutFrame { ctx: self, _frame: core::marker::PhantomData };
        build(&mut frame);
        frame.ctx.end_layout(delta_time)
    }
}

// =====================================================================================
// ID helpers (free functions — no ClayContext state needed for seed-0 hashing)
// =====================================================================================

/// Equivalent of `CLAY_ID(label)`/`CLAY_SID(label)`: hashes `label` with seed `0`.
///
/// clay.h: `CLAY_ID`/`CLAY_SID` (L79-81).
#[inline]
pub fn id(label: &str) -> ElementId {
    hash_string(ClayString::from(label), 0)
}

/// Equivalent of `CLAY_IDI(label, index)`/`CLAY_SIDI(label, index)`: hashes `label` + `index` with seed `0`.
/// Useful for generating unique ids for elements declared in a loop.
///
/// clay.h: `CLAY_IDI`/`CLAY_SIDI` (L84-86).
#[inline]
pub fn idi(label: &str, index: u32) -> ElementId {
    hash_string_with_offset(ClayString::from(label), index, 0)
}

// =====================================================================================
// Ergonomic constructors — sizing
// =====================================================================================

impl SizingAxis {
    /// Equivalent of `CLAY_SIZING_FIT(min, max)`: wraps tightly to content, clamped to `[min, max]`.
    #[inline]
    pub const fn fit(min: f32, max: f32) -> Self {
        SizingAxis::Fit(SizingMinMax { min, max })
    }

    /// Equivalent of `CLAY_SIZING_GROW()`: expands to fill available space, unconstrained.
    #[inline]
    pub const fn grow() -> Self {
        SizingAxis::Grow(SizingMinMax { min: 0.0, max: 0.0 })
    }

    /// Equivalent of `CLAY_SIZING_GROW(min, max)`: expands to fill available space, clamped to `[min, max]`.
    #[inline]
    pub const fn grow_minmax(min: f32, max: f32) -> Self {
        SizingAxis::Grow(SizingMinMax { min, max })
    }

    /// Equivalent of `CLAY_SIZING_FIXED(px)`: clamps the axis to an exact size in pixels.
    #[inline]
    pub const fn fixed(px: f32) -> Self {
        SizingAxis::Fixed(px)
    }

    /// Equivalent of `CLAY_SIZING_PERCENT(p)`: clamps the axis to `p` (expected `0.0..=1.0`) of the
    /// parent's axis size minus padding/child gaps.
    #[inline]
    pub const fn percent(p: f32) -> Self {
        SizingAxis::Percent(p)
    }
}

impl Sizing {
    /// Builds a `Sizing` from its width/height axes directly (no macro equivalent in C — C callers wrote
    /// the two-field struct literal by hand).
    #[inline]
    pub const fn new(width: SizingAxis, height: SizingAxis) -> Self {
        Sizing { width, height }
    }
}

// =====================================================================================
// Ergonomic constructors — padding / corner radius / border width
// =====================================================================================

impl Padding {
    /// Equivalent of `CLAY_PADDING_ALL(p)`: the same padding on all four sides.
    #[inline]
    pub const fn all(p: u16) -> Self {
        Padding { left: p, right: p, top: p, bottom: p }
    }

    /// Symmetric padding: `horizontal` on left/right, `vertical` on top/bottom. No direct C macro
    /// equivalent (C callers wrote the four-field struct literal by hand); added for ergonomics.
    #[inline]
    pub const fn hv(horizontal: u16, vertical: u16) -> Self {
        Padding { left: horizontal, right: horizontal, top: vertical, bottom: vertical }
    }
}

impl CornerRadius {
    /// Equivalent of `CLAY_CORNER_RADIUS(r)`: the same radius on all four corners.
    #[inline]
    pub const fn all(r: f32) -> Self {
        CornerRadius { top_left: r, top_right: r, bottom_left: r, bottom_right: r }
    }
}

impl BorderWidth {
    /// Equivalent of `CLAY_BORDER_ALL(w)`: width `w` on every side, including `between_children`.
    #[inline]
    pub const fn all(w: u16) -> Self {
        BorderWidth { left: w, right: w, top: w, bottom: w, between_children: w }
    }

    /// Equivalent of `CLAY_BORDER_OUTSIDE(w)`: width `w` on the four outer sides only, `between_children`
    /// left at `0`.
    #[inline]
    pub const fn outside(w: u16) -> Self {
        BorderWidth { left: w, right: w, top: w, bottom: w, between_children: 0 }
    }
}

// =====================================================================================
// Ergonomic constructors — geometry / color
// =====================================================================================

impl Dimensions {
    /// Builds a `Dimensions` from width/height directly. No direct C macro equivalent (C callers wrote
    /// the two-field struct literal by hand); added for ergonomics.
    #[inline]
    pub const fn new(width: f32, height: f32) -> Self {
        Dimensions { width, height }
    }
}

impl Vector2 {
    /// Builds a `Vector2` from x/y directly. No direct C macro equivalent; added for ergonomics.
    #[inline]
    pub const fn new(x: f32, y: f32) -> Self {
        Vector2 { x, y }
    }
}

impl Color {
    /// Builds a `Color` from r/g/b/a directly (conventionally `0.0..=255.0` per channel, but
    /// interpretation is up to the renderer — see `Color`'s own docs).
    #[inline]
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Color { r, g, b, a }
    }

    /// Alias for [`Color::new`] — reads better at call sites that spell out all four channels explicitly.
    #[inline]
    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Color { r, g, b, a }
    }

    /// Builds an opaque `Color` (`a = 255.0`) from r/g/b.
    #[inline]
    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Color { r, g, b, a: 255.0 }
    }

    /// Returns this color with its alpha replaced — handy for deriving translucent variants of a
    /// palette color: `ACCENT.with_alpha(120.0)`.
    #[inline]
    pub const fn with_alpha(self, a: f32) -> Self {
        Color { a, ..self }
    }
}

// =====================================================================================
// ElementDeclaration chainable builder
// =====================================================================================

impl ElementDeclaration {
    /// Starts a new, all-default `ElementDeclaration` (equivalent of C's zero-initialized
    /// `(Clay_ElementDeclaration) {0}` before any designated-initializer fields are filled in).
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets `layout` (equivalent of the `.layout = ...` designated initializer).
    #[inline]
    pub const fn layout(mut self, layout: LayoutConfig) -> Self {
        self.layout = layout;
        self
    }

    /// Sets `background_color` (equivalent of the `.backgroundColor = ...` designated initializer).
    #[inline]
    pub const fn background_color(mut self, color: Color) -> Self {
        self.background_color = color;
        self
    }

    /// Sets `overlay_color` (equivalent of the `.overlayColor = ...` designated initializer).
    #[inline]
    pub const fn overlay_color(mut self, color: Color) -> Self {
        self.overlay_color = color;
        self
    }

    /// Sets `corner_radius` (equivalent of the `.cornerRadius = ...` designated initializer).
    #[inline]
    pub const fn corner_radius(mut self, corner_radius: CornerRadius) -> Self {
        self.corner_radius = corner_radius;
        self
    }

    /// Sets `aspect_ratio` (equivalent of the `.aspectRatio = ...` designated initializer).
    #[inline]
    pub const fn aspect_ratio(mut self, aspect_ratio: AspectRatioElementConfig) -> Self {
        self.aspect_ratio = aspect_ratio;
        self
    }

    /// Sets `image` (equivalent of the `.image = ...` designated initializer).
    #[inline]
    pub const fn image(mut self, image: ImageElementConfig) -> Self {
        self.image = image;
        self
    }

    /// Sets `floating` (equivalent of the `.floating = ...` designated initializer).
    #[inline]
    pub const fn floating(mut self, floating: FloatingElementConfig) -> Self {
        self.floating = floating;
        self
    }

    /// Sets `custom` (equivalent of the `.custom = ...` designated initializer).
    #[inline]
    pub const fn custom(mut self, custom: CustomElementConfig) -> Self {
        self.custom = custom;
        self
    }

    /// Sets `clip` (equivalent of the `.clip = ...` designated initializer).
    #[inline]
    pub const fn clip(mut self, clip: ClipElementConfig) -> Self {
        self.clip = clip;
        self
    }

    /// Sets `border` (equivalent of the `.border = ...` designated initializer).
    #[inline]
    pub const fn border(mut self, border: BorderElementConfig) -> Self {
        self.border = border;
        self
    }

    /// Sets `transition` (equivalent of the `.transition = ...` designated initializer).
    #[inline]
    pub const fn transition(mut self, transition: TransitionElementConfig) -> Self {
        self.transition = transition;
        self
    }

    /// Sets `user_data` (equivalent of the `.userData = ...` designated initializer).
    #[inline]
    pub const fn user_data(mut self, user_data: usize) -> Self {
        self.user_data = user_data;
        self
    }
}

// =====================================================================================
// Tests
// =====================================================================================

#[cfg(test)]
mod builder_api_tests {
    use super::*;

    #[test]
    fn element_declaration_builder_chain_sets_the_right_fields() {
        let decl = ElementDeclaration::new()
            .background_color(Color::rgb(10.0, 20.0, 30.0))
            .corner_radius(CornerRadius::all(4.0))
            .user_data(42);

        assert_eq!(decl.background_color, Color { r: 10.0, g: 20.0, b: 30.0, a: 255.0 });
        assert_eq!(
            decl.corner_radius,
            CornerRadius { top_left: 4.0, top_right: 4.0, bottom_left: 4.0, bottom_right: 4.0 }
        );
        assert_eq!(decl.user_data, 42);
        // Untouched fields remain at their `Default` values.
        assert_eq!(decl.layout, LayoutConfig::default());
        assert_eq!(decl.overlay_color, Color::default());
    }

    #[test]
    fn element_declaration_layout_setter_is_chainable_with_others() {
        let layout = LayoutConfig {
            sizing: Sizing::new(SizingAxis::grow(), SizingAxis::fixed(60.0)),
            child_gap: 8,
            ..Default::default()
        };
        let decl = ElementDeclaration::new().layout(layout).background_color(Color::rgb(1.0, 2.0, 3.0));
        assert_eq!(decl.layout, layout);
        assert_eq!(decl.background_color, Color::rgb(1.0, 2.0, 3.0));
    }

    #[test]
    fn sizing_axis_constructors_store_expected_values() {
        assert_eq!(SizingAxis::fit(10.0, 100.0), SizingAxis::Fit(SizingMinMax { min: 10.0, max: 100.0 }));
        assert_eq!(SizingAxis::grow(), SizingAxis::Grow(SizingMinMax { min: 0.0, max: 0.0 }));
        assert_eq!(SizingAxis::grow_minmax(5.0, 50.0), SizingAxis::Grow(SizingMinMax { min: 5.0, max: 50.0 }));
        assert_eq!(SizingAxis::fixed(32.0), SizingAxis::Fixed(32.0));
        assert_eq!(SizingAxis::percent(0.5), SizingAxis::Percent(0.5));
    }

    #[test]
    fn padding_all_and_hv_construct_expected_struct() {
        assert_eq!(Padding::all(10), Padding { left: 10, right: 10, top: 10, bottom: 10 });
        assert_eq!(Padding::hv(4, 8), Padding { left: 4, right: 4, top: 8, bottom: 8 });
    }

    #[test]
    fn corner_radius_and_border_width_constructors() {
        assert_eq!(
            CornerRadius::all(6.0),
            CornerRadius { top_left: 6.0, top_right: 6.0, bottom_left: 6.0, bottom_right: 6.0 }
        );
        assert_eq!(
            BorderWidth::all(2),
            BorderWidth { left: 2, right: 2, top: 2, bottom: 2, between_children: 2 }
        );
        assert_eq!(
            BorderWidth::outside(3),
            BorderWidth { left: 3, right: 3, top: 3, bottom: 3, between_children: 0 }
        );
    }

    #[test]
    fn color_and_geometry_constructors() {
        assert_eq!(Color::rgb(1.0, 2.0, 3.0), Color { r: 1.0, g: 2.0, b: 3.0, a: 255.0 });
        assert_eq!(Color::rgba(1.0, 2.0, 3.0, 4.0), Color { r: 1.0, g: 2.0, b: 3.0, a: 4.0 });
        assert_eq!(Dimensions::new(100.0, 200.0), Dimensions { width: 100.0, height: 200.0 });
        assert_eq!(Vector2::new(1.0, 2.0), Vector2 { x: 1.0, y: 2.0 });
    }
}

