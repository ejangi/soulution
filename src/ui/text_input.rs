use std::ops::Range;

use gpui::{
    App, AvailableSpace, Bounds, ClipboardItem, Context, CursorStyle, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable,
    GlobalElementId, KeyBinding, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PaintQuad, Pixels, Point, SharedString, Style, TextAlign, TextRun,
    UTF16Selection, UnderlineStyle, Window, WrappedLine, actions, div, fill, point, prelude::*,
    px, relative, size,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::ui::theme::Theme;

actions!(
    soulution_text_input,
    [
        Backspace,
        Delete,
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        Paste,
        Cut,
        Copy,
        Submit,
    ]
);

pub fn bind_text_input_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, Some("TextInput")),
        KeyBinding::new("delete", Delete, Some("TextInput")),
        KeyBinding::new("left", Left, Some("TextInput")),
        KeyBinding::new("right", Right, Some("TextInput")),
        KeyBinding::new("up", Up, Some("TextInput")),
        KeyBinding::new("down", Down, Some("TextInput")),
        KeyBinding::new("shift-left", SelectLeft, Some("TextInput")),
        KeyBinding::new("shift-right", SelectRight, Some("TextInput")),
        KeyBinding::new("secondary-a", SelectAll, Some("TextInput")),
        KeyBinding::new("secondary-v", Paste, Some("TextInput")),
        KeyBinding::new("secondary-c", Copy, Some("TextInput")),
        KeyBinding::new("secondary-x", Cut, Some("TextInput")),
        KeyBinding::new("home", Home, Some("TextInput")),
        KeyBinding::new("end", End, Some("TextInput")),
        KeyBinding::new("enter", Submit, Some("TextInput")),
    ]);
}

#[derive(Debug, Clone)]
pub enum TextInputEvent {
    Changed(String),
    Submitted(String),
    BackspaceEmpty,
}

pub struct TextInput {
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Option<WrappedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    last_line_height: Pixels,
    is_selecting: bool,
    large: bool,
}

impl EventEmitter<TextInputEvent> for TextInput {}

impl TextInput {
    pub fn new(
        cx: &mut Context<Self>,
        initial: impl Into<String>,
        placeholder: impl Into<String>,
    ) -> Self {
        let initial_str = initial.into();
        let len = initial_str.len();
        Self {
            focus_handle: cx.focus_handle(),
            content: initial_str.into(),
            placeholder: placeholder.into().into(),
            selected_range: len..len,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            last_line_height: px(20.),
            is_selecting: false,
            large: false,
        }
    }

    pub fn with_large(mut self, large: bool) -> Self {
        self.large = large;
        self.last_line_height = if large { px(26.) } else { px(20.) };
        self
    }

    pub fn text(&self) -> &str {
        self.content.as_ref()
    }

    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        let next = text.into();
        let len = next.len();
        self.content = next.into();
        self.selected_range = len..len;
        self.selection_reversed = false;
        self.marked_range = None;
        cx.notify();
    }

    pub fn set_placeholder(&mut self, placeholder: impl Into<String>, cx: &mut Context<Self>) {
        self.placeholder = placeholder.into().into();
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.set_text("", cx);
    }

    pub fn last_bounds(&self) -> Option<Bounds<Pixels>> {
        self.last_bounds
    }

    /// Screen-space bounds of the active cursor line (falls back to the text box bounds).
    pub fn cursor_bounds(&self) -> Option<Bounds<Pixels>> {
        let bounds = self.last_bounds?;
        if self.content.is_empty() {
            return Some(Bounds::new(
                bounds.origin,
                size(bounds.size.width, self.last_line_height),
            ));
        }
        if let Some(layout) = self.last_layout.as_ref()
            && let Some(pos) = layout.position_for_index(self.cursor_offset(), self.last_line_height)
        {
            return Some(Bounds::new(
                bounds.origin + point(px(0.), pos.y),
                size(bounds.size.width, self.last_line_height),
            ));
        }
        Some(bounds)
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), cx);
        } else {
            self.move_to(self.selected_range.start, cx);
        }
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), cx);
        } else {
            self.move_to(self.selected_range.end, cx);
        }
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        let Some(layout) = self.last_layout.as_ref() else {
            return;
        };
        if self.content.is_empty() {
            return;
        }
        let line_height = self.last_line_height;
        if let Some(pos) = layout.position_for_index(self.cursor_offset(), line_height) {
            if pos.y >= line_height {
                let target = point(pos.x, pos.y - line_height + px(1.));
                let idx = match layout.closest_index_for_position(target, line_height) {
                    Ok(i) | Err(i) => i,
                };
                self.move_to(idx, cx);
            } else {
                self.move_to(0, cx);
            }
        }
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        let Some(layout) = self.last_layout.as_ref() else {
            return;
        };
        if self.content.is_empty() {
            return;
        }
        let line_height = self.last_line_height;
        let max_y = line_height * layout.wrap_boundaries.len() as f32;
        if let Some(pos) = layout.position_for_index(self.cursor_offset(), line_height) {
            if pos.y + line_height <= max_y + px(1.) {
                let target = point(pos.x, pos.y + line_height + px(1.));
                let idx = match layout.closest_index_for_position(target, line_height) {
                    Ok(i) | Err(i) => i,
                };
                self.move_to(idx, cx);
            } else {
                self.move_to(self.content.len(), cx);
            }
        }
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
        self.select_to(self.content.len(), cx);
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.content.is_empty() && self.selected_range.is_empty() {
            cx.emit(TextInputEvent::BackspaceEmpty);
            return;
        }
        if self.selected_range.is_empty() {
            self.select_to(self.previous_boundary(self.cursor_offset()), cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.next_boundary(self.cursor_offset()), cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn submit(&mut self, _: &Submit, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(TextInputEvent::Submitted(self.content.to_string()));
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let single_line = text.replace(['\r', '\n'], " ");
            self.replace_text_in_range(None, &single_line, window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle);
        self.is_selecting = true;
        if event.modifiers.shift {
            self.select_to(self.index_for_mouse_position(event.position), cx);
        } else {
            self.move_to(self.index_for_mouse_position(event.position), cx);
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_selecting {
            self.select_to(self.index_for_mouse_position(event.position), cx);
        }
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let clamped = offset.min(self.content.len());
        self.selected_range = clamped..clamped;
        self.selection_reversed = false;
        cx.notify();
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }
        let (Some(bounds), Some(line)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
        else {
            return 0;
        };
        if position.y < bounds.top() {
            return 0;
        }
        if position.y > bounds.bottom() {
            return self.content.len();
        }
        let local = point(
            (position.x - bounds.left()).max(px(0.)),
            (position.y - bounds.top()).max(px(0.)),
        );
        match line.closest_index_for_position(local, self.last_line_height) {
            Ok(idx) | Err(idx) => idx.min(self.content.len()),
        }
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let clamped = offset.min(self.content.len());
        if self.selection_reversed {
            self.selected_range.start = clamped;
        } else {
            self.selected_range.end = clamped;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        cx.notify();
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;
        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }
        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;
        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }
        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(idx, _)| (idx < offset).then_some(idx))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.content.len())
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked_range = None;
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sanitized = new_text.replace(['\r', '\n'], " ");
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        let next = format!(
            "{}{}{}",
            &self.content[0..range.start],
            sanitized,
            &self.content[range.end..]
        );
        self.content = next.clone().into();
        let new_cursor = range.start + sanitized.len();
        self.selected_range = new_cursor..new_cursor;
        self.selection_reversed = false;
        self.marked_range.take();
        cx.emit(TextInputEvent::Changed(next));
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sanitized = new_text.replace(['\r', '\n'], " ");
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        let next = format!(
            "{}{}{}",
            &self.content[0..range.start],
            sanitized,
            &self.content[range.end..]
        );
        self.content = next.clone().into();
        if !sanitized.is_empty() {
            self.marked_range = Some(range.start..range.start + sanitized.len());
        } else {
            self.marked_range = None;
        }
        self.selected_range = new_selected_range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .map(|new_range| new_range.start + range.start..new_range.end + range.end)
            .unwrap_or_else(|| range.start + sanitized.len()..range.start + sanitized.len());

        cx.emit(TextInputEvent::Changed(next));
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let last_layout = self.last_layout.as_ref()?;
        let line_height = self.last_line_height;
        let range = self.range_from_utf16(&range_utf16);
        let start = last_layout
            .position_for_index(range.start, line_height)
            .unwrap_or_else(|| point(px(0.), px(0.)));
        let end = last_layout
            .position_for_index(range.end, line_height)
            .unwrap_or(start);
        Some(Bounds::from_corners(
            bounds.origin + start,
            bounds.origin + point(end.x, end.y + line_height),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let line_point = self.last_bounds?.localize(&point)?;
        let last_layout = self.last_layout.as_ref()?;
        if last_layout.text != self.content {
            return None;
        }
        let utf8_index = match last_layout
            .closest_index_for_position(line_point, self.last_line_height)
        {
            Ok(i) | Err(i) => i,
        };
        Some(self.offset_to_utf16(utf8_index))
    }
}

struct TextElement {
    input: Entity<TextInput>,
    theme: Theme,
}

struct PrepaintState {
    line: Option<WrappedLine>,
    line_height: Pixels,
    cursor: Option<PaintQuad>,
    selections: Vec<PaintQuad>,
}

fn shape_wrapped_display(
    input: &TextInput,
    theme: Theme,
    text_style: &gpui::TextStyle,
    font_size: Pixels,
    wrap_width: Option<Pixels>,
    window: &Window,
) -> Option<WrappedLine> {
    let (display_text, text_color) = if input.content.is_empty() {
        (input.placeholder.clone(), theme.text_muted)
    } else {
        (input.content.clone(), theme.text_primary)
    };

    if display_text.is_empty() {
        return None;
    }

    let run = TextRun {
        len: display_text.len(),
        font: text_style.font(),
        color: text_color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };

    let runs = if !input.content.is_empty()
        && let Some(marked_range) = input.marked_range.as_ref()
    {
        vec![
            TextRun {
                len: marked_range.start,
                ..run.clone()
            },
            TextRun {
                len: marked_range.end - marked_range.start,
                underline: Some(UnderlineStyle {
                    color: Some(run.color),
                    thickness: px(1.0),
                    wavy: false,
                }),
                ..run.clone()
            },
            TextRun {
                len: display_text.len().saturating_sub(marked_range.end),
                ..run
            },
        ]
        .into_iter()
        .filter(|r| r.len > 0)
        .collect()
    } else {
        vec![run]
    };

    window
        .text_system()
        .shape_text(display_text, font_size, &runs, wrap_width, None)
        .ok()
        .and_then(|mut lines| lines.drain(..).next())
}

impl IntoElement for TextElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();

        // Capture text style & metrics while inside TextInput's styled div scope;
        // the measure callback executes later during Taffy layout outside that scope.
        let text_style = window.text_style();
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        let line_height = text_style
            .line_height
            .to_pixels(font_size.into(), window.rem_size());

        let input_entity = self.input.clone();
        let theme = self.theme;
        let layout_id = window.request_measured_layout(
            style,
            move |known_dimensions, available_space, window, cx| {
                let wrap_width = known_dimensions
                    .width
                    .or(match available_space.width {
                        AvailableSpace::Definite(w) => Some(w),
                        _ => None,
                    })
                    .map(|w| w.max(px(1.)));

                let input = input_entity.read(cx);
                let (measured_width, line_count) = shape_wrapped_display(
                    input,
                    theme,
                    &text_style,
                    font_size,
                    wrap_width,
                    window,
                )
                .map(|wrapped| (wrapped.width(), wrapped.wrap_boundaries.len() + 1))
                .unwrap_or((px(0.), 1));

                let width = wrap_width.unwrap_or(measured_width);
                let height = line_height * line_count.max(1) as f32;
                size(width, height)
            },
        );
        let _ = cx;
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let selected_range = input.selected_range.clone();
        let cursor = input.cursor_offset();
        let is_empty = input.content.is_empty();
        let text_style = window.text_style();
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        let line_height = text_style
            .line_height
            .to_pixels(font_size.into(), window.rem_size());
        let wrap_width = Some(bounds.size.width.max(px(1.)));

        let line = shape_wrapped_display(input, self.theme, &text_style, font_size, wrap_width, window);

        let (selections, cursor_quad) = if selected_range.is_empty() || is_empty {
            let cursor_pos = if is_empty {
                point(px(0.), px(0.))
            } else {
                line.as_ref()
                    .and_then(|l| l.position_for_index(cursor, line_height))
                    .unwrap_or_else(|| point(px(0.), px(0.)))
            };
            let cursor_x = cursor_pos.x.min((bounds.size.width - px(2.)).max(px(0.)));
            (
                Vec::new(),
                Some(fill(
                    Bounds::new(
                        bounds.origin + point(cursor_x, cursor_pos.y),
                        size(px(2.), line_height),
                    ),
                    self.theme.brand_primary,
                )),
            )
        } else if let Some(wrapped) = line.as_ref() {
            let start_pos = wrapped
                .position_for_index(selected_range.start, line_height)
                .unwrap_or_else(|| point(px(0.), px(0.)));
            let end_pos = wrapped
                .position_for_index(selected_range.end, line_height)
                .unwrap_or(start_pos);

            let start_row = (start_pos.y / line_height).floor().max(0.) as usize;
            let end_row = (end_pos.y / line_height).floor().max(0.) as usize;

            let mut quads = Vec::new();
            for row in start_row..=end_row {
                let left_x = if row == start_row {
                    start_pos.x
                } else {
                    px(0.)
                };
                let right_x = if row == end_row {
                    end_pos.x
                } else {
                    bounds.size.width
                };
                let row_top = bounds.top() + line_height * row as f32;
                quads.push(fill(
                    Bounds::from_corners(
                        point(bounds.left() + left_x, row_top),
                        point(bounds.left() + right_x, row_top + line_height),
                    ),
                    self.theme.selection,
                ));
            }
            (quads, None)
        } else {
            (Vec::new(), None)
        };

        PrepaintState {
            line,
            line_height,
            cursor: cursor_quad,
            selections,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        for selection in prepaint.selections.drain(..) {
            window.paint_quad(selection);
        }

        let line_height = prepaint.line_height;
        let painted_line = prepaint.line.take();
        if let Some(ref line) = painted_line {
            let _ = line.paint(
                bounds.origin,
                line_height,
                TextAlign::Left,
                Some(bounds),
                window,
                cx,
            );
        }

        if focus_handle.is_focused(window)
            && let Some(cursor) = prepaint.cursor.take()
        {
            window.paint_quad(cursor);
        }

        self.input.update(cx, |input, _cx| {
            input.last_layout = painted_line;
            input.last_bounds = Some(bounds);
            input.last_line_height = line_height;
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::from_appearance(window.appearance());
        let focused = self.focus_handle.is_focused(window);
        let border_color = if focused {
            theme.brand_border
        } else {
            theme.border
        };

        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .key_context("TextInput")
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .px_3()
            .py(if self.large { px(12.) } else { px(8.) })
            .rounded(px(6.))
            .bg(theme.bg_input)
            .border_1()
            .border_color(border_color)
            .text_size(if self.large { px(18.) } else { px(14.) })
            .line_height(if self.large { px(26.) } else { px(20.) })
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::submit))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .child(TextElement {
                input: cx.entity().clone(),
                theme,
            })
    }
}
