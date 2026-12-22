//! Pagination (M6, `docs/M6_PAGINATION.md`): the positions table continues
//! over as many pages as it needs, and the end of the document (the
//! elements with `pages: "last"`, the totals first among them) follows its
//! last row.
//!
//! The same engine lays out every page; nothing here measures or sets text
//! itself. The order of work:
//!
//! 1. Every row of the table is set once and measured ([`PreparedRow`]).
//! 2. Rows go onto pages in order: a row that does not fit the rest of a
//!    page starts the next one. A row is never split; a row taller than a
//!    whole following page is an overflow error. If the theme prints page
//!    subtotals, a page the table continues from keeps room for the subtotal
//!    under its last row, and the next page for the amount carried forward
//!    above its first. Both are the running total the document supplies with
//!    the last position of the page.
//! 3. The end of the document is laid out as one group under the last row.
//!    It keeps its theme positions, moved down when the last row reaches
//!    into it, or up (never above the last row) when it grows past
//!    `page.flow_bottom`. If it does not fit, the rows of the last page move
//!    closer together (down to `row_gap_min`); if that is not enough, the
//!    last row moves with it to a new page (when its page keeps at least
//!    one row; more rows move if the subtotal needs their room), else it
//!    goes to a page of its own; if even that is too small, it is an
//!    overflow error. Pages the table continues from then
//!    spread their rows (up to `row_gap_max`).
//! 4. Now that the page count is known, every page is painted in the
//!    theme's element order: elements of that page (with page numbers),
//!    the table's header and rows, and on the last page the end group.

use std::mem;

use super::{
    Engine, LayoutError, LayoutWarning, SetText, TextPlacement, baseline_offset, line_count, rgb,
    text_items, um,
};
use crate::display::{FontSet, ImageSet, Item, Page, PathSegment, Point, Primitive, Size, Stroke};
use crate::geometry::Length;
use crate::model::v1::Label;
use crate::theme::{Align, Element, ElementKind, Frame, PageTotal, Pages, Table};

use super::values::Row;

/// One cell block of a row, set and ready to be placed.
struct Cell<'s> {
    /// Left edge, from the table's left edge.
    x: i32,
    /// Top, from the row's top.
    top: i32,
    set: SetText<'s>,
    /// First baseline below `top`, if fixed.
    baseline: Option<Length>,
    data_path: Option<String>,
}

/// One row of the positions table, set and measured.
struct PreparedRow<'s> {
    height: i32,
    cells: Vec<Cell<'s>>,
}

/// A page of the plan: the rows on it (index, top) and the bottom of the
/// last one (the top of the table frame if it has none).
#[derive(Debug, Clone)]
struct PagePlan {
    rows: Vec<(usize, i32)>,
    content_bottom: i32,
}

/// The end of the document laid out under a page's last row, not yet
/// moved into place.
struct Tail {
    /// Element index, its items, its warnings.
    parts: Vec<(usize, Vec<Item>, Vec<LayoutWarning>)>,
    top: i32,
    bottom: i32,
    /// The element that reaches lowest.
    lowest: usize,
}

impl<'a> Engine<'a> {
    /// Lays out every page.
    pub(super) fn paginate(&mut self) -> Result<Vec<Page>, LayoutError> {
        let theme = self.theme;
        let Some((table_index, table_element, table)) =
            theme
                .elements
                .iter()
                .enumerate()
                .find_map(|(index, element)| match &element.kind {
                    ElementKind::PositionsTable(table) => Some((index, element, table)),
                    _ => None,
                })
        else {
            // A loaded theme always has one (checked by the loader).
            return Err(LayoutError::NotShown {
                element: String::from("positions_table"),
                what: String::from("positions"),
            });
        };
        let rows = self.prepare_rows(table_element, table)?;
        let head = table_element.anchor.map(|anchor| anchor.below);
        let first_frame = self.first_table_frame(table_element)?;
        let following_frame = Frame {
            y: table.following.0,
            h: table.following.1,
            ..table_element.frame
        };
        let region = |page: usize| -> (Frame, i32, i32) {
            let frame = if page == 0 {
                first_frame
            } else {
                following_frame
            };
            let header = match &table.header {
                Some(header) if page == 0 || header.repeat => {
                    header.height.um() + header.gap_after.um()
                }
                _ => 0,
            };
            let carried = match &table.carried_forward {
                Some(line) if page > 0 => line.room(),
                _ => 0,
            };
            (
                frame,
                frame.y.um() + header + carried,
                frame.y.um().saturating_add(frame.h.um()),
            )
        };
        let empty_page = |page: usize| PagePlan {
            rows: Vec::new(),
            content_bottom: region(page).0.y.um(),
        };

        // The room for the subtotal on a page the table continues from.
        let subtotal_room = table.subtotal.as_ref().map_or(0, |line| line.room());

        // 2. Rows onto pages.
        // Per row: the height of it and every later row, gaps included.
        let mut remaining = vec![0; rows.len()];
        let mut below: Option<i32> = None;
        for (height, row) in remaining.iter_mut().zip(&rows).rev() {
            let rest = below.map_or(0, |rest: i32| rest.saturating_add(table.row_gap.um()));
            *height = row.height.saturating_add(rest);
            below = Some(*height);
        }
        let mut plans = vec![empty_page(0)];
        let mut cursor = region(0).1;
        for (index, row) in rows.iter().enumerate() {
            loop {
                let page = plans.len() - 1;
                let (_, start, frame_bottom) = region(page);
                // Without the subtotal's room if the table ends on this page.
                let bottom = if cursor.saturating_add(remaining[index]) <= frame_bottom {
                    frame_bottom
                } else {
                    frame_bottom - subtotal_room
                };
                if cursor.saturating_add(row.height) <= bottom {
                    let plan = &mut plans[page];
                    plan.rows.push((index, cursor));
                    plan.content_bottom = cursor + row.height;
                    cursor = plan.content_bottom + table.row_gap.um();
                    break;
                }
                // A row that does not fit an empty page: on a following
                // page it fits nowhere; on page 1 it would leave page 1
                // with an empty table. Both are errors, never a split.
                if plans[page].rows.is_empty() {
                    return Err(LayoutError::Overflow {
                        element: table_element.id.clone(),
                        required: um(row.height),
                        available: um(bottom - start),
                    });
                }
                plans.push(empty_page(page + 1));
                cursor = region(page + 1).1;
            }
        }

        // 3. The end of the document.
        let flow_bottom = theme.page.flow_bottom.um();
        let fits = |tail: &Tail, table_bottom: i32| -> Option<i32> {
            let lowest = table_bottom - tail.top;
            let highest = flow_bottom - tail.bottom;
            (lowest <= highest).then_some(lowest.max(0).min(highest))
        };
        // Rows of one page set `gap` apart from `start`.
        let stack = |indices: &[usize], start: i32, gap: i32| -> PagePlan {
            let mut placed = Vec::with_capacity(indices.len());
            let mut cursor = start;
            let mut bottom = start;
            for &index in indices {
                placed.push((index, cursor));
                bottom = cursor + rows[index].height;
                cursor = bottom + gap;
            }
            PagePlan {
                rows: placed,
                content_bottom: bottom,
            }
        };
        let gap = table.row_gap.um();
        let last = plans.len() - 1;
        let mut placed = None;
        let tail = self.tail(table_index, plans[last].content_bottom)?;
        if let Some(delta) = fits(&tail, plans[last].content_bottom) {
            placed = Some((tail, delta));
        }
        // The rows of the last page move closer together, down to
        // `row_gap_min`: the largest gap (in µm) with which the end fits.
        let min_gap = table.row_gap_min.um();
        if placed.is_none() && min_gap < gap && plans[last].rows.len() >= 2 {
            let indices: Vec<usize> = plans[last].rows.iter().map(|r| r.0).collect();
            let start = region(last).1;
            let squeezed = stack(&indices, start, min_gap);
            let tail = self.tail(table_index, squeezed.content_bottom)?;
            if let Some(delta) = fits(&tail, squeezed.content_bottom) {
                let (mut fitting, mut best, mut too_wide) = (min_gap, (squeezed, tail, delta), gap);
                while too_wide - fitting > 1 {
                    let middle = fitting + (too_wide - fitting) / 2;
                    let plan = stack(&indices, start, middle);
                    let tail = self.tail(table_index, plan.content_bottom)?;
                    match fits(&tail, plan.content_bottom) {
                        Some(delta) => {
                            fitting = middle;
                            best = (plan, tail, delta);
                        }
                        None => too_wide = middle,
                    }
                }
                let (plan, tail, delta) = best;
                plans[last] = plan;
                placed = Some((tail, delta));
            }
        }
        // The last row goes along to a new page, if its page keeps a row;
        // more rows if the page's subtotal needs their room.
        if placed.is_none() && plans[last].rows.len() >= 2 {
            let (_, start, bottom) = region(last);
            let indices: Vec<usize> = plans[last].rows.iter().map(|r| r.0).collect();
            let stay = (1..indices.len())
                .rev()
                .map(|count| (count, stack(&indices[..count], start, gap)))
                .find(|(_, plan)| plan.content_bottom + subtotal_room <= bottom);
            if let Some((count, plan)) = stay {
                let (_, start, bottom) = region(last + 1);
                let moved = stack(&indices[count..], start, gap);
                if moved.content_bottom <= bottom {
                    let tail = self.tail(table_index, moved.content_bottom)?;
                    if let Some(delta) = fits(&tail, moved.content_bottom) {
                        plans[last] = plan;
                        plans.push(moved);
                        placed = Some((tail, delta));
                    }
                }
            }
        }
        // A page of its own.
        let (tail, delta) = match placed {
            Some(placed) => placed,
            None => {
                let page = empty_page(plans.len());
                let table_bottom = page.content_bottom;
                let tail = self.tail(table_index, table_bottom)?;
                match fits(&tail, table_bottom) {
                    Some(delta) => {
                        plans.push(page);
                        (tail, delta)
                    }
                    None => {
                        return Err(LayoutError::Overflow {
                            element: theme.elements[tail.lowest].id.clone(),
                            required: um(tail.bottom - tail.top),
                            available: um(flow_bottom - table_bottom),
                        });
                    }
                }
            }
        };

        // Pages the table continues from spread their rows, up to
        // `row_gap_max`, so that less room is left empty at their bottom.
        let max_gap = table.row_gap_max.um();
        let count = plans.len();
        if max_gap > gap {
            let with_rows = plans.iter().filter(|plan| !plan.rows.is_empty()).count();
            for (page, plan) in plans.iter_mut().enumerate().take(count - 1) {
                let gaps = i32::try_from(plan.rows.len()).unwrap_or(1) - 1;
                if gaps < 1 {
                    continue;
                }
                let (_, start, mut bottom) = region(page);
                if page + 1 < with_rows {
                    bottom -= subtotal_room;
                }
                let extra = ((bottom - plan.content_bottom) / gaps).clamp(0, max_gap - gap);
                if extra > 0 {
                    let indices: Vec<usize> = plan.rows.iter().map(|r| r.0).collect();
                    *plan = stack(&indices, start, gap + extra);
                }
            }
        }

        // 4. Paint.
        let mut tail_parts = tail.parts;
        for part in &mut tail_parts {
            for item in &mut part.1 {
                shift(item, delta);
            }
        }
        let header = self.prepare_header(table_element, table)?;
        let size = Size::new(theme.page.width, theme.page.height);
        let mut pages = Vec::with_capacity(count);
        for (page_index, plan) in plans.iter().enumerate() {
            self.values.page = Some((page_index + 1, count));
            let frames = self.frames(page_index);
            for (index, element) in theme.elements.iter().enumerate() {
                match element.pages {
                    Pages::Flow => {
                        let (frame, _, _) = region(page_index);
                        let show_header = !plan.rows.is_empty()
                            && table
                                .header
                                .as_ref()
                                .is_some_and(|h| page_index == 0 || h.repeat);
                        if show_header {
                            self.emit_header(element, frame, table, &header);
                        }
                        // The last position of the page before, if the table
                        // continues from it.
                        let before = page_index
                            .checked_sub(1)
                            .and_then(|page| plans[page].rows.last());
                        if let (Some(line), Some(&(position, _)), Some(&(_, top))) =
                            (&table.carried_forward, before, plan.rows.first())
                        {
                            let top = top - line.room();
                            self.page_total(element, frame, line, position, top, false)?;
                        }
                        for &(row, top) in &plan.rows {
                            self.emit_row(element, frame, &rows[row], top);
                        }
                        let continues = plans
                            .get(page_index + 1)
                            .is_some_and(|next| !next.rows.is_empty());
                        if let (Some(line), Some(&(position, _)), true) =
                            (&table.subtotal, plan.rows.last(), continues)
                        {
                            let top = plan.content_bottom + line.gap.um();
                            self.page_total(element, frame, line, position, top, true)?;
                        }
                    }
                    Pages::Last => {
                        if page_index + 1 == count
                            && let Some(part) = tail_parts.iter_mut().find(|p| p.0 == index)
                        {
                            self.items.append(&mut part.1);
                            self.warnings.append(&mut part.2);
                        }
                    }
                    _ => {
                        let Some(frame) = frames[index] else { continue };
                        if element.multi_page_only && count < 2 {
                            continue;
                        }
                        // The element the table follows grows on page 1.
                        self.grow = page_index == 0 && head == Some(index);
                        let bottom = self.element(element, frame);
                        self.grow = false;
                        let bottom = bottom?;
                        if bottom > theme.page.height.um() {
                            return Err(LayoutError::Overflow {
                                element: element.id.clone(),
                                required: um(bottom),
                                available: theme.page.height,
                            });
                        }
                    }
                }
            }
            let mut page = Page::new(size);
            page.items = mem::take(&mut self.items);
            pages.push(page);
        }
        self.values.page = None;
        Ok(pages)
    }

    /// The table's frame on page 1. Anchored below an element, the table
    /// starts below that element's content (which may then grow beyond its
    /// own frame, e.g. a long introduction) and keeps its bottom edge.
    fn first_table_frame(&mut self, table: &Element) -> Result<Frame, LayoutError> {
        let mut frame = table.frame;
        let Some(anchor) = table.anchor else {
            return Ok(frame);
        };
        let Some(Some(target_frame)) = self.frames(0).get(anchor.below).copied() else {
            return Ok(frame);
        };
        let target = &self.theme.elements[anchor.below];
        let outer = mem::take(&mut self.items);
        let warnings = self.warnings.len();
        self.grow = true;
        let bottom = self.element(target, target_frame);
        self.grow = false;
        self.items = outer;
        self.warnings.truncate(warnings);
        let bottom = bottom?.max(target_frame.y.um());
        let y = bottom.saturating_add(anchor.gap.um());
        let table_bottom = frame.y.um().saturating_add(frame.h.um());
        if y > frame.y.um() {
            if y >= table_bottom {
                return Err(LayoutError::Overflow {
                    element: target.id.clone(),
                    required: um(y - target_frame.y.um()),
                    available: um(table_bottom - target_frame.y.um()),
                });
            }
            frame.y = um(y);
            frame.h = um(table_bottom - y);
        }
        Ok(frame)
    }

    /// The frames of the elements on a page, moved by their anchors; `None`
    /// for elements not on it and for the end of the document. The table's
    /// entry is its frame on that page. An element hidden by
    /// `multi_page_only` still holds its place for anchors, so that frames
    /// do not depend on the page count.
    fn frames(&self, page: usize) -> Vec<Option<Frame>> {
        let elements = &self.theme.elements;
        let mut frames: Vec<Option<Frame>> = Vec::with_capacity(elements.len());
        for element in elements {
            let on = match element.pages {
                Pages::First => page == 0,
                Pages::Following => page > 0,
                Pages::All => true,
                Pages::Flow => true,
                Pages::Last => false,
            };
            if !on {
                frames.push(None);
                continue;
            }
            let mut frame = element.frame;
            if let (Pages::Flow, ElementKind::PositionsTable(table)) =
                (element.pages, &element.kind)
            {
                // Page 1: `first_table_frame`.
                if page > 0 {
                    frame.y = table.following.0;
                    frame.h = table.following.1;
                }
            } else if let Some(anchor) = element.anchor
                && let Some(Some(target)) = frames.get(anchor.below)
            {
                let y = target
                    .y
                    .um()
                    .saturating_add(target.h.um())
                    .saturating_add(anchor.gap.um());
                if y > frame.y.um() {
                    frame.y = um(y);
                }
            }
            frames.push(Some(frame));
        }
        frames
    }

    /// Lays out the end of the document under a table that ends at
    /// `table_bottom`, at the theme's positions (anchors applied).
    fn tail(&mut self, table_index: usize, table_bottom: i32) -> Result<Tail, LayoutError> {
        let elements = &self.theme.elements;
        let mut bottoms: Vec<Option<i32>> = vec![None; elements.len()];
        bottoms[table_index] = Some(table_bottom);
        let mut tail = Tail {
            parts: Vec::new(),
            top: i32::MAX,
            bottom: i32::MIN,
            lowest: table_index,
        };
        self.grow = true;
        let outer = mem::take(&mut self.items);
        let warnings = self.warnings.len();
        let mut result = Ok(());
        for (index, element) in elements.iter().enumerate() {
            if element.pages != Pages::Last {
                continue;
            }
            debug_assert!(self.items.is_empty());
            let mut frame = element.frame;
            if let Some(anchor) = element.anchor
                && let Some(Some(below)) = bottoms.get(anchor.below)
            {
                let y = below.saturating_add(anchor.gap.um());
                if y > frame.y.um() {
                    frame.y = um(y);
                }
            }
            let bottom = match self.element(element, frame) {
                Ok(bottom) => bottom,
                Err(error) => {
                    result = Err(error);
                    break;
                }
            };
            if self.items.is_empty() {
                // Nothing to show (e.g. no closing text): it takes no room,
                // and what follows it follows what it follows.
                bottoms[index] = element
                    .anchor
                    .and_then(|anchor| bottoms.get(anchor.below).copied().flatten());
                continue;
            }
            bottoms[index] = Some(bottom);
            tail.top = tail.top.min(frame.y.um());
            if bottom > tail.bottom {
                tail.bottom = bottom;
                tail.lowest = index;
            }
            tail.parts.push((
                index,
                mem::take(&mut self.items),
                self.warnings.split_off(warnings),
            ));
        }
        self.grow = false;
        self.items = outer;
        self.warnings.truncate(warnings);
        result?;
        if tail.parts.is_empty() {
            tail.top = table_bottom;
            tail.bottom = table_bottom;
        }
        Ok(tail)
    }

    /// Sets and measures every row of the table (step 1).
    fn prepare_rows(
        &mut self,
        element: &Element,
        table: &'a Table,
    ) -> Result<Vec<PreparedRow<'a>>, LayoutError> {
        let document = self.values.document;
        let main = self.style(table.style);
        let shared_baseline = baseline_offset(main);
        let mut rows = Vec::with_capacity(document.positions.len());
        for (index, position) in document.positions.iter().enumerate() {
            let mut cells = Vec::new();
            let mut row_bottom = 0;
            for column in &table.columns {
                let inner = column.w.um() - column.padding_left.um() - column.padding_right.um();
                let x = column.x.um() + column.padding_left.um();
                let mut previous_bottom: Option<i32> = None;
                for block in &column.blocks {
                    let expanded = self
                        .values
                        .expand(&block.text, Row::Position(index, position));
                    if expanded.is_hidden() {
                        continue;
                    }
                    let style = self.style(block.style);
                    let set = self.set(&expanded.runs, style, inner, column.align, &element.id)?;
                    let top = match previous_bottom {
                        Some(bottom) => bottom + block.gap_before.um(),
                        None => 0,
                    };
                    // The first block of every column shares the main style's
                    // first baseline; later blocks hang below the block above.
                    let baseline = if previous_bottom.is_none() {
                        shared_baseline.or(baseline_offset(style))
                    } else {
                        baseline_offset(style)
                    };
                    let bottom = top + line_count(&set.block) * style.line_height.um();
                    previous_bottom = Some(bottom);
                    row_bottom = row_bottom.max(bottom);
                    cells.push(Cell {
                        x,
                        top,
                        set,
                        baseline,
                        data_path: expanded.data_path,
                    });
                }
            }
            rows.push(PreparedRow {
                height: row_bottom.max(table.row_min_height.um()),
                cells,
            });
        }
        Ok(rows)
    }

    /// Sets the header cells: left edge from the table's left edge.
    fn prepare_header(
        &mut self,
        element: &Element,
        table: &'a Table,
    ) -> Result<Vec<(i32, SetText<'a>)>, LayoutError> {
        let mut cells = Vec::new();
        let Some(header) = &table.header else {
            return Ok(cells);
        };
        let style = self.style(header.style);
        for (column, cell) in table.columns.iter().zip(&header.cells) {
            let Some(cell) = cell else { continue };
            let expanded = self.values.expand(cell, Row::None);
            let inner = column.w.um() - column.padding_left.um() - column.padding_right.um();
            let set = self.set(&expanded.runs, style, inner, column.align, &element.id)?;
            cells.push((column.x.um() + column.padding_left.um(), set));
        }
        Ok(cells)
    }

    fn emit_header(
        &mut self,
        element: &Element,
        frame: Frame,
        table: &Table,
        cells: &[(i32, SetText<'a>)],
    ) {
        let source = self.tag(element, frame, None);
        if let Some(header) = &table.header
            && let Some(color) = header.background
        {
            self.items.push(Item::new(
                source.clone(),
                Primitive::Rect {
                    rect: crate::display::Rect::new(
                        Point::new(frame.x, frame.y),
                        Size::new(frame.w, header.height),
                    ),
                    fill: Some(rgb(color)),
                    stroke: None,
                },
            ));
        }
        for (x, set) in cells {
            self.place(set, frame.x.um() + x, frame.y.um(), &source);
        }
    }

    /// Prints the running total of `position` with its label in a line whose
    /// top is at `top`: the subtotal under the rows (`is_subtotal`), or the
    /// amount carried forward above them.
    fn page_total(
        &mut self,
        element: &Element,
        frame: Frame,
        line: &PageTotal,
        position: usize,
        top: i32,
        is_subtotal: bool,
    ) -> Result<(), LayoutError> {
        let Some(running_total) = self
            .values
            .document
            .positions
            .get(position)
            .map(|position| position.running_total.clone())
        else {
            return Ok(());
        };
        let label = self.values.label(if is_subtotal {
            Label::Subtotal
        } else {
            Label::CarriedForward
        });
        let path = format!("positions[{position}].running_total");
        let source = self.tag(element, frame, Some(path));
        if let Some((color, width)) = line.rule {
            let y = um(if is_subtotal {
                top
            } else {
                top + line.height.um()
            });
            self.items.push(Item::new(
                source.clone(),
                Primitive::Line {
                    from: Point::new(frame.x, y),
                    to: Point::new(um(frame.x.um() + frame.w.um()), y),
                    stroke: Stroke::new(rgb(color), width),
                },
            ));
        }
        let style = self.style(line.style);
        let width = line.right.um() - line.left.um();
        let label = vec![(label, false)];
        let amount = vec![(running_total, false)];
        let needed = self.natural_width(&label, style, &element.id)?
            + self.natural_width(&amount, style, &element.id)?;
        if needed > width {
            return Err(Self::overflow(element, needed, width));
        }
        let x = frame.x.um() + line.left.um();
        for (runs, align) in [(label, Align::Left), (amount, Align::Right)] {
            let set = self.set(&runs, style, width, align, &element.id)?;
            self.place(&set, x, top, &source);
        }
        Ok(())
    }

    fn emit_row(&mut self, element: &Element, frame: Frame, row: &PreparedRow<'a>, top: i32) {
        for cell in &row.cells {
            let style = cell.set.style;
            let source = self.tag(element, frame, cell.data_path.clone());
            let mut placement = TextPlacement::new(
                Point::new(um(frame.x.um() + cell.x), um(top + cell.top)),
                style.size,
                style.line_height,
                rgb(style.color),
            );
            if let Some(offset) = cell.baseline {
                placement = placement.with_first_baseline(offset);
            }
            let pair = self.pair(style);
            let items = text_items(&cell.set.block, pair, placement, &mut self.fonts, &source);
            self.items.extend(items);
        }
    }
}

/// Moves an item down by `dy` µm (up when negative).
fn shift(item: &mut Item, dy: i32) {
    if dy == 0 {
        return;
    }
    let down = |point: &mut Point| point.y = um(point.y.um().saturating_add(dy));
    down(&mut item.source.rect.origin);
    match &mut item.primitive {
        Primitive::GlyphRun { origin, .. } => down(origin),
        Primitive::Rect { rect, .. } | Primitive::Image { rect, .. } => down(&mut rect.origin),
        Primitive::Line { from, to, .. } => {
            down(from);
            down(to);
        }
        Primitive::Path { segments, .. } => {
            for segment in segments {
                match segment {
                    PathSegment::MoveTo(point) | PathSegment::LineTo(point) => down(point),
                    PathSegment::CubicTo(a, b, c) => {
                        down(a);
                        down(b);
                        down(c);
                    }
                    PathSegment::Close => {}
                }
            }
        }
    }
}

/// The fonts and images the pages use, numbered in the order the pages
/// first use them, with every item renumbered to match. The end of the
/// document is laid out before the pages are painted, so the engine's own
/// numbering follows the work, not the page; this makes the display list
/// independent of how often the end was tried (guarantee G2).
pub(super) fn canonical_resources(
    pages: &mut [Page],
    fonts: &FontSet,
    images: &ImageSet,
) -> (FontSet, ImageSet) {
    let mut new_fonts = FontSet::default();
    let mut new_images = ImageSet::default();
    for page in pages {
        for item in &mut page.items {
            match &mut item.primitive {
                Primitive::GlyphRun { font, .. } => {
                    if let Some(face) = fonts.get(*font) {
                        *font = new_fonts.insert(face);
                    }
                }
                Primitive::Image { image, .. } => {
                    if let Some(raster) = images.get(*image) {
                        *image = new_images.insert(raster);
                    }
                }
                _ => {}
            }
        }
    }
    (new_fonts, new_images)
}
