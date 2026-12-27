use super::TableState;
use crate::{
    Root,
    table::{Column, DataTable, TableDelegate},
};
use gpui::{
    App, AppContext as _, Context, Entity, Focusable as _, IntoElement, ParentElement as _, Render,
    Styled as _, TestAppContext, VisualTestContext, Window, div,
};

/// A 3x3 table with empty cells and every other delegate setting left at its default.
struct Grid;

impl TableDelegate for Grid {
    fn columns_count(&self, _: &App) -> usize {
        3
    }

    fn rows_count(&self, _: &App) -> usize {
        3
    }

    fn column(&self, ix: usize, _: &App) -> Column {
        Column::new(format!("c{ix}"), format!("C{ix}"))
    }

    fn render_td(
        &mut self,
        _: usize,
        _: usize,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        div()
    }
}

/// Window content that draws the table, so its key bindings are live.
struct TableView(Entity<TableState<Grid>>);

impl Render for TableView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(DataTable::new(&self.0))
    }
}

/// Catches `state.rs:action_select_next_col` treating "no column selected" as "column 0 selected",
/// which makes the first Right press skip the first column while Down starts at the first row.
#[gpui::test]
fn first_arrow_press_selects_the_first_row_or_column(cx: &mut TestAppContext) {
    cx.update(crate::init);
    for (key, expected) in [("down", (Some(0), None)), ("right", (None, Some(0)))] {
        let mut table = None;
        let window = cx.add_window(|window, cx| {
            let state = cx.new(|cx| TableState::new(Grid, window, cx));
            table = Some(state.clone());
            let view = cx.new(|_| TableView(state));
            Root::new(view, window, cx).bordered(false)
        });
        let table = table.unwrap();
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            let handle = table.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        });
        cx.run_until_parked();
        cx.simulate_keystrokes(key);
        let selected = cx.update(|_, cx| {
            let state = table.read(cx);
            (state.selected_row(), state.selected_col())
        });
        assert_eq!(selected, expected, "first press of {key}");
    }
}
