//! The app's one text field (issue #39).
//!
//! gpui 0.2.2 ships no text input, so hosts used to hand-roll one: the word
//! field had a caret and a selection, the feedback strip appended to a `String`
//! with a fake `_` caret, the Settings font pickers did the same, and the
//! custom-agent form was a third variant. Every one of them looked and behaved
//! differently.
//!
//! This module owns the ONE implementation, in the two halves every field needs:
//!
//! - [`TextField`] — the pure state: text, caret, selection anchor. No gpui
//!   types, so it is unit-tested headless (`cargo test`), and every keystroke
//!   rule (typing, backspace, arrows, Home/End, Ctrl/Cmd+A, Shift-extend) lives
//!   here once instead of once per call site.
//! - [`TextFieldElement`] — the gpui element that shapes the line, paints the
//!   selection and the caret, keeps the caret in view on a long value, and
//!   parks its bounds + shaped line in a [`FieldHit`] so a click can be mapped
//!   back to a caret offset.
//!
//! Hosts own *policy*, not mechanics: `FactoryView` decides what Enter means
//! (advance to the next agent field, send feedback, apply a font) and where the
//! text goes (the graph's `word`, a settings value, a browser URL).

use gpui::prelude::*;
use gpui::*;
use std::cell::RefCell;
use std::rc::Rc;

/// What a keystroke meant to the field. Hosts branch on this instead of each
/// re-deriving "was that Enter? Escape? a printable char?" from a `Keystroke`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKey {
    /// The text, caret or selection changed: repaint.
    Edited,
    /// Enter: the host commits (advance, apply, send).
    Submit,
    /// Escape: the host cancels the edit.
    Cancel,
    /// Not a field key: the host ignores it or handles it itself. A field that
    /// is capturing keystrokes must NOT fall through to the document.
    Ignored,
}

/// A single-line edit buffer: the text, the caret and the selection anchor, all
/// byte offsets on char boundaries. `anchor == caret` means nothing is selected.
#[derive(Clone, Default)]
pub struct TextField {
    pub text: String,
    pub caret: usize,
    pub anchor: usize,
}

impl TextField {
    /// A field for `text` with the caret at the end and nothing selected, so
    /// typing appends — what a field that was just focused should do.
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let end = text.len();
        TextField {
            text,
            caret: end,
            anchor: end,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The selected byte range, sorted, or `None` when the caret has no
    /// selection.
    pub fn selection(&self) -> Option<(usize, usize)> {
        let (a, b) = (self.anchor.min(self.caret), self.anchor.max(self.caret));
        (a != b).then_some((a, b))
    }

    /// Replace the selection (or nothing) with `s` and park the caret after it.
    pub fn replace_selection(&mut self, s: &str) {
        let (a, b) = self.selection().unwrap_or((self.caret, self.caret));
        self.text.replace_range(a..b, s);
        self.caret = a + s.len();
        self.anchor = self.caret;
    }

    pub fn insert(&mut self, c: char) {
        self.replace_selection("");
        self.text.insert(self.caret, c);
        self.caret += c.len_utf8();
        self.anchor = self.caret;
    }

    /// Backspace: delete the selection, else the char before the caret.
    pub fn backspace(&mut self) {
        if self.selection().is_some() {
            self.replace_selection("");
            return;
        }
        if let Some(prev) = self.text[..self.caret].char_indices().next_back().map(|(i, _)| i) {
            self.text.replace_range(prev..self.caret, "");
            self.caret = prev;
            self.anchor = prev;
        }
    }

    /// Move the caret to `offset` (snapped to a char boundary). `extend` keeps
    /// the anchor where it is (Shift+arrow / drag); otherwise the selection
    /// collapses to the caret.
    pub fn move_to(&mut self, offset: usize, extend: bool) {
        self.caret = clamp_boundary(&self.text, offset);
        if !extend {
            self.anchor = self.caret;
        }
    }

    /// One character left (`step < 0`) or right. A plain arrow collapses a
    /// selection to the edge it is heading for, like any text field.
    pub fn move_step(&mut self, step: i32, extend: bool) {
        if !extend {
            if let Some((a, b)) = self.selection() {
                self.move_to(if step < 0 { a } else { b }, false);
                return;
            }
        }
        let target = if step < 0 {
            self.text[..self.caret]
                .char_indices()
                .next_back()
                .map(|(i, _)| i)
                .unwrap_or(0)
        } else {
            match self.text[self.caret..].chars().next() {
                Some(c) => self.caret + c.len_utf8(),
                None => self.text.len(),
            }
        };
        self.move_to(target, extend);
    }

    /// Ctrl/Cmd+A: anchor at the start, caret at the end (defined direction).
    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.caret = self.text.len();
    }

    /// The whole keyboard contract of a single-line field, in one place: Enter
    /// submits, Escape cancels, Ctrl/Cmd+A selects all, arrows/Home/End move the
    /// caret (Shift extends), a printable character replaces the selection, and
    /// anything else is the host's business.
    pub fn on_key(&mut self, ks: &Keystroke) -> FieldKey {
        match ks.key.as_str() {
            "enter" => return FieldKey::Submit,
            "escape" => return FieldKey::Cancel,
            _ => {}
        }
        let secondary = ks.modifiers.control || ks.modifiers.platform;
        if secondary {
            if ks.key == "a" {
                self.select_all();
                return FieldKey::Edited;
            }
            return FieldKey::Ignored;
        }
        if ks.modifiers.alt {
            return FieldKey::Ignored;
        }
        let extend = ks.modifiers.shift;
        match ks.key.as_str() {
            "left" => self.move_step(-1, extend),
            "right" => self.move_step(1, extend),
            "home" => self.move_to(0, extend),
            "end" => self.move_to(self.text.len(), extend),
            _ => match typed_char(ks) {
                Some(c) => self.insert(c),
                None => return FieldKey::Ignored,
            },
        }
        FieldKey::Edited
    }
}

/// The character a keystroke types, if any.
///
/// gpui reports a printable key twice — as `key` and as `key_char` — and the
/// space bar as `key: "space"` with no `key_char` on some platforms (gpui's
/// `parse_immutable` short-circuits before `generate_key_char`), so space has to
/// be rebuilt here; reading `key_char` alone silently dropped every space.
pub fn typed_char(ks: &Keystroke) -> Option<char> {
    if let Some(ch) = &ks.key_char {
        let mut chars = ch.chars();
        return match (chars.next(), chars.next()) {
            (Some(c), None) => Some(c),
            _ => None,
        };
    }
    (ks.key == "space").then_some(' ')
}

/// Snap a byte offset into `text` onto a char boundary (and inside the text).
pub fn clamp_boundary(text: &str, mut i: usize) -> usize {
    if i > text.len() {
        i = text.len();
    }
    while i > 0 && !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Where a field's text sat on screen last paint: its bounds, the shaped line
/// and the horizontal scroll used to keep the caret in view. Click and drag
/// hit-testing reads this, so the caret lands on the glyphs it was drawn
/// against; it is an `Rc<RefCell<_>>` written by the paint pass exactly like the
/// stage's origin cell, which keeps painting out of the view's state.
#[derive(Default)]
pub struct FieldHit {
    pub bounds: Option<Bounds<Pixels>>,
    pub line: Option<ShapedLine>,
    pub scroll: Pixels,
}

impl FieldHit {
    /// Map a window-space point onto a caret offset, using the line this field
    /// last painted (same shaping, same scroll). `None` until the field has been
    /// painted once. Clicks above the line go to the start, below to the end.
    pub fn index_at(&self, position: Point<Pixels>) -> Option<usize> {
        let bounds = self.bounds?;
        let line = self.line.as_ref()?;
        Some(if position.y < bounds.top() {
            0
        } else if position.y > bounds.bottom() {
            usize::MAX
        } else {
            line.closest_index_for_x(position.x - bounds.left() + self.scroll)
        })
    }
}

/// The text run itself: one shaped line, its selection highlight and the caret.
/// The box around it supplies chrome (background, border, padding) so every
/// field in the app looks the same; this element supplies the text.
pub struct TextFieldElement {
    pub hit: Rc<RefCell<FieldHit>>,
    pub text: SharedString,
    pub caret: usize,
    /// Selected byte range, sorted (start < end) or `None` for a bare caret.
    pub selection: Option<(usize, usize)>,
    /// Shown in the muted color while the field is empty.
    pub placeholder: Option<SharedString>,
    pub selection_color: Hsla,
    pub caret_color: Hsla,
    pub placeholder_color: Hsla,
}

/// What the paint pass needs: the shaped line plus the quads to draw behind and
/// over it. `scroll` is how far the text is shifted left to keep the caret in
/// view on a value wider than the field.
pub struct FieldPrepaint {
    line: ShapedLine,
    placeholder: Option<ShapedLine>,
    scroll: Pixels,
    selection: Option<PaintQuad>,
    caret: Option<PaintQuad>,
}

impl IntoElement for TextFieldElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for TextFieldElement {
    type RequestLayoutState = ();
    type PrepaintState = FieldPrepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        // one line, as wide as the field: the box owns width and padding
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        window: &mut Window,
        _cx: &mut App,
    ) -> FieldPrepaint {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let run = |text: &str, color: Hsla| TextRun {
            len: text.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        // a value carrying a newline would panic the single-line shaper; one
        // byte-for-byte replacement keeps the caret offsets valid
        let text = self.text.replace(['\n', '\r'], " ");
        let text_run = run(&text, style.color);
        let shaped =
            window
                .text_system()
                .shape_line(text.clone().into(), font_size, &[text_run], None);
        let placeholder = self.placeholder.as_ref().map(|p| {
            window.text_system().shape_line(
                p.clone(),
                font_size,
                &[run(p, self.placeholder_color)],
                None,
            )
        });
        // keep the caret visible on a value wider than the field
        let caret_x = shaped.x_for_index(self.caret);
        let scroll = if caret_x > bounds.size.width {
            caret_x - bounds.size.width
        } else {
            px(0.0)
        };
        let (top, bottom) = (bounds.top(), bounds.bottom());
        let (selection, caret) = if self.placeholder.is_some() && self.text.is_empty() {
            // empty: no caret jitter over the hint, just a flat line to the
            // left of the placeholder text
            (
                None,
                Some(fill(
                    Bounds::new(point(bounds.left(), top), size(px(1.5), bottom - top)),
                    self.caret_color,
                )),
            )
        } else {
            match self.selection {
                Some((a, b)) => (
                    Some(fill(
                        Bounds::from_corners(
                            point(bounds.left() + shaped.x_for_index(a) - scroll, top),
                            point(bounds.left() + shaped.x_for_index(b) - scroll, bottom),
                        ),
                        self.selection_color,
                    )),
                    None,
                ),
                None => (
                    None,
                    Some(fill(
                        Bounds::new(
                            point(bounds.left() + caret_x - scroll, top),
                            size(px(1.5), bottom - top),
                        ),
                        self.caret_color,
                    )),
                ),
            }
        };
        FieldPrepaint {
            line: shaped,
            placeholder,
            scroll,
            selection,
            caret,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        prepaint: &mut FieldPrepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(quad) = prepaint.selection.take() {
            window.paint_quad(quad);
        }
        let origin = point(bounds.left() - prepaint.scroll, bounds.top());
        if self.text.is_empty() {
            if let Some(mark) = prepaint.placeholder.as_mut() {
                let _ = mark.paint(origin, bounds.size.height, window, cx);
            }
        } else {
            let _ = prepaint.line.paint(origin, bounds.size.height, window, cx);
        }
        if let Some(quad) = prepaint.caret.take() {
            window.paint_quad(quad);
        }
        let mut hit = self.hit.borrow_mut();
        hit.bounds = Some(bounds);
        hit.line = Some(prepaint.line.clone());
        hit.scroll = prepaint.scroll;
    }
}

#[cfg(test)]
mod tests {
    use super::{clamp_boundary, FieldKey, TextField};
    use gpui::{Keystroke, Modifiers};

    fn keystroke(key: &str, key_char: Option<&str>) -> Keystroke {
        Keystroke {
            modifiers: Modifiers::default(),
            key: key.to_string(),
            key_char: key_char.map(|s| s.to_string()),
        }
    }

    fn with_shift(mut ks: Keystroke) -> Keystroke {
        ks.modifiers.shift = true;
        ks
    }

    fn word() -> TextField {
        TextField::new("read rows")
    }

    #[test]
    fn space_types_a_space_character() {
        // some platforms report space with no key_char at all
        let mut f = TextField::new("a");
        assert_eq!(f.on_key(&keystroke("space", None)), FieldKey::Edited);
        assert_eq!(f.text, "a ");
        assert_eq!(f.caret, 2);
    }

    #[test]
    fn a_fresh_field_appends_and_reports_offsets() {
        let mut f = word();
        assert_eq!(f.caret, 9);
        assert!(!f.is_empty());
        f.insert('!');
        assert_eq!(f.text, "read rows!");
        assert_eq!(TextField::new("").is_empty(), true);
        assert_eq!(f.selection(), None);
    }

    #[test]
    fn typing_replaces_the_selection() {
        let mut f = word();
        f.select_all();
        assert_eq!(f.selection(), Some((0, 9)));
        f.insert('x');
        assert_eq!(f.text, "x");
        assert_eq!(f.selection(), None);
        assert_eq!(f.caret, 1);
    }

    #[test]
    fn backspace_deletes_the_selection_or_the_previous_char() {
        let mut f = word();
        f.backspace();
        assert_eq!(f.text, "read row");
        f.move_to(0, true);
        f.backspace();
        assert_eq!(f.text, "");
        // at the start: nothing happens, no panic
        f.backspace();
        assert_eq!(f.text, "");
    }

    #[test]
    fn arrows_move_the_caret_and_shift_extends_it() {
        let mut f = TextField::new("ab");
        assert_eq!(f.on_key(&keystroke("left", None)), FieldKey::Edited);
        assert_eq!(f.caret, 1);
        f.on_key(&with_shift(keystroke("left", None)));
        assert_eq!(f.selection(), Some((0, 1)), "shift extends from the anchor");
        // a plain arrow collapses the selection instead of moving past it
        f.on_key(&keystroke("right", None));
        assert_eq!(f.selection(), None);
        assert_eq!(f.caret, 1);
    }

    #[test]
    fn home_end_and_select_all() {
        let mut f = word();
        assert_eq!(f.on_key(&keystroke("home", None)), FieldKey::Edited);
        assert_eq!(f.caret, 0);
        f.on_key(&keystroke("end", None));
        assert_eq!(f.caret, 9);
        let mut ctrl_a = keystroke("a", Some("a"));
        ctrl_a.modifiers.control = true;
        assert_eq!(f.on_key(&ctrl_a), FieldKey::Edited);
        assert_eq!(f.selection(), Some((0, 9)));
    }

    #[test]
    fn enter_and_escape_are_the_hosts_business() {
        let mut f = word();
        assert_eq!(f.on_key(&keystroke("enter", None)), FieldKey::Submit);
        assert_eq!(f.on_key(&keystroke("escape", None)), FieldKey::Cancel);
        // control combos that are not select-all/click do not edit the text
        let mut ctrl_v = keystroke("v", Some("v"));
        ctrl_v.modifiers.control = true;
        assert_eq!(f.on_key(&ctrl_v), FieldKey::Ignored);
        assert_eq!(f.text, "read rows");
        // a non-text key with no character is ignored, not typed
        assert_eq!(f.on_key(&keystroke("f5", None)), FieldKey::Ignored);
    }

    #[test]
    fn caret_offsets_are_clamped_to_the_text() {
        assert_eq!(clamp_boundary("abc", 99), 3);
        // inside a multi-byte char snaps back to its start
        let s = "aé";
        let idx = s.char_indices().nth(1).unwrap().0;
        assert_eq!(clamp_boundary(s, idx + 1), idx);
        let mut f = TextField::new(s);
        f.move_to(999, false);
        assert_eq!(f.caret, s.len());
        f.move_to(0, false);
        assert_eq!(f.caret, 0);
    }
}
