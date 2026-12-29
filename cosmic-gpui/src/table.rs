// SPDX-License-Identifier: MPL-2.0

use std::{path::PathBuf, rc::Rc};

use gpui::{
    App, Div, ElementId, IntoElement, MouseButton, Pixels, Point, RenderOnce, SharedString,
    Stateful, UniformListScrollHandle, Window, div, img, prelude::*, px, uniform_list,
};

use crate::theme::{CosmicTheme, radius, rgba};

/// Height of the header and of every row, so callers can size a table to its rows.
pub const ROW_HEIGHT: f32 = 32.0;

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
    /// `None` takes the space the other columns leave.
    pub width: Option<f32>,
    /// Numbers are right-aligned and sort largest first.
    pub numeric: bool,
    /// Cells show the image given by [`Table::icon`] instead of text.
    pub icon: bool,
}

impl Column {
    pub fn text(title: impl Into<SharedString>, width: f32) -> Self {
        Self {
            title: title.into(),
            width: Some(width),
            numeric: false,
            icon: false,
        }
    }

    /// A text column that takes the remaining space.
    pub fn fill(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            width: None,
            numeric: false,
            icon: false,
        }
    }

    /// A column of images.
    pub fn icon(title: impl Into<SharedString>, width: f32) -> Self {
        Self {
            icon: true,
            ..Self::text(title, width)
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
type Icon = Rc<dyn Fn(usize) -> Option<PathBuf>>;
type SortHandler = Rc<dyn Fn(Sort, &mut Window, &mut App)>;
type SelectHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type Highlight = Rc<dyn Fn(usize) -> bool>;
type Decorate = Rc<dyn Fn(usize, Stateful<Div>) -> Stateful<Div>>;
type ContextHandler = Rc<dyn Fn(usize, Point<Pixels>, &mut Window, &mut App)>;

/// A table that only builds the rows on screen. The caller sorts the data; the table
/// shows the current order and reports header clicks.
#[derive(IntoElement)]
pub struct Table {
    id: ElementId,
    columns: Rc<[Column]>,
    rows: usize,
    sort: Sort,
    cell: Cell,
    icon: Option<Icon>,
    on_sort: Option<SortHandler>,
    selected: Option<usize>,
    on_select: Option<SelectHandler>,
    on_activate: Option<SelectHandler>,
    scroll: Option<UniformListScrollHandle>,
    highlight: Option<Highlight>,
    on_context: Option<ContextHandler>,
    decorate: Option<Decorate>,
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
            icon: None,
            on_sort: None,
            selected: None,
            on_select: None,
            on_activate: None,
            scroll: None,
            highlight: None,
            on_context: None,
            decorate: None,
        }
    }

    /// The image for each row of an icon column.
    pub fn icon(mut self, icon: impl Fn(usize) -> Option<PathBuf> + 'static) -> Self {
        self.icon = Some(Rc::new(icon));
        self
    }

    pub fn selected(mut self, row: Option<usize>) -> Self {
        self.selected = row;
        self
    }

    pub fn on_select(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    /// Called for the second click of a double click on a row.
    pub fn on_activate(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_activate = Some(Rc::new(handler));
        self
    }

    /// Lets the caller scroll a row into view, for keyboard navigation.
    pub fn track_scroll(mut self, handle: &UniformListScrollHandle) -> Self {
        self.scroll = Some(handle.clone());
        self
    }

    /// Marks several rows as selected, for tables that allow more than one.
    pub fn highlight(mut self, highlight: impl Fn(usize) -> bool + 'static) -> Self {
        self.highlight = Some(Rc::new(highlight));
        self
    }

    /// Called when a row is pressed with the right button. The press goes no further.
    pub fn on_context(
        mut self,
        handler: impl Fn(usize, Point<Pixels>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_context = Some(Rc::new(handler));
        self
    }

    /// Adds to each row as it is built, such as to make it a drag source or target.
    pub fn decorate_row(
        mut self,
        decorate: impl Fn(usize, Stateful<Div>) -> Stateful<Div> + 'static,
    ) -> Self {
        self.decorate = Some(Rc::new(decorate));
        self
    }

    pub fn on_sort(mut self, handler: impl Fn(Sort, &mut Window, &mut App) + 'static) -> Self {
        self.on_sort = Some(Rc::new(handler));
        self
    }
}

/// A cell with its column's size and padding, and nothing in it yet.
fn cell_frame(column: &Column) -> gpui::Div {
    div()
        .map(|cell| match column.width {
            Some(width) => cell.w(px(width)).flex_shrink_0(),
            None => cell.flex_1().min_w_0(),
        })
        .px_2()
        .truncate()
        .when(column.numeric, |cell| cell.text_right())
}

fn cell_box(column: &Column, content: SharedString) -> gpui::Div {
    cell_frame(column).child(content)
}

impl RenderOnce for Table {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = CosmicTheme::get(cx);
        let layer = theme.primary(false);
        let (divider, hover) = (rgba(layer.divider), rgba(theme.list_button.hover));
        let row_radius = radius(theme.radius_s());
        let (accent, on_accent) = (rgba(theme.accent_color()), rgba(theme.on_accent_color()));

        let Self {
            id,
            columns,
            rows,
            sort,
            cell,
            icon,
            on_sort,
            selected,
            on_select,
            on_activate,
            scroll,
            highlight,
            on_context,
            decorate,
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
                    .h(px(ROW_HEIGHT))
                    .line_height(px(ROW_HEIGHT))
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
                    let item = div()
                        .id(("row", row))
                        .flex()
                        .w_full()
                        .h(px(ROW_HEIGHT))
                        .items_center()
                        .rounded(row_radius)
                        .map(|item| {
                            if selected == Some(row)
                                || highlight.as_ref().is_some_and(|marked| marked(row))
                            {
                                item.bg(accent).text_color(on_accent)
                            } else {
                                item.hover(move |style| style.bg(hover))
                            }
                        })
                        .when_some(on_context.clone(), |item, on_context| {
                            item.on_mouse_down(MouseButton::Right, move |event, window, cx| {
                                cx.stop_propagation();
                                on_context(row, event.position, window, cx);
                            })
                        })
                        .when(on_select.is_some() || on_activate.is_some(), |item| {
                            let on_select = on_select.clone();
                            let on_activate = on_activate.clone();
                            item.on_click(move |event, window, cx| {
                                if event.click_count() == 2
                                    && let Some(on_activate) = &on_activate
                                {
                                    on_activate(row, window, cx);
                                } else if let Some(on_select) = &on_select {
                                    on_select(row, window, cx);
                                }
                            })
                        })
                        .children(columns.iter().enumerate().map(|(column, spec)| {
                            if spec.icon {
                                let source = icon.as_ref().and_then(|icon| icon(row));
                                cell_frame(spec)
                                    .children(source.map(|path| img(path).size(px(24.0))))
                            } else {
                                cell_box(spec, cell(row, column))
                            }
                        }));
                    match &decorate {
                        Some(decorate) => decorate(row, item),
                        None => item,
                    }
                })
                .collect()
        })
        .flex_1()
        .map(|list| match &scroll {
            Some(handle) => list.track_scroll(handle),
            None => list,
        });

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
