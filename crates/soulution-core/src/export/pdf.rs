use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref, Str};

use crate::model::{Problem, Solution};

const PAGE_W: f32 = 595.28; // A4 width in pt
const PAGE_H: f32 = 841.89; // A4 height in pt
const MARGIN_X: f32 = 48.0;
const MARGIN_TOP: f32 = 48.0;
const MARGIN_BOTTOM: f32 = 58.0;
const CONTENT_W: f32 = PAGE_W - 2.0 * MARGIN_X;

const FONT_REGULAR: Name = Name(b"F1");
const FONT_BOLD: Name = Name(b"F2");
const FONT_ITALIC: Name = Name(b"F3");

#[derive(Clone, Copy)]
struct Rgb(f32, f32, f32);

const BRAND_BLUE: Rgb = Rgb(0.0, 0.522, 1.0); // #0085FF
const BRAND_TINT: Rgb = Rgb(0.929, 0.965, 1.0); // #EDF6FF
const BRAND_BORDER: Rgb = Rgb(0.75, 0.87, 1.0);
const TEXT_PRIMARY: Rgb = Rgb(0.14, 0.19, 0.24); // #24303D
const TEXT_SECONDARY: Rgb = Rgb(0.32, 0.39, 0.46); // #526375
const TEXT_MUTED: Rgb = Rgb(0.54, 0.60, 0.66); // #8A99A8
const BORDER_LIGHT: Rgb = Rgb(0.86, 0.89, 0.92); // #DCE3EB
const HEADER_GREY: Rgb = Rgb(0.955, 0.965, 0.976); // #F4F6F9
const SUCCESS_GREEN: Rgb = Rgb(0.118, 0.62, 0.353); // #1E9E5A
const DANGER_RED: Rgb = Rgb(0.85, 0.22, 0.19); // #D93830
const WHITE: Rgb = Rgb(1.0, 1.0, 1.0);

#[derive(Clone, Copy)]
enum FontStyle {
    Regular,
    Bold,
    Italic,
}

impl FontStyle {
    fn name(self) -> Name<'static> {
        match self {
            FontStyle::Regular => FONT_REGULAR,
            FontStyle::Bold => FONT_BOLD,
            FontStyle::Italic => FONT_ITALIC,
        }
    }
}

struct PageBuilder {
    pages: Vec<Content>,
    current: Content,
    cursor_y: f32,
}

impl PageBuilder {
    fn new() -> Self {
        let mut builder = Self {
            pages: Vec::new(),
            current: Content::new(),
            cursor_y: PAGE_H - MARGIN_TOP,
        };
        builder.draw_top_accent_bar();
        builder
    }

    fn draw_top_accent_bar(&mut self) {
        self.fill_rect(0.0, PAGE_H - 5.0, PAGE_W, 5.0, BRAND_BLUE);
    }

    fn new_page(&mut self) {
        let finished = std::mem::replace(&mut self.current, Content::new());
        self.pages.push(finished);
        self.cursor_y = PAGE_H - MARGIN_TOP;
        self.draw_top_accent_bar();
    }

    fn ensure_space(&mut self, needed_height: f32) {
        if self.cursor_y - needed_height < MARGIN_BOTTOM {
            self.new_page();
        }
    }

    fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgb) {
        self.current.save_state();
        self.current.set_fill_rgb(color.0, color.1, color.2);
        self.current.rect(x, y, w, h);
        self.current.fill_nonzero();
        self.current.restore_state();
    }

    fn stroke_rect(&mut self, x: f32, y: f32, w: f32, h: f32, width: f32, color: Rgb) {
        self.current.save_state();
        self.current.set_stroke_rgb(color.0, color.1, color.2);
        self.current.set_line_width(width);
        self.current.rect(x, y, w, h);
        self.current.stroke();
        self.current.restore_state();
    }

    fn draw_line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, color: Rgb) {
        self.current.save_state();
        self.current.set_stroke_rgb(color.0, color.1, color.2);
        self.current.set_line_width(width);
        self.current.move_to(x1, y1);
        self.current.line_to(x2, y2);
        self.current.stroke();
        self.current.restore_state();
    }

    fn draw_text(
        &mut self,
        x: f32,
        baseline_y: f32,
        text: &str,
        font: FontStyle,
        size: f32,
        color: Rgb,
    ) {
        let encoded = encode_winansi(text);
        self.current.save_state();
        self.current.set_fill_rgb(color.0, color.1, color.2);
        self.current.begin_text();
        self.current.set_font(font.name(), size);
        self.current.next_line(x, baseline_y);
        self.current.show(Str(&encoded));
        self.current.end_text();
        self.current.restore_state();
    }

    fn draw_text_right(
        &mut self,
        right_x: f32,
        baseline_y: f32,
        text: &str,
        font: FontStyle,
        size: f32,
        color: Rgb,
    ) {
        let w = measure_text_width(text, size, matches!(font, FontStyle::Bold));
        self.draw_text(right_x - w, baseline_y, text, font, size, color);
    }

    fn draw_section_heading(&mut self, title: &str) {
        self.ensure_space(34.0);
        let baseline = self.cursor_y - 13.0;
        self.draw_text(MARGIN_X, baseline, title, FontStyle::Bold, 13.0, TEXT_PRIMARY);
        self.draw_line(
            MARGIN_X,
            baseline - 5.0,
            MARGIN_X + 32.0,
            baseline - 5.0,
            2.0,
            BRAND_BLUE,
        );
        self.cursor_y = baseline - 18.0;
    }

    fn finish_pages(mut self, title: &str) -> Vec<Vec<u8>> {
        self.pages.push(self.current);
        let total = self.pages.len();
        let mut streams = Vec::with_capacity(total);

        for (idx, mut content) in self.pages.into_iter().enumerate() {
            // Footer line & page number
            content.save_state();
            content.set_stroke_rgb(BORDER_LIGHT.0, BORDER_LIGHT.1, BORDER_LIGHT.2);
            content.set_line_width(0.6);
            content.move_to(MARGIN_X, 38.0);
            content.line_to(PAGE_W - MARGIN_X, 38.0);
            content.stroke();
            content.restore_state();

            let left_footer = truncate_for_width(
                &format!("Soulution  |  {title}"),
                CONTENT_W - 80.0,
                8.5,
                false,
            );
            let left_bytes = encode_winansi(&left_footer);
            content.save_state();
            content.set_fill_rgb(TEXT_MUTED.0, TEXT_MUTED.1, TEXT_MUTED.2);
            content.begin_text();
            content.set_font(FONT_REGULAR, 8.5);
            content.next_line(MARGIN_X, 24.0);
            content.show(Str(&left_bytes));
            content.end_text();
            content.restore_state();

            let page_label = format!("Page {} of {}", idx + 1, total);
            let label_w = measure_text_width(&page_label, 8.5, false);
            let page_bytes = encode_winansi(&page_label);
            content.save_state();
            content.set_fill_rgb(TEXT_MUTED.0, TEXT_MUTED.1, TEXT_MUTED.2);
            content.begin_text();
            content.set_font(FONT_REGULAR, 8.5);
            content.next_line(PAGE_W - MARGIN_X - label_w, 24.0);
            content.show(Str(&page_bytes));
            content.end_text();
            content.restore_state();

            streams.push(content.finish().to_vec());
        }
        streams
    }
}

/// Render a Soulution problem into a clean, multi-page A4 PDF byte buffer.
pub fn render_pdf_bytes(problem: &Problem) -> Vec<u8> {
    let mut pb = PageBuilder::new();
    let title = problem.display_title();

    // Header eyebrow & status badge
    let eyebrow_y = pb.cursor_y - 10.0;
    pb.draw_text(
        MARGIN_X,
        eyebrow_y,
        "SOULUTION  ·  STRUCTURED PROBLEM SOLVING",
        FontStyle::Bold,
        8.5,
        BRAND_BLUE,
    );
    let (status_text, status_color) = if problem.is_solved() {
        ("SOLVED", SUCCESS_GREEN)
    } else {
        ("IN PROGRESS", TEXT_MUTED)
    };
    pb.draw_text_right(
        PAGE_W - MARGIN_X,
        eyebrow_y,
        status_text,
        FontStyle::Bold,
        8.5,
        status_color,
    );
    pb.cursor_y = eyebrow_y - 14.0;

    // Problem Title (20pt bold, wrapped)
    let title_lines = wrap_text(title, CONTENT_W, 20.0, true);
    let title_leading = 25.0;
    for line in &title_lines {
        pb.cursor_y -= title_leading;
        pb.draw_text(
            MARGIN_X,
            pb.cursor_y + 5.0,
            line,
            FontStyle::Bold,
            20.0,
            TEXT_PRIMARY,
        );
    }
    pb.cursor_y -= 6.0;

    // Timestamps metadata line
    let mut meta_parts = vec![
        format!("Created {}", problem.created_at.format("%b %d, %Y")),
        format!("Updated {}", problem.updated_at.format("%b %d, %Y")),
    ];
    if let Some(solved_at) = problem.solved_at {
        meta_parts.push(format!("Solved {}", solved_at.format("%b %d, %Y")));
    }
    let meta_line = meta_parts.join("   ·   ");
    pb.cursor_y -= 12.0;
    pb.draw_text(
        MARGIN_X,
        pb.cursor_y,
        &meta_line,
        FontStyle::Regular,
        9.0,
        TEXT_MUTED,
    );

    // Header divider
    pb.cursor_y -= 12.0;
    pb.draw_line(
        MARGIN_X,
        pb.cursor_y,
        PAGE_W - MARGIN_X,
        pb.cursor_y,
        0.8,
        BORDER_LIGHT,
    );
    pb.cursor_y -= 20.0;

    // Chosen Solution callout card
    if let Some(chosen) = problem
        .chosen_solution
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let pad_x = 16.0;
        let pad_y = 12.0;
        let inner_w = CONTENT_W - pad_x * 2.0 - 4.0;
        let lines = wrap_text(chosen, inner_w, 12.5, true);
        let leading = 17.0;
        let box_h = pad_y * 2.0 + 14.0 + (lines.len() as f32) * leading;

        pb.ensure_space(box_h + 18.0);
        let box_bottom = pb.cursor_y - box_h;

        pb.fill_rect(MARGIN_X, box_bottom, CONTENT_W, box_h, BRAND_TINT);
        pb.stroke_rect(MARGIN_X, box_bottom, CONTENT_W, box_h, 0.75, BRAND_BORDER);
        pb.fill_rect(MARGIN_X, box_bottom, 3.5, box_h, BRAND_BLUE);

        let mut text_y = pb.cursor_y - pad_y - 9.0;
        pb.draw_text(
            MARGIN_X + pad_x + 2.0,
            text_y,
            "CHOSEN SOLUTION",
            FontStyle::Bold,
            8.5,
            BRAND_BLUE,
        );
        text_y -= 17.0;
        for line in &lines {
            pb.draw_text(
                MARGIN_X + pad_x + 2.0,
                text_y,
                line,
                FontStyle::Bold,
                12.5,
                TEXT_PRIMARY,
            );
            text_y -= leading;
        }
        pb.cursor_y = box_bottom - 22.0;
    }

    // Action Plan section
    if !problem.plan.is_empty() {
        pb.draw_section_heading("Action Plan");
        let num_gutter = 22.0;
        let step_w = CONTENT_W - num_gutter;
        let leading = 15.0;

        for (idx, step) in problem.plan.iter().enumerate() {
            let lines = wrap_text(step, step_w, 10.5, false);
            let item_h = (lines.len() as f32) * leading + 6.0;
            pb.ensure_space(item_h);

            let first_baseline = pb.cursor_y - 11.0;
            pb.draw_text(
                MARGIN_X,
                first_baseline,
                &format!("{}.", idx + 1),
                FontStyle::Bold,
                10.5,
                BRAND_BLUE,
            );

            let mut y = first_baseline;
            for line in &lines {
                pb.draw_text(
                    MARGIN_X + num_gutter,
                    y,
                    line,
                    FontStyle::Regular,
                    10.5,
                    TEXT_PRIMARY,
                );
                y -= leading;
            }
            pb.cursor_y -= item_h;
        }
        pb.cursor_y -= 12.0;
    }

    // Evaluated Solutions comparison section
    if !problem.solutions.is_empty() {
        pb.draw_section_heading("Solutions Evaluated");
        for (idx, solution) in problem.solutions.iter().enumerate() {
            let is_chosen = problem.chosen_solution.as_deref() == Some(solution.title.as_str());
            draw_solution_card(&mut pb, idx + 1, solution, is_chosen);
        }
    }

    // Assemble PDF document
    let page_streams = pb.finish_pages(title);
    assemble_pdf(&page_streams)
}

fn draw_solution_card(pb: &mut PageBuilder, number: usize, solution: &Solution, is_chosen: bool) {
    let col_w = CONTENT_W / 2.0;
    let cell_pad_x = 12.0;
    let cell_pad_y = 9.0;
    let bullet_gutter = 12.0;
    let item_text_w = col_w - cell_pad_x * 2.0 - bullet_gutter;
    let item_leading = 13.5;

    let title_max_w = if is_chosen {
        CONTENT_W - 92.0
    } else {
        CONTENT_W - 24.0
    };
    let title_lines = wrap_text(&format!("{number}. {}", solution.title), title_max_w, 11.0, true);
    let title_bar_h = 16.0 + (title_lines.len() as f32) * 15.0;
    let table_header_h = 22.0;

    let pros_wrapped: Vec<Vec<String>> = solution
        .pros
        .iter()
        .map(|p| wrap_text(p, item_text_w, 9.5, false))
        .collect();
    let cons_wrapped: Vec<Vec<String>> = solution
        .cons
        .iter()
        .map(|c| wrap_text(c, item_text_w, 9.5, false))
        .collect();

    let pros_body_h = measure_bullet_column_height(&pros_wrapped, item_leading, cell_pad_y);
    let cons_body_h = measure_bullet_column_height(&cons_wrapped, item_leading, cell_pad_y);
    let body_h = pros_body_h.max(cons_body_h);
    let total_card_h = title_bar_h + table_header_h + body_h;

    pb.ensure_space(total_card_h + 14.0);

    let card_top = pb.cursor_y;
    let card_bottom = card_top - total_card_h;
    let title_bottom = card_top - title_bar_h;
    let header_bottom = title_bottom - table_header_h;

    // Card background
    pb.fill_rect(MARGIN_X, card_bottom, CONTENT_W, total_card_h, WHITE);

    // Title bar fill
    pb.fill_rect(
        MARGIN_X,
        title_bottom,
        CONTENT_W,
        title_bar_h,
        if is_chosen { BRAND_TINT } else { WHITE },
    );

    let mut title_y = card_top - 18.0;
    for line in &title_lines {
        pb.draw_text(
            MARGIN_X + cell_pad_x,
            title_y,
            line,
            FontStyle::Bold,
            11.0,
            TEXT_PRIMARY,
        );
        title_y -= 15.0;
    }
    if is_chosen {
        pb.draw_text_right(
            MARGIN_X + CONTENT_W - cell_pad_x,
            card_top - 18.0,
            "SELECTED",
            FontStyle::Bold,
            8.5,
            BRAND_BLUE,
        );
    }

    // Table header bar (single neutral grey background, green Pros & red Cons text)
    pb.fill_rect(MARGIN_X, header_bottom, CONTENT_W, table_header_h, HEADER_GREY);
    pb.draw_line(
        MARGIN_X,
        title_bottom,
        MARGIN_X + CONTENT_W,
        title_bottom,
        0.6,
        BORDER_LIGHT,
    );
    pb.draw_line(
        MARGIN_X,
        header_bottom,
        MARGIN_X + CONTENT_W,
        header_bottom,
        0.6,
        BORDER_LIGHT,
    );

    let header_text_y = header_bottom + 7.5;
    pb.draw_text(
        MARGIN_X + cell_pad_x,
        header_text_y,
        &format!("Pros ({})", solution.pros.len()),
        FontStyle::Bold,
        9.5,
        SUCCESS_GREEN,
    );
    pb.draw_text(
        MARGIN_X + col_w + cell_pad_x,
        header_text_y,
        &format!("Cons ({})", solution.cons.len()),
        FontStyle::Bold,
        9.5,
        DANGER_RED,
    );

    // Vertical column divider
    pb.draw_line(
        MARGIN_X + col_w,
        card_bottom,
        MARGIN_X + col_w,
        title_bottom,
        0.6,
        BORDER_LIGHT,
    );

    // Render Pros column
    draw_bullet_column(
        pb,
        MARGIN_X + cell_pad_x,
        header_bottom - cell_pad_y,
        &pros_wrapped,
        "+",
        SUCCESS_GREEN,
        bullet_gutter,
        item_leading,
    );

    // Render Cons column
    draw_bullet_column(
        pb,
        MARGIN_X + col_w + cell_pad_x,
        header_bottom - cell_pad_y,
        &cons_wrapped,
        "-",
        DANGER_RED,
        bullet_gutter,
        item_leading,
    );

    // Outer card border
    pb.stroke_rect(
        MARGIN_X,
        card_bottom,
        CONTENT_W,
        total_card_h,
        if is_chosen { 1.1 } else { 0.7 },
        if is_chosen { BRAND_BLUE } else { BORDER_LIGHT },
    );

    pb.cursor_y = card_bottom - 14.0;
}

fn measure_bullet_column_height(items: &[Vec<String>], leading: f32, pad_y: f32) -> f32 {
    if items.is_empty() {
        return pad_y * 2.0 + leading;
    }
    let lines_total: usize = items.iter().map(|l| l.len().max(1)).sum();
    let gaps = items.len().saturating_sub(1) as f32 * 4.5;
    pad_y * 2.0 + (lines_total as f32) * leading + gaps
}

#[allow(clippy::too_many_arguments)]
fn draw_bullet_column(
    pb: &mut PageBuilder,
    x: f32,
    start_top_y: f32,
    items: &[Vec<String>],
    marker: &str,
    marker_color: Rgb,
    gutter: f32,
    leading: f32,
) {
    if items.is_empty() {
        pb.draw_text(
            x,
            start_top_y - 9.5,
            "None listed",
            FontStyle::Italic,
            9.0,
            TEXT_MUTED,
        );
        return;
    }

    let mut y = start_top_y - 9.5;
    for item_lines in items {
        pb.draw_text(x, y, marker, FontStyle::Bold, 9.5, marker_color);
        for (line_idx, line) in item_lines.iter().enumerate() {
            if line_idx > 0 {
                y -= leading;
            }
            pb.draw_text(x + gutter, y, line, FontStyle::Regular, 9.5, TEXT_SECONDARY);
        }
        y -= leading + 4.5;
    }
}

fn assemble_pdf(page_streams: &[Vec<u8>]) -> Vec<u8> {
    let mut alloc = Ref::new(1);
    let catalog_id = alloc.bump();
    let page_tree_id = alloc.bump();
    let font_regular_id = alloc.bump();
    let font_bold_id = alloc.bump();
    let font_italic_id = alloc.bump();

    let mut page_ids = Vec::with_capacity(page_streams.len());
    let mut content_ids = Vec::with_capacity(page_streams.len());
    for _ in page_streams {
        page_ids.push(alloc.bump());
        content_ids.push(alloc.bump());
    }

    let mut pdf = Pdf::new();
    pdf.catalog(catalog_id).pages(page_tree_id);
    pdf.pages(page_tree_id)
        .kids(page_ids.iter().copied())
        .count(page_ids.len() as i32);

    // Base14 Helvetica fonts with WinAnsiEncoding
    let mut f1 = pdf.type1_font(font_regular_id);
    f1.base_font(Name(b"Helvetica"));
    f1.encoding_predefined(Name(b"WinAnsiEncoding"));
    f1.finish();

    let mut f2 = pdf.type1_font(font_bold_id);
    f2.base_font(Name(b"Helvetica-Bold"));
    f2.encoding_predefined(Name(b"WinAnsiEncoding"));
    f2.finish();

    let mut f3 = pdf.type1_font(font_italic_id);
    f3.base_font(Name(b"Helvetica-Oblique"));
    f3.encoding_predefined(Name(b"WinAnsiEncoding"));
    f3.finish();

    for ((&page_id, &content_id), stream) in page_ids
        .iter()
        .zip(content_ids.iter())
        .zip(page_streams.iter())
    {
        let mut page = pdf.page(page_id);
        page.media_box(Rect::new(0.0, 0.0, PAGE_W, PAGE_H));
        page.parent(page_tree_id);
        page.contents(content_id);
        let mut resources = page.resources();
        let mut fonts = resources.fonts();
        fonts.pair(FONT_REGULAR, font_regular_id);
        fonts.pair(FONT_BOLD, font_bold_id);
        fonts.pair(FONT_ITALIC, font_italic_id);
        fonts.finish();
        resources.finish();
        page.finish();

        pdf.stream(content_id, stream);
    }

    pdf.finish()
}

/// Approximate proportional Helvetica glyph width (in em units) for reliable word wrapping.
fn char_width_em(ch: char, bold: bool) -> f32 {
    let base = match ch {
        ' ' => 0.278,
        'i' | 'l' | '!' | '|' | '.' | ',' | ':' | ';' | '\'' | '`' => 0.278,
        'j' | 'I' | '[' | ']' | '(' | ')' | '{' | '}' | '/' | '\\' | 't' | 'f' | 'r' => 0.333,
        '"' | '-' | '*' | '·' => 0.36,
        's' | 'c' | 'z' | 'v' | 'x' | 'y' | 'k' | 'J' | 'L' => 0.50,
        'a' | 'b' | 'd' | 'e' | 'g' | 'h' | 'n' | 'o' | 'p' | 'q' | 'u' | '0'..='9' => 0.556,
        'w' | 'm' | 'A' | 'B' | 'C' | 'D' | 'E' | 'F' | 'G' | 'H' | 'K' | 'N' | 'O' | 'P' | 'Q'
        | 'R' | 'S' | 'T' | 'U' | 'V' | 'X' | 'Y' | 'Z' => 0.722,
        'W' | 'M' | '@' | '%' | '—' => 0.889,
        _ => 0.56,
    };
    if bold { base * 1.05 } else { base }
}

fn measure_text_width(text: &str, font_size: f32, bold: bool) -> f32 {
    text.chars().map(|c| char_width_em(c, bold)).sum::<f32>() * font_size
}

fn wrap_text(text: &str, max_width: f32, font_size: f32, bold: bool) -> Vec<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return vec![String::new()];
    }

    let mut lines = Vec::new();
    let mut current = String::new();

    for word in trimmed.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_string()
        } else {
            format!("{current} {word}")
        };

        if measure_text_width(&candidate, font_size, bold) <= max_width {
            current = candidate;
        } else if current.is_empty() {
            // Word itself is wider than the line: break character by character.
            let mut chunk = String::new();
            for ch in word.chars() {
                let mut test = chunk.clone();
                test.push(ch);
                if measure_text_width(&test, font_size, bold) > max_width && !chunk.is_empty() {
                    lines.push(chunk);
                    chunk = ch.to_string();
                } else {
                    chunk = test;
                }
            }
            current = chunk;
        } else {
            lines.push(current);
            current = word.to_string();
        }
    }

    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn truncate_for_width(text: &str, max_width: f32, font_size: f32, bold: bool) -> String {
    if measure_text_width(text, font_size, bold) <= max_width {
        return text.to_string();
    }
    let ellipsis = "...";
    let ellipsis_w = measure_text_width(ellipsis, font_size, bold);
    let mut out = String::new();
    for ch in text.chars() {
        let mut test = out.clone();
        test.push(ch);
        if measure_text_width(&test, font_size, bold) + ellipsis_w > max_width {
            break;
        }
        out = test;
    }
    out.push_str(ellipsis);
    out
}

/// Encode Unicode text to Windows-1252 (`WinAnsiEncoding`) bytes for PDF Base14 fonts.
fn encode_winansi(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for ch in text.chars() {
        let code = ch as u32;
        if (0x20..=0x7E).contains(&code) || (0xA0..=0xFF).contains(&code) {
            out.push(code as u8);
        } else {
            match ch {
                '€' => out.push(0x80),
                '‚' => out.push(0x82),
                'ƒ' => out.push(0x83),
                '„' => out.push(0x84),
                '…' => out.push(0x85),
                '†' => out.push(0x86),
                '‡' => out.push(0x87),
                'ˆ' => out.push(0x88),
                '‰' => out.push(0x89),
                'Š' => out.push(0x8A),
                '‹' => out.push(0x8B),
                'Œ' => out.push(0x8C),
                'Ž' => out.push(0x8E),
                '‘' => out.push(0x91),
                '’' => out.push(0x92),
                '“' => out.push(0x93),
                '”' => out.push(0x94),
                '•' => out.push(0x95),
                '–' => out.push(0x96),
                '—' => out.push(0x97),
                '˜' => out.push(0x98),
                '™' => out.push(0x99),
                'š' => out.push(0x9A),
                '›' => out.push(0x9B),
                'œ' => out.push(0x9C),
                'ž' => out.push(0x9E),
                'Ÿ' => out.push(0x9F),
                '−' => out.push(b'-'),
                '→' => out.extend_from_slice(b"->"),
                '←' => out.extend_from_slice(b"<-"),
                '\t' | '\n' | '\r' => out.push(b' '),
                _ => out.push(b'?'),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_valid_multipage_pdf_for_large_problem() {
        let mut p = Problem::new();
        p.title = "A very long problem statement designed to verify wrapping and multi-page PDF pagination across all evaluated solutions".into();
        for i in 1..=8 {
            p.solutions.push(Solution {
                title: format!("Candidate solution option #{i} with extra descriptive context"),
                pros: vec![
                    format!("Strong advantage A for option {i}"),
                    format!("Strong advantage B for option {i} with longer wrapping text"),
                ],
                cons: vec![format!("Trade-off A for option {i}")],
            });
        }
        p.chosen_solution = Some(p.solutions[0].title.clone());
        p.plan = (1..=6)
            .map(|i| format!("Actionable step {i} to execute the chosen solution"))
            .collect();

        let bytes = render_pdf_bytes(&p);
        assert!(bytes.starts_with(b"%PDF-1."));
        let as_lossy = String::from_utf8_lossy(&bytes);
        assert!(as_lossy.contains("Page 1 of 2") || as_lossy.contains("Page 2 of"));
        assert!(as_lossy.contains("CHOSEN SOLUTION"));
        assert!(as_lossy.contains("Action Plan"));
        assert!(as_lossy.contains("Solutions Evaluated"));
    }

    #[test]
    fn renders_valid_pdf_for_minimal_draft() {
        let p = Problem::new();
        let bytes = render_pdf_bytes(&p);
        assert!(bytes.starts_with(b"%PDF-1."));
        let as_lossy = String::from_utf8_lossy(&bytes);
        assert!(as_lossy.contains("Untitled problem"));
        assert!(as_lossy.contains("IN PROGRESS"));
    }
}
