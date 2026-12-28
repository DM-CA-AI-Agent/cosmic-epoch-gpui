// SPDX-License-Identifier: MPL-2.0

use std::rc::Rc;

use gpui::{
    App, ElementId, IntoElement, RenderOnce, SharedString, Window, div, prelude::*, px,
    uniform_list,
};

use crate::theme::{CosmicTheme, radius, rgba};

/// Which column a table is ordered by, and in which direction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Sort {
    pub column: usize,
    pub descending: bool,
}

impl Sort {
    /// The order after the header of `column` is clicked. Clicking the sorted column
    /// reverses it. A new column starts in its own natural direction.
    #[must_use]
    pub fn clicked(self, column: usize, columns: &[Column]) -> Self {
        let descending = if column == self.column {
            !self.descending
        } else {
            columns.get(column).is_some_and(|c| c.numeric)
        };
        Self { column, descending }
    }
}

#[derive(Clone, Debug)]
pub struct Column {
    pub title: SharedString,
    pub width: f32,
    /// Numbers are right-aligned and sort largest first.
    pub numeric: bool,
}

impl Column {
    pub fn text(title: impl Into<SharedString>, width: f32) -> Self {
        Self {
            title: title.into(),
            width,
            numeric: false,
        }
    }

    pub fn number(title: impl Into<SharedString>, width: f32) -> Self {
        Self {
            numeric: true,
            ..Self::text(title, width)
        }
    }
}

type Cell = Rc<dyn Fn(usize, usize) -> SharedString>;
type SortHandler = Rc<dyn Fn(Sort, &mut Window, &mut App)>;

/// A table that only builds the rows on screen. The caller sorts the data; the table
/// shows the current order and reports header clicks.
#[derive(IntoElement)]
pub struct Table {
    id: ElementId,
    columns: Rc<[Column]>,
    rows: usize,
    sort: Sort,
    cell: Cell,
    on_sort: Option<SortHandler>,
}

impl Table {
    /// `cell` is called with the row and column indices.
    pub fn new(
        id: impl Into<ElementId>,
        columns: Vec<Column>,
        rows: usize,
        sort: Sort,
        cell: impl Fn(usize, usize) -> SharedString + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            columns: columns.into(),
            rows,
            sort,
            cell: Rc::new(cell),
            on_sort: None,
        }
    }

    pub fn on_sort(mut self, handler: impl Fn(Sort, &mut Window, &mut App) + 'static) -> Self {
        self.on_sort = Some(Rc::new(handler));
        self
    }
}

fn cell_box(column: &Column, content: SharedString) -> gpui::Div {
    div()
        .w(px(column.width))
        .flex_shrink_0()
        .px_2()
        .truncate()
        .when(column.numeric, |cell| cell.text_right())
        .child(content)
}

impl RenderOnce for Table {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = CosmicTheme::get(cx);
        let layer = theme.primary(false);
        let (divider, hover) = (rgba(layer.divider), rgba(theme.list_button.hover));
        let row_radius = radius(theme.radius_s());

        let Self {
            id,
            columns,
            rows,
            sort,
            cell,
            on_sort,
        } = self;

        let header = div().flex().border_b_1().border_color(divider).children(
            columns.iter().enumerate().map(|(index, column)| {
                let arrow = match (sort.column == index, sort.descending) {
                    (false, _) => "",
                    (true, false) => " ▲",
                    (true, true) => " ▼",
                };
                let columns = columns.clone();
                let on_sort = on_sort.clone();
                cell_box(column, format!("{}{arrow}", column.title).into())
                    .id(("header", index))
                    .py_1()
                    .font_weight(gpui::FontWeight::BOLD)
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        if let Some(on_sort) = &on_sort {
                            on_sort(sort.clicked(index, &columns), window, cx);
                        }
                    })
            }),
        );

        let body = uniform_list("rows", rows, move |range, _, _| {
            range
                .map(|row| {
                    div()
                        .id(("row", row))
                        .flex()
                        .py_1()
                        .rounded(row_radius)
                        .hover(move |style| style.bg(hover))
                        .children(
                            columns
                                .iter()
                                .enumerate()
                                .map(|(column, spec)| cell_box(spec, cell(row, column))),
                        )
                })
                .collect()
        })
        .flex_1();

        div()
            .id(id)
            .flex()
            .flex_col()
            .size_full()
            .child(header)
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn columns() -> Vec<Column> {
        vec![Column::text("Name", 100.0), Column::number("CPU", 60.0)]
    }

    #[test]
    fn clicking_the_sorted_column_reverses_it() {
        let sort = Sort {
            column: 1,
            descending: true,
        };
        assert!(!sort.clicked(1, &columns()).descending);
    }

    #[test]
    fn numbers_start_largest_first_and_text_starts_a_to_z() {
        let by_name = Sort {
            column: 0,
            descending: false,
        };
        let by_cpu = by_name.clicked(1, &columns());
        assert_eq!((by_cpu.column, by_cpu.descending), (1, true));
        assert_eq!(by_cpu.clicked(0, &columns()), by_name);
    }
}
