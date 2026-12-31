//! Tables of text as an A4 PDF: a cover, when there is one, then each part starts on a new page, a table that does not fit goes
//! on in the next one with its column titles repeated, and every page is numbered.

use std::fmt;

use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref, Str, TextStr};

use crate::text;

/// A4, in points.
const PAGE_WIDTH: f32 = 595.0;
const PAGE_HEIGHT: f32 = 842.0;
const MARGIN: f32 = 40.0;
const TITLE_SIZE: f32 = 14.0;
const TEXT_SIZE: f32 = 9.0;
const COVER_TITLE_SIZE: f32 = 28.0;
const COVER_TEXT_SIZE: f32 = 12.0;
/// Where the cover starts, from the top of the page.
const COVER_TOP: f32 = 230.0;
const FOOTER_SIZE: f32 = 8.0;
const LINE_HEIGHT: f32 = 12.0;
/// Above and below a row's text, and at each side of a cell's.
const CELL_PADDING: f32 = 2.5;
const TABLE_GAP: f32 = 14.0;
/// More pages than any year needs; past it the document is refused.
const MAX_PAGES: usize = 2000;

const REGULAR: Name<'static> = Name(b"F1");
const BOLD: Name<'static> = Name(b"F2");
/// Greys, from 0 (black) to 1 (white).
const INK: f32 = 0.0;
const MUTED: f32 = 0.35;
const LINE: f32 = 0.75;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Document {
    /// The file's title, as a reader's window shows it.
    pub title: String,
    /// At the foot of every page but the cover, beside its number.
    pub footer: String,
    pub cover: Option<Cover>,
    pub parts: Vec<Part>,
}

/// The first page, its texts centred.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cover {
    pub title: String,
    /// Under the title: a heading, when not empty, over its lines.
    pub blocks: Vec<(String, Vec<String>)>,
}

/// What starts on a page of its own.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Part {
    pub title: String,
    /// Lines under the title.
    pub notes: Vec<String>,
    pub tables: Vec<Table>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Table {
    /// Above the table; none when empty.
    pub title: String,
    pub columns: Vec<Column>,
    pub rows: Vec<Row>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub title: String,
    pub width: Width,
    /// Numbers go to the right.
    pub right: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Width {
    /// In points.
    Fixed(u16),
    /// An equal share of what the fixed ones leave.
    Rest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// One text per column; missing ones are empty.
    pub cells: Vec<String>,
    pub style: Style,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Style {
    #[default]
    Normal,
    Strong,
    Muted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfError {
    TooLong,
}

impl fmt::Display for PdfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "o documento passa de {MAX_PAGES} páginas"),
        }
    }
}

impl std::error::Error for PdfError {}

/// The bytes of `document` as a PDF file.
pub fn render(document: &Document) -> Result<Vec<u8>, PdfError> {
    let mut pages = Pages::default();
    if let Some(cover) = &document.cover {
        pages.cover(cover)?;
    }
    for part in &document.parts {
        pages.start()?;
        pages.lines(&part.title, TITLE_SIZE, true, INK);
        for note in &part.notes {
            pages.lines(note, TEXT_SIZE, false, MUTED);
        }
        for table in &part.tables {
            pages.table(table)?;
        }
    }
    if pages.done.is_empty() {
        pages.start()?;
    }
    pages.finish(document)
}

/// The pages drawn so far; the last one is being drawn, down to `y`.
#[derive(Default)]
struct Pages {
    done: Vec<Content>,
    y: f32,
}

impl Pages {
    fn start(&mut self) -> Result<(), PdfError> {
        if self.done.len() >= MAX_PAGES {
            return Err(PdfError::TooLong);
        }
        self.done.push(Content::new());
        self.y = PAGE_HEIGHT - MARGIN;
        Ok(())
    }

    /// Whether `height` more fits above the footer.
    fn fits(&self, height: f32) -> bool {
        self.y - height >= MARGIN + LINE_HEIGHT
    }

    /// Writes `text` across the page, wrapped, and moves below it.
    fn lines(&mut self, text: &str, size: f32, bold: bool, grey: f32) {
        for line in text::wrap(text, bold, size, PAGE_WIDTH - 2.0 * MARGIN) {
            self.y -= size + 3.0;
            let y = self.y;
            if let Some(page) = self.done.last_mut() {
                write(page, MARGIN, y, &line, size, bold, grey);
            }
        }
    }

    fn cover(&mut self, cover: &Cover) -> Result<(), PdfError> {
        self.start()?;
        self.y = PAGE_HEIGHT - COVER_TOP;
        self.centred(&cover.title, COVER_TITLE_SIZE, true)?;
        for (heading, lines) in &cover.blocks {
            self.y -= 2.0 * TABLE_GAP;
            if !heading.is_empty() {
                self.centred(heading, COVER_TEXT_SIZE, true)?;
            }
            for line in lines {
                self.centred(line, COVER_TEXT_SIZE, false)?;
            }
        }
        Ok(())
    }

    /// Writes `text` in the middle of the page, wrapped, and moves below it; goes on in the
    /// next page when this one ends.
    fn centred(&mut self, text: &str, size: f32, bold: bool) -> Result<(), PdfError> {
        for line in text::wrap(text, bold, size, PAGE_WIDTH - 2.0 * MARGIN) {
            let height = size * 1.4;
            if !self.fits(height) {
                self.start()?;
            }
            self.y -= height;
            let (x, y) = ((PAGE_WIDTH - text::width(&line, bold, size)) / 2.0, self.y);
            if let Some(page) = self.done.last_mut() {
                write(page, x, y, &line, size, bold, INK);
            }
        }
        Ok(())
    }

    fn table(&mut self, table: &Table) -> Result<(), PdfError> {
        let widths = column_widths(&table.columns);
        let titles = table.columns.iter().map(|column| column.title.as_str());
        let header = wrap_row(titles, &widths, true);
        let header_height = row_height(&header);
        let title_height = if table.title.is_empty() {
            0.0
        } else {
            LINE_HEIGHT + CELL_PADDING
        };
        self.y -= TABLE_GAP;
        // The titles never stay alone at the foot of a page.
        if !self.fits(title_height + header_height + LINE_HEIGHT + 2.0 * CELL_PADDING) {
            self.start()?;
        }
        if !table.title.is_empty() {
            self.lines(&table.title, TEXT_SIZE + 1.0, true, INK);
            self.y -= CELL_PADDING;
        }
        self.row(&header, table, &widths, Style::Strong);
        for row in &table.rows {
            let bold = row.style == Style::Strong;
            let cells = wrap_row(row.cells.iter().map(String::as_str), &widths, bold);
            if !self.fits(row_height(&cells)) {
                self.start()?;
                self.row(&header, table, &widths, Style::Strong);
            }
            self.row(&cells, table, &widths, row.style);
        }
        Ok(())
    }

    /// Draws a row of wrapped cells, with a line under it, and moves below it.
    fn row(&mut self, cells: &[Vec<Vec<u8>>], table: &Table, widths: &[f32], style: Style) {
        let top = self.y;
        self.y -= row_height(cells);
        let bottom = self.y;
        let Some(page) = self.done.last_mut() else {
            return;
        };
        let bold = style == Style::Strong;
        let grey = if style == Style::Muted { MUTED } else { INK };
        let mut x = MARGIN;
        for ((cell, column), width) in cells.iter().zip(&table.columns).zip(widths) {
            let mut y = top - CELL_PADDING - TEXT_SIZE;
            for line in cell {
                let left = if column.right {
                    x + width - CELL_PADDING - text::width(line, bold, TEXT_SIZE)
                } else {
                    x + CELL_PADDING
                };
                write(page, left, y, line, TEXT_SIZE, bold, grey);
                y -= LINE_HEIGHT;
            }
            x += width;
        }
        page.set_stroke_gray(LINE);
        page.set_line_width(0.5);
        page.move_to(MARGIN, bottom);
        page.line_to(PAGE_WIDTH - MARGIN, bottom);
        page.stroke();
    }

    /// Numbers the pages and puts the file together.
    fn finish(self, document: &Document) -> Result<Vec<u8>, PdfError> {
        let total = self.done.len();
        let mut next = 0;
        let mut id = || {
            next += 1;
            Ref::new(next)
        };
        let (catalog, tree, info, regular, bold) = (id(), id(), id(), id(), id());
        let ids: Vec<(Ref, Ref)> = self.done.iter().map(|_| (id(), id())).collect();

        let mut pdf = Pdf::new();
        pdf.catalog(catalog).pages(tree).lang(TextStr("pt-BR"));
        pdf.document_info(info).title(TextStr(&document.title));
        for (font, name) in [(regular, "Helvetica"), (bold, "Helvetica-Bold")] {
            pdf.type1_font(font)
                .base_font(Name(name.as_bytes()))
                .encoding_predefined(Name(b"WinAnsiEncoding"));
        }
        pdf.pages(tree)
            .kids(ids.iter().map(|(page, _)| *page))
            .count(i32::try_from(total).map_err(|_| PdfError::TooLong)?);
        for (index, (mut content, (page_id, content_id))) in
            self.done.into_iter().zip(ids).enumerate()
        {
            if index > 0 || document.cover.is_none() {
                let number =
                    text::encode(&format!("Página {} de {total}", index.saturating_add(1)));
                let right = PAGE_WIDTH - MARGIN - text::width(&number, false, FOOTER_SIZE);
                let footer = text::encode(&document.footer);
                write(
                    &mut content,
                    MARGIN,
                    MARGIN - 6.0,
                    &footer,
                    FOOTER_SIZE,
                    false,
                    MUTED,
                );
                write(
                    &mut content,
                    right,
                    MARGIN - 6.0,
                    &number,
                    FOOTER_SIZE,
                    false,
                    MUTED,
                );
            }

            let mut page = pdf.page(page_id);
            page.media_box(Rect::new(0.0, 0.0, PAGE_WIDTH, PAGE_HEIGHT));
            page.parent(tree);
            page.contents(content_id);
            page.resources()
                .fonts()
                .pair(REGULAR, regular)
                .pair(BOLD, bold);
            page.finish();
            pdf.stream(content_id, &content.finish());
        }
        Ok(pdf.finish())
    }
}

fn write(page: &mut Content, x: f32, y: f32, line: &[u8], size: f32, bold: bool, grey: f32) {
    if line.is_empty() {
        return;
    }
    page.set_fill_gray(grey);
    page.begin_text();
    page.set_font(if bold { BOLD } else { REGULAR }, size);
    page.next_line(x, y);
    page.show(Str(line));
    page.end_text();
}

fn column_widths(columns: &[Column]) -> Vec<f32> {
    let fixed: f32 = columns
        .iter()
        .map(|column| match column.width {
            Width::Fixed(width) => f32::from(width),
            Width::Rest => 0.0,
        })
        .sum();
    let sharing = columns.iter().filter(|c| c.width == Width::Rest).count();
    let share = (PAGE_WIDTH - 2.0 * MARGIN - fixed).max(0.0) / sharing.max(1) as f32;
    columns
        .iter()
        .map(|column| match column.width {
            Width::Fixed(width) => f32::from(width),
            Width::Rest => share,
        })
        .collect()
}

/// Each cell's lines.
fn wrap_row<'a>(
    cells: impl Iterator<Item = &'a str>,
    widths: &[f32],
    bold: bool,
) -> Vec<Vec<Vec<u8>>> {
    cells
        .zip(widths)
        .map(|(cell, width)| text::wrap(cell, bold, TEXT_SIZE, width - 2.0 * CELL_PADDING))
        .collect()
}

fn row_height(cells: &[Vec<Vec<u8>>]) -> f32 {
    let lines = cells.iter().map(Vec::len).max().unwrap_or(1).max(1);
    lines as f32 * LINE_HEIGHT + 2.0 * CELL_PADDING
}
