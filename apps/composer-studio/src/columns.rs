//! Column widths of the positions table. In `theme.json` every column has
//! its own left edge and width; here a width is changed and the other
//! columns move along, so that they neither overlap nor leave the table.

use invoicecomposer::theme_spec::TableColumnSpec;

use crate::project::snap;

/// Width a column keeps besides its padding, mm.
const MIN_TEXT_WIDTH: f64 = 1.0;

/// The column that gives or takes the space when another one is resized:
/// the one with the position's description, else the widest.
pub fn flexible_column(columns: &[TableColumnSpec]) -> Option<usize> {
    columns
        .iter()
        .position(|column| {
            column
                .cell
                .iter()
                .any(|block| block.text.contains("{position.description}"))
        })
        .or_else(|| (0..columns.len()).max_by(|&a, &b| columns[a].w.total_cmp(&columns[b].w)))
}

/// Sets the width of column `index` in a table `table_width` wide (mm).
///
/// The [`flexible_column`] gives or takes the difference, and the columns
/// between the two move. Resizing the flexible column itself moves the
/// columns to its right, as far as the table has room. The width is limited
/// so that every column keeps some space for its text.
pub fn set_width(columns: &mut [TableColumnSpec], index: usize, width: f64, table_width: f64) {
    let Some(flexible) = flexible_column(columns) else {
        return;
    };
    let Some(column) = columns.get(index) else {
        return;
    };
    if !width.is_finite() {
        return;
    }
    let (x, w) = (column.x, column.w);
    let flexible_x = columns[flexible].x;
    let room = if index == flexible {
        let right = columns.iter().map(|c| c.x + c.w).fold(0.0, f64::max);
        table_width - right
    } else {
        columns[flexible].w - min_width(&columns[flexible])
    };
    let new = snap(width.min(w + room.max(0.0)).max(min_width(column)));
    let change = new - w;
    columns[index].w = new;
    if index == flexible {
        shift(columns, change, |other| other > x);
    } else {
        columns[flexible].w = snap(columns[flexible].w - change);
        if x > flexible_x {
            shift(columns, -change, |other| other > flexible_x && other <= x);
        } else {
            shift(columns, change, |other| other > x && other <= flexible_x);
        }
    }
}

fn min_width(column: &TableColumnSpec) -> f64 {
    column.padding_left + column.padding_right + MIN_TEXT_WIDTH
}

fn shift(columns: &mut [TableColumnSpec], by: f64, moves: impl Fn(f64) -> bool) {
    for column in columns {
        if moves(column.x) {
            column.x = snap(column.x + by);
        }
    }
}
