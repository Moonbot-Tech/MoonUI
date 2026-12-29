//! Virtualized data tables, retained selection and column interactions.

use std::{cell::Cell, collections::HashMap, rc::Rc};

use gpui::prelude::FluentBuilder;
use gpui::*;

use crate::{ActiveTheme as _, window_ext::WindowExt as _};

use super::{
    background::MoonBackgroundPolicy,
    context_menu::MoonContextMenuWindowExt as _,
    dropdown::MoonMenuItem,
    foundation::selected_background,
    scroll_area::{
        MOON_SCROLLBAR_TRACK, MoonScrollAxis, MoonScrollbarVisibility,
        moon_horizontal_track_is_drawn, moon_scrollbar_overlay_with_palette,
    },
    table::{
        MoonTableAlign, MoonTableCell, MoonTableColumn, MoonTableRow, MoonTableStyle,
        VisibleColumns,
    },
    theme::{MoonTheme, MoonThemeTokens},
    tokens::{MoonPalette, MoonRect, MoonTone, rgba_from},
    virtual_list::{MoonVirtualList, MoonVirtualListScrollHandle},
};

mod column_layout;
mod drag;
mod header;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MoonDataTableContextTarget {
    Table,
    Row(usize),
    Column(usize),
    Cell(usize, usize),
}

#[derive(Clone, Debug)]
pub struct MoonDataTableContext {
    pub target: MoonDataTableContextTarget,
    pub position: Point<Pixels>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MoonDataTableEvent {
    SelectRow(usize),
    SelectColumn(usize),
    SelectCell(usize, usize),
    DoubleClickedRow(usize),
    DoubleClickedCell(usize, usize),
    RightClickedRow(Option<usize>),
    RightClickedColumn(usize),
    RightClickedCell(usize, usize),
}

type MoonDataRowHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type MoonDataColumnHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type MoonDataCellHandler = Rc<dyn Fn(usize, usize, &mut Window, &mut App)>;
/// Callback for a table-wide action that carries no row or column index.
type MoonDataActionHandler = Rc<dyn Fn(&mut Window, &mut App)>;
type MoonDataContextMenuBuilder =
    Rc<dyn Fn(&MoonDataTableContextTarget, &mut Window, &mut App) -> Vec<MoonMenuItem>>;

/// Minimum logical column width used by drag resizing and render-time fitting.
const MIN_COLUMN_WIDTH: f32 = 40.0;

/// Alpha of the `overlay` wash a faceted table row shows under the pointer.
const FACET_ROW_HOVER_ALPHA: f32 = 0.04;

/// Resolve the fill a table row shows under the pointer under the Facet skin.
///
/// A faceted table lets the surface under it show through, so its hover is a translucent wash
/// over that surface rather than an opaque row colour.
///
/// # Arguments
///
/// * `tokens` - Active theme tokens; supply the skin and the palette.
///
/// # Returns
///
/// The hover fill, or `None` under the Flat skin, where the row keeps the theme's `table_hover`
/// role.
fn facet_row_hover(tokens: &MoonThemeTokens) -> Option<Hsla> {
    tokens
        .skin
        .is_facet()
        .then(|| rgba_from(tokens.palette.overlay, FACET_ROW_HOVER_ALPHA))
}

/// Return whether one keystroke is the platform's exact Select All shortcut.
///
/// # Arguments
///
/// * `key` - Normalized GPUI key name.
/// * `modifiers` - Modifiers carried by the same key-down event.
///
/// # Returns
///
/// `true` for Ctrl+A on Windows/Linux or Command+A on macOS, without extra modifiers.
fn is_select_all_shortcut(key: &str, modifiers: Modifiers) -> bool {
    key == "a" && modifiers == Modifiers::secondary_key()
}

/// How to handle columns wider than the viewport. In either policy spare room
/// goes to untouched columns, then declared fillers, then all saved columns.
/// Only growable columns participate, in proportion to their widths.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MoonDataTableWidthPolicy {
    /// Shrink overflowing columns to fit whenever their minimum widths permit.
    #[default]
    Fit,
    /// Preserve widths when their sum exceeds the viewport and expose the overflow to scrolling.
    Preserve,
}

#[derive(Clone)]
pub struct MoonDataTableColumn {
    pub key: SharedString,
    pub title: SharedString,
    /// Hover text for the header cell, e.g. the raw schema name behind a translated title.
    /// `None` renders the bare title as before.
    pub tooltip: Option<SharedString>,
    /// Base column width in logical design pixels.
    ///
    /// `MoonDataTable` treats this value as the proportional weight for auto-width layout. A wider viewport scales eligible columns up. A narrower viewport follows
    /// [`MoonDataTableWidthPolicy`]: fit mode shrinks render copies toward each column's minimum
    /// ([`Self::min_width`], never below [`MIN_COLUMN_WIDTH`]), while preserve mode leaves the
    /// declared or retained widths to horizontal scrolling.
    pub width: f32,
    /// Narrowest width fit mode may shrink this column to, in logical design pixels.
    ///
    /// `0.0` (the default) keeps the shared [`MIN_COLUMN_WIDTH`]. A caller that knows how wide its
    /// content is — the widest figure in a numeric column — sets it so a narrow viewport shrinks
    /// the column toward that figure and stops there instead of cutting it. Spare space can
    /// still grow a narrower column proportionally. Fit may raise a column to its minimum
    /// when the viewport shrinks. A Fit drag scrolls once its neighbours reach their
    /// minimums. In an overflowing Fit table the dragged column also stops at its
    /// minimum. A column already narrower keeps its starting width as the floor.
    /// Preserve ignores per-column minimums.
    pub min_width: f32,
    /// Share spare width with other fillers when no untouched column can grow.
    pub fill: bool,
    /// Exclude this column from growth even when every visible width is saved.
    /// Fit mode can still shrink it. The [`Self::fill`] and [`Self::no_grow`] builders
    /// are mutually exclusive and the last call wins.
    pub no_grow: bool,
    pub align: MoonTableAlign,
    pub sortable: bool,
    pub resizable: bool,
    pub movable: bool,
    pub fixed_left: bool,
    /// Whether the column has a retained user width.
    ///
    /// These widths stay fixed while an untouched column can grow. Otherwise eligible
    /// [`Self::fill`] columns share the spare width, or all growable columns if none fill.
    pub user_sized: bool,
}

impl MoonDataTableColumn {
    pub fn new(key: impl Into<SharedString>, title: impl Into<SharedString>, width: f32) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            tooltip: None,
            width,
            min_width: 0.0,
            fill: false,
            no_grow: false,
            align: MoonTableAlign::Left,
            sortable: false,
            resizable: true,
            movable: true,
            fixed_left: false,
            user_sized: false,
        }
    }

    pub fn right(mut self) -> Self {
        self.align = MoonTableAlign::Right;
        self
    }

    /// Center the header and every cell of this column.
    pub fn center(mut self) -> Self {
        self.align = MoonTableAlign::Center;
        self
    }

    /// Give this column priority over other saved widths once no untouched column
    /// can grow. Clears [`Self::no_grow`] and returns the updated column.
    pub fn fill(mut self) -> Self {
        self.fill = true;
        self.no_grow = false;
        self
    }

    /// Opt this column out of proportional auto-width stretching and clear [`Self::fill`].
    pub fn no_grow(mut self) -> Self {
        self.no_grow = true;
        self.fill = false;
        self
    }

    /// Attach a hover tooltip to the header cell.
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    pub fn sortable(mut self, sortable: bool) -> Self {
        self.sortable = sortable;
        self
    }

    pub fn fixed_left(mut self) -> Self {
        self.fixed_left = true;
        self
    }

    /// Set the narrowest width fit mode may shrink this column to; see [`Self::min_width`].
    pub fn min_width(mut self, min_width: f32) -> Self {
        self.min_width = min_width;
        self
    }

    /// The column's fit-mode minimum: the caller's [`Self::min_width`], never below
    /// [`MIN_COLUMN_WIDTH`].
    fn floor(&self) -> f32 {
        self.min_width.max(MIN_COLUMN_WIDTH)
    }

    /// Use the resolved width directly so flex cannot reclaim space during a drag.
    fn as_table_column(&self) -> MoonTableColumn {
        MoonTableColumn::new(self.title.clone(), self.width).align(self.align)
    }
}

pub struct MoonDataCell {
    cell: MoonTableCell,
}

impl MoonDataCell {
    pub fn text(text: impl Into<SharedString>) -> Self {
        Self {
            cell: MoonTableCell::text(text, MoonTone::Default, 400.0),
        }
    }

    /// Custom cell content (clickable text, badges, buttons, …). The cell's text
    /// style (font size/line height/weight, tone/color) is applied to the cell
    /// container and reaches the content through the GPUI style cascade, so plain
    /// text children render exactly like [`Self::text`] cells; children with
    /// explicit text styles override it.
    pub fn element(element: impl IntoElement + 'static) -> Self {
        Self {
            cell: MoonTableCell::element(element),
        }
    }

    /// Supply hover text for a custom element cell. Text cells show their own full text
    /// automatically when it overflows.
    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.cell = self.cell.tooltip(text.into());
        self
    }

    /// Show the supplied custom-cell caption only if it overflows the laid-out content.
    pub fn overflow_tooltip(self, text: impl Into<SharedString>) -> Self {
        self.overflow_tooltip_with_inset(text, px(0.0), px(0.0))
    }

    /// Show an overflow tooltip when a leading decoration leaves too little room for the caption.
    /// The inset includes its gap and applies only if the minimum caption width also fits.
    pub fn overflow_tooltip_with_inset(
        mut self,
        text: impl Into<SharedString>,
        inset: Pixels,
        minimum_caption: Pixels,
    ) -> Self {
        self.cell = self
            .cell
            .overflow_tooltip(text.into(), inset, minimum_caption);
        self
    }

    pub fn tone(mut self, tone: MoonTone) -> Self {
        self.cell = self.cell.tone(tone);
        self
    }

    pub fn text_color(mut self, color: u32) -> Self {
        self.cell = self.cell.text_color(color);
        self
    }

    pub fn weight(mut self, weight: f32) -> Self {
        self.cell = self.cell.weight(weight);
        self
    }

    /// Base (unscaled) font size — scaled with `tokens.font()` at render time.
    /// Pass design-reference values, never pre-scaled ones (double scaling).
    pub fn font_size(mut self, font_size: f32) -> Self {
        self.cell = self.cell.font_size(font_size);
        self
    }

    /// Base (unscaled) line height — scaled at render like [`Self::font_size`].
    pub fn line_height(mut self, line_height: f32) -> Self {
        self.cell = self.cell.line_height(line_height);
        self
    }
}

/// One row handed to a [`MoonDataTable`] row builder.
///
/// CONSTRUCT IT THROUGH [`MoonDataRow::new`] AND THE BUILDERS, never a struct literal. `cells` and
/// `selected` are `pub` for the table's own internals to read back, which reads like an invitation
/// to build one field-by-field; it is not, and `banner` is deliberately private to say so. A
/// literal would break on the next field added here whatever that field's visibility is, so the
/// builder path is the only construction contract this type has ever been able to keep.
pub struct MoonDataRow {
    pub cells: Vec<MoonDataCell>,
    pub selected: bool,
    banner: Option<AnyElement>,
}

impl MoonDataRow {
    pub fn new(cells: impl IntoIterator<Item = MoonDataCell>) -> Self {
        Self {
            cells: cells.into_iter().collect(),
            selected: false,
            banner: None,
        }
    }

    /// Lay one element across the whole row, above the cells and outside their clipping.
    ///
    /// Forwards to [`MoonTableRow::banner`], which carries the contract: a section heading or any
    /// other row-wide statement, on a row whose cells are decorative. The cells are still emitted
    /// — they keep the column geometry and any background the row paints — the banner simply
    /// covers them.
    ///
    /// Args:
    ///     banner: The element to lay across the row.
    ///
    /// Returns:
    ///     The row, carrying the banner.
    pub fn banner(mut self, banner: impl IntoElement) -> Self {
        self.banner = Some(banner.into_any_element());
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    fn as_table_row(self) -> MoonTableRow {
        // A plain `match`, NOT `FluentBuilder::when_some`: that combinator is blanket-implemented
        // only for `IntoElement`, and `MoonTableRow` is a plain builder struct that is not an
        // element. Reaching for it here fails to compile with E0599 "trait bounds were not
        // satisfied" -- measured, after a review suggested exactly that swap.
        let row = MoonTableRow::new()
            .selected(self.selected)
            .cells(self.cells.into_iter().map(|cell| cell.cell));
        match self.banner {
            Some(banner) => row.banner(banner),
            None => row,
        }
    }
}

pub struct MoonDataTableState {
    pub selected_row: Option<usize>,
    pub selected_column: Option<usize>,
    pub selected_cell: Option<(usize, usize)>,
    pub sort_column: Option<SharedString>,
    pub sort_ascending: bool,
    pub column_order: Vec<SharedString>,
    /// Retained widths by key, before viewport growth or fit-mode shrinking.
    pub column_widths: HashMap<String, f32>,
    pub right_clicked_row: Option<usize>,
    pub right_clicked_column: Option<usize>,
    pub right_clicked_cell: Option<(usize, usize)>,
    pub context_menu: Option<MoonDataTableContext>,
    resize: Option<drag::ColumnResize>,
    /// Saved width and content floor before the caller learns the viewport.
    restored_floors: HashMap<SharedString, (f32, f32)>,
    resize_overflow: Option<drag::ResizeOverflow>,
    width_edits: drag::WidthEdits,
    horizontal_scroll_handle: ScrollHandle,
    viewport_width: f32,
}

impl EventEmitter<MoonDataTableEvent> for MoonDataTableState {}

impl MoonDataTableState {
    pub fn new() -> Self {
        Self {
            selected_row: None,
            selected_column: None,
            selected_cell: None,
            sort_column: None,
            sort_ascending: true,
            column_order: Vec::new(),
            column_widths: HashMap::new(),
            right_clicked_row: None,
            right_clicked_column: None,
            right_clicked_cell: None,
            context_menu: None,
            resize: None,
            restored_floors: HashMap::new(),
            resize_overflow: None,
            width_edits: drag::WidthEdits::default(),
            horizontal_scroll_handle: ScrollHandle::default(),
            viewport_width: 0.0,
        }
    }

    pub fn select_row(&mut self, row: Option<usize>, cx: &mut Context<Self>) {
        self.selected_row = row;
        if let Some(row) = row {
            let column = self.selected_column.unwrap_or(0);
            self.selected_cell = Some((row, column));
            cx.emit(MoonDataTableEvent::SelectRow(row));
        }
    }

    pub fn select_column(&mut self, column: Option<usize>, cx: &mut Context<Self>) {
        self.selected_column = column;
        if let Some(column) = column {
            let row = self.selected_row.unwrap_or(0);
            self.selected_cell = Some((row, column));
            cx.emit(MoonDataTableEvent::SelectColumn(column));
        }
    }

    pub fn select_cell(&mut self, row: usize, column: usize, cx: &mut Context<Self>) {
        self.selected_row = Some(row);
        self.selected_column = Some(column);
        self.selected_cell = Some((row, column));
        cx.emit(MoonDataTableEvent::SelectCell(row, column));
    }

    pub fn move_selection(
        &mut self,
        row_delta: isize,
        column_delta: isize,
        rows: usize,
        columns: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some((row, column)) =
            self.apply_selection_delta(row_delta, column_delta, rows, columns)
        {
            cx.emit(MoonDataTableEvent::SelectCell(row, column));
        }
    }

    pub fn apply_selection_delta(
        &mut self,
        row_delta: isize,
        column_delta: isize,
        rows: usize,
        columns: usize,
    ) -> Option<(usize, usize)> {
        if rows == 0 || columns == 0 {
            self.selected_row = None;
            self.selected_column = None;
            self.selected_cell = None;
            return None;
        }

        let row = self
            .selected_row
            .unwrap_or(0)
            .saturating_add_signed(row_delta)
            .min(rows - 1);
        let column = self
            .selected_column
            .unwrap_or(0)
            .saturating_add_signed(column_delta)
            .min(columns - 1);
        self.selected_row = Some(row);
        self.selected_column = Some(column);
        self.selected_cell = Some((row, column));
        Some((row, column))
    }

    pub fn horizontal_scroll_handle(&self) -> ScrollHandle {
        self.horizontal_scroll_handle.clone()
    }

    pub fn viewport_width(&self) -> f32 {
        self.viewport_width
    }

    /// Record the measured width and resume fitting a released drag when it changes.
    /// Returns whether the change warrants a new layout.
    pub fn set_viewport_width(&mut self, width: f32) -> bool {
        let width = width.max(0.0);
        if (self.viewport_width - width).abs() <= 0.5 {
            return false;
        }
        self.viewport_width = width;
        self.resize_overflow = None;
        true
    }

    pub fn open_context_menu(
        &mut self,
        target: MoonDataTableContextTarget,
        position: Point<Pixels>,
    ) {
        self.context_menu = Some(MoonDataTableContext {
            target: target.clone(),
            position,
        });
        self.right_clicked_row = None;
        self.right_clicked_column = None;
        self.right_clicked_cell = None;
        match target {
            MoonDataTableContextTarget::Table => {}
            MoonDataTableContextTarget::Row(row) => {
                self.right_clicked_row = Some(row);
            }
            MoonDataTableContextTarget::Column(column) => {
                self.right_clicked_column = Some(column);
            }
            MoonDataTableContextTarget::Cell(row, column) => {
                self.right_clicked_cell = Some((row, column));
            }
        }
    }

    pub fn close_context_menu(&mut self) {
        self.context_menu = None;
        self.right_clicked_row = None;
        self.right_clicked_column = None;
        self.right_clicked_cell = None;
    }

    pub fn set_sort(&mut self, column: impl Into<SharedString>, ascending: bool) {
        self.sort_column = Some(column.into());
        self.sort_ascending = ascending;
    }

    pub fn toggle_sort(&mut self, column: impl Into<SharedString>) {
        let column = column.into();
        if self.sort_column.as_ref() == Some(&column) {
            self.sort_ascending = !self.sort_ascending;
        } else {
            self.sort_column = Some(column);
            self.sort_ascending = true;
        }
    }

    /// Save a width by key, clamped to the shared minimum. On a measured table
    /// a trailing filler can give space back to the edited column.
    pub fn set_column_width(&mut self, key: impl Into<String>, width: f32) {
        let key = key.into();
        let width = width.max(MIN_COLUMN_WIDTH);
        let prior = self.column_widths.insert(key.clone(), width);
        if self.viewport_width > 0.0 {
            self.width_edits.set(self.viewport_width, key, prior, width);
        }
    }

    pub fn set_column_order(&mut self, order: impl IntoIterator<Item = SharedString>) {
        self.column_order = order.into_iter().collect();
    }

    pub fn move_column_before(
        &mut self,
        source: &SharedString,
        target: &SharedString,
        all_columns: impl IntoIterator<Item = SharedString>,
    ) -> bool {
        if source == target {
            return false;
        }
        if self.column_order.is_empty() {
            self.column_order = all_columns.into_iter().collect();
        }

        let Some(source_ix) = self.column_order.iter().position(|key| key == source) else {
            return false;
        };
        let source_key = self.column_order.remove(source_ix);
        // `target_ix` is found AFTER removing the source, so it already accounts for the shift.
        // Inserting at it places the source immediately before the target. (A previous
        // `if source_ix < target_ix { target_ix -= 1 }` adjustment double-counted the removal,
        // which shifted right-ward moves one slot too far left — columns could only move left.)
        let Some(target_ix) = self.column_order.iter().position(|key| key == target) else {
            self.column_order.push(source_key);
            return true;
        };
        self.column_order.insert(target_ix, source_key);
        true
    }
}

impl Default for MoonDataTableState {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(IntoElement)]
/// A virtualized data table with configurable selection ownership and column layout.
pub struct MoonDataTable {
    id: SharedString,
    bounds: Option<MoonRect>,
    columns: Vec<MoonDataTableColumn>,
    row_count: usize,
    row_height: Option<f32>,
    header_height: Option<f32>,
    state: Option<Entity<MoonDataTableState>>,
    render_row: Rc<dyn Fn(usize, &mut Window, &mut App) -> MoonDataRow>,
    scroll_handle: Option<MoonVirtualListScrollHandle>,
    style: Option<MoonTableStyle>,
    background_policy: MoonBackgroundPolicy,
    controlled_row_selection: bool,
    cell_selectable: bool,
    column_selectable: bool,
    row_header: bool,
    row_header_width: f32,
    width_policy: MoonDataTableWidthPolicy,
    horizontal_scrollbar_visibility: MoonScrollbarVisibility,
    on_select_row: Option<MoonDataRowHandler>,
    on_select_all_rows: Option<MoonDataActionHandler>,
    on_double_click_row: Option<MoonDataRowHandler>,
    on_right_click_row: Option<MoonDataRowHandler>,
    on_select_column: Option<MoonDataColumnHandler>,
    on_right_click_column: Option<MoonDataColumnHandler>,
    on_select_cell: Option<MoonDataCellHandler>,
    on_double_click_cell: Option<MoonDataCellHandler>,
    on_right_click_cell: Option<MoonDataCellHandler>,
    context_menu_builder: Option<MoonDataContextMenuBuilder>,
    on_sort: Option<Rc<dyn Fn(&SharedString, bool, &mut Window, &mut App)>>,
}

impl MoonDataTable {
    /// Create a data table backed by a lazy row renderer.
    ///
    /// # Arguments
    ///
    /// * `id` - Stable element identity used for retained table state.
    /// * `row_count` - Number of rows available to the virtual list.
    /// * `render_row` - Callback that constructs a row when it enters the visible range.
    ///
    /// # Returns
    ///
    /// A table with default styling, selection, and layout policies.
    pub fn new(
        id: impl Into<SharedString>,
        row_count: usize,
        render_row: impl Fn(usize, &mut Window, &mut App) -> MoonDataRow + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            bounds: None,
            columns: Vec::new(),
            row_count,
            row_height: None,
            header_height: None,
            state: None,
            render_row: Rc::new(render_row),
            scroll_handle: None,
            style: None,
            background_policy: MoonBackgroundPolicy::Opaque,
            controlled_row_selection: false,
            cell_selectable: false,
            column_selectable: true,
            row_header: false,
            row_header_width: 28.0,
            width_policy: MoonDataTableWidthPolicy::Fit,
            horizontal_scrollbar_visibility: MoonScrollbarVisibility::Hover,
            on_select_row: None,
            on_select_all_rows: None,
            on_double_click_row: None,
            on_right_click_row: None,
            on_select_column: None,
            on_right_click_column: None,
            on_select_cell: None,
            on_double_click_cell: None,
            on_right_click_cell: None,
            context_menu_builder: None,
            on_sort: None,
        }
    }

    pub fn bounds(mut self, bounds: MoonRect) -> Self {
        self.bounds = Some(bounds);
        self
    }

    pub fn columns(mut self, columns: impl IntoIterator<Item = MoonDataTableColumn>) -> Self {
        self.columns = columns.into_iter().collect();
        self
    }

    pub fn state(mut self, state: &Entity<MoonDataTableState>) -> Self {
        self.state = Some(state.clone());
        self
    }

    /// Sets an explicit row height, in unscaled design-reference pixels, overriding the density
    /// tier's own at every tier. Omitted, the row height follows the active density tier instead.
    pub fn row_height(mut self, row_height: f32) -> Self {
        self.row_height = Some(row_height);
        self
    }

    /// Sets an explicit header height, in unscaled design-reference pixels, overriding the
    /// density tier's own at every tier. Omitted, the header height follows the active density
    /// tier instead.
    pub fn header_height(mut self, header_height: f32) -> Self {
        self.header_height = Some(header_height);
        self
    }

    pub fn track_scroll(mut self, handle: &MoonVirtualListScrollHandle) -> Self {
        self.scroll_handle = Some(handle.clone());
        self
    }

    pub fn style(mut self, style: MoonTableStyle) -> Self {
        self.style = Some(style);
        self
    }

    pub fn background_policy(mut self, policy: MoonBackgroundPolicy) -> Self {
        self.background_policy = policy;
        self
    }

    /// Let rendered [`MoonDataRow::selected`] values exclusively own row highlighting.
    ///
    /// Controlled tables still emit click, double-click, sort, and context-menu callbacks, but
    /// they neither render nor mutate the retained row/cell selection and leave navigation keys
    /// available to the owning view.
    ///
    /// Args:
    ///     controlled: Whether the caller owns the complete row-selection state.
    ///
    /// Returns:
    ///     The updated table builder.
    pub fn controlled_row_selection(mut self, controlled: bool) -> Self {
        self.controlled_row_selection = controlled;
        self
    }

    pub fn cell_selectable(mut self, selectable: bool) -> Self {
        self.cell_selectable = selectable;
        self
    }

    pub fn column_selectable(mut self, selectable: bool) -> Self {
        self.column_selectable = selectable;
        self
    }

    pub fn row_header(mut self, row_header: bool) -> Self {
        self.row_header = row_header;
        self
    }

    pub fn row_header_width(mut self, width: f32) -> Self {
        self.row_header_width = width.max(18.0);
        self
    }

    /// Set how column widths behave when their sum exceeds the viewport.
    ///
    /// Args:
    ///     policy: Fit-to-viewport or scrollable preserve-width behavior.
    ///
    /// Returns:
    ///     The updated table builder.
    pub fn width_policy(mut self, policy: MoonDataTableWidthPolicy) -> Self {
        self.width_policy = policy;
        self
    }

    /// Set the horizontal scrollbar presentation policy.
    ///
    /// Args:
    ///     visibility: Shared MoonUI scrollbar visibility mode.
    ///
    /// Returns:
    ///     The updated table builder.
    pub fn horizontal_scrollbar_visibility(mut self, visibility: MoonScrollbarVisibility) -> Self {
        self.horizontal_scrollbar_visibility = visibility;
        self
    }

    pub fn on_select_row(
        mut self,
        handler: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_select_row = Some(Rc::new(handler));
        self
    }

    /// Handle the platform's Select All shortcut while this table owns focus.
    ///
    /// The table prevents the default action and stops propagation only after invoking the
    /// callback. Tables without this callback leave Ctrl+A or Command+A available to their parent.
    ///
    /// # Arguments
    ///
    /// * `handler` - Callback that selects rows in caller-owned state.
    ///
    /// # Returns
    ///
    /// The updated table builder.
    pub fn on_select_all_rows(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_select_all_rows = Some(Rc::new(handler));
        self
    }

    pub fn on_double_click_row(
        mut self,
        handler: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_double_click_row = Some(Rc::new(handler));
        self
    }

    pub fn on_right_click_row(
        mut self,
        handler: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_right_click_row = Some(Rc::new(handler));
        self
    }

    pub fn on_select_column(
        mut self,
        handler: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_select_column = Some(Rc::new(handler));
        self
    }

    pub fn on_right_click_column(
        mut self,
        handler: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_right_click_column = Some(Rc::new(handler));
        self
    }

    pub fn on_select_cell(
        mut self,
        handler: impl Fn(usize, usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_select_cell = Some(Rc::new(handler));
        self
    }

    pub fn on_double_click_cell(
        mut self,
        handler: impl Fn(usize, usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_double_click_cell = Some(Rc::new(handler));
        self
    }

    pub fn on_right_click_cell(
        mut self,
        handler: impl Fn(usize, usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_right_click_cell = Some(Rc::new(handler));
        self
    }

    pub fn context_menu(
        mut self,
        builder: impl Fn(&MoonDataTableContextTarget, &mut Window, &mut App) -> Vec<MoonMenuItem>
        + 'static,
    ) -> Self {
        self.context_menu_builder = Some(Rc::new(builder));
        self
    }

    pub fn on_sort(
        mut self,
        handler: impl Fn(&SharedString, bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_sort = Some(Rc::new(handler));
        self
    }

    /// Resolve columns in the exact order the table renders, including retained drag order,
    /// fixed-left precedence, and user widths.
    ///
    /// Args:
    ///     columns: Current caller-provided column descriptors in source order.
    ///     state: Retained table state containing drag order and resized widths.
    ///
    /// Returns:
    ///     Render-ordered descriptors suitable for matching auxiliary projections to the table.
    pub fn ordered_columns(
        columns: Vec<MoonDataTableColumn>,
        state: &MoonDataTableState,
    ) -> Vec<MoonDataTableColumn> {
        column_layout::ordered_columns(columns, state)
    }

    /// Apply header selection and sorting while preserving controlled-selection ownership.
    #[allow(clippy::too_many_arguments)]
    fn handle_header_click(
        state: &Entity<MoonDataTableState>,
        column_ix: usize,
        key: &SharedString,
        sortable: bool,
        column_selectable: bool,
        controlled_row_selection: bool,
        on_select_column: Option<&MoonDataColumnHandler>,
        on_sort: Option<&Rc<dyn Fn(&SharedString, bool, &mut Window, &mut App)>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if column_selectable {
            if !controlled_row_selection {
                state.update(cx, |state, cx| {
                    state.select_column(Some(column_ix), cx);
                    cx.notify();
                });
            }
            if let Some(on_select_column) = on_select_column {
                on_select_column(column_ix, window, cx);
            }
        }
        if sortable {
            state.update(cx, |state, _| state.toggle_sort(key.clone()));
            let ascending = state.read(cx).sort_ascending;
            if let Some(on_sort) = on_sort {
                on_sort(key, ascending, window, cx);
            }
        }
    }

    /// Open a root-owned context menu and clear retained context state on dismissal.
    fn show_context_menu_layer(
        id: &SharedString,
        state: &Entity<MoonDataTableState>,
        target: MoonDataTableContextTarget,
        position: Point<Pixels>,
        context_menu_builder: Option<&MoonDataContextMenuBuilder>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(builder) = context_menu_builder else {
            return;
        };
        let items = builder(&target, window, cx);
        if items.is_empty() {
            return;
        }
        let state = state.clone();
        window.open_moon_context_menu_with_dismiss(
            cx,
            format!("{id}:context-menu"),
            position,
            items,
            180.0,
            move |window, cx| {
                state.update(cx, |state, cx| {
                    state.close_context_menu();
                    cx.notify();
                });
                window.close_context_menu(cx);
            },
        );
    }
}

impl RenderOnce for MoonDataTable {
    /// Render the configured table into the active GPUI window.
    ///
    /// # Arguments
    ///
    /// * `window` - Active GPUI window.
    /// * `cx` - Application context.
    ///
    /// # Returns
    ///
    /// The complete virtualized table element.
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = MoonPalette::active(cx);
        let tokens = MoonTheme::active_tokens(cx);
        let style = self
            .style
            .unwrap_or_else(|| MoonTableStyle::for_palette(p))
            .themed(p);
        let state = self.state.unwrap_or_else(|| {
            window.use_keyed_state(
                ElementId::from(SharedString::from(format!("{}:state", self.id))),
                cx,
                |_, _| MoonDataTableState::default(),
            )
        });
        let render_row = self.render_row.clone();
        let row_height = self.row_height.map_or_else(
            || tokens.table_row_height(),
            |h| tokens.fit_height(h, 14.0, 5.5),
        );
        let header_height = self.header_height.map_or_else(
            || tokens.table_header_height(),
            |h| tokens.fit_height(h, 11.0, 7.5),
        );
        let id = self.id.clone();
        let state_for_rows = state.clone();
        let background_policy = self.background_policy;
        let cell_selectable = self.cell_selectable;
        let column_selectable = self.column_selectable;
        let row_header = self.row_header;
        let row_header_width = if row_header {
            tokens.ui(self.row_header_width)
        } else {
            0.0
        };
        let horizontal_scroll_handle = state.read(cx).horizontal_scroll_handle();
        let viewport_from_scroll = f32::from(horizontal_scroll_handle.bounds().size.width).max(0.0);
        let viewport_from_state = state.read(cx).viewport_width();
        let viewport_width = viewport_from_scroll.max(viewport_from_state);
        let width_policy = self.width_policy;
        let horizontal_scrollbar_visibility = self.horizontal_scrollbar_visibility;
        // Height the pinned horizontal track occupies, or 0.0 when no track is drawn.
        //
        // The track is an absolute overlay at the root's bottom edge and reserves no layout
        // height (`scroll_area.rs`, the `h-track` child), so a rows area pinned to `bottom(0)`
        // ends UNDER it. Mid-list that is invisible — the user scrolls past it — but at the end
        // of the scroll range the last row can never be moved out from under the track, which is
        // the whole bug this inset fixes.
        //
        // The condition is not restated here: it is the SAME function the overlay itself asks,
        // on the SAME handle it is handed below, so the gutter and the track appear and vanish
        // together and cannot drift apart. A table that does not overflow keeps its rows flush
        // with the root bottom and gains no permanent dead band.
        let horizontal_track_gutter = if moon_horizontal_track_is_drawn(
            &horizontal_scroll_handle,
            horizontal_scrollbar_visibility,
        ) {
            tokens.ui(MOON_SCROLLBAR_TRACK)
        } else {
            0.0
        };
        // Original column order (by key) BEFORE reordering — `render_row` returns cells in
        // this order. After columns are reordered (drag), the body cells must be permuted to
        // match, otherwise only the header moves while cell content stays in place.
        let original_keys: Vec<SharedString> = self
            .columns
            .iter()
            .map(|column| column.key.clone())
            .collect();
        let available = viewport_width - f32::from(window.pixel_snap(px(row_header_width)));
        let columns = state
            .read(cx)
            .layout_columns(self.columns, available, width_policy, window);
        // A scrolling caller can use the saved width as its Fit minimum once
        // measured. Capture the original content floor for the first inward drag.
        let restored_floors = (viewport_from_state == 0.0).then(|| {
            columns
                .iter()
                .filter(|c| c.user_sized && c.width > c.floor())
                .map(|c| (c.key.clone(), (c.width, c.min_width)))
                .collect()
        });
        // Permutation: displayed column position -> index of that column in the original
        // (render_row) order. Used to reorder each row's cells in lockstep with the header.
        let cell_perm: Rc<Vec<usize>> = Rc::new(
            columns
                .iter()
                .map(|column| {
                    original_keys
                        .iter()
                        .position(|key| key == &column.key)
                        .unwrap_or(0)
                })
                .collect(),
        );
        let table_columns: Rc<[MoonTableColumn]> = columns
            .iter()
            .map(MoonDataTableColumn::as_table_column)
            .collect();
        let row_columns = table_columns.clone();
        let columns_min_width = columns.iter().map(|column| column.width).sum::<f32>();
        let table_min_width = (columns_min_width + row_header_width).max(1.0);
        let on_select_row = self.on_select_row.clone();
        let on_select_all_rows = self.on_select_all_rows.clone();
        let on_double_click_row = self.on_double_click_row.clone();
        let on_right_click_row = self.on_right_click_row.clone();
        let on_select_column = self.on_select_column.clone();
        let on_right_click_column = self.on_right_click_column.clone();
        let on_select_cell = self.on_select_cell.clone();
        let on_double_click_cell = self.on_double_click_cell.clone();
        let on_right_click_cell = self.on_right_click_cell.clone();
        let context_menu_builder = self.context_menu_builder.clone();
        let on_sort = self.on_sort.clone();
        let controlled_row_selection = self.controlled_row_selection;
        let scroll_handle = self.scroll_handle.unwrap_or_else(|| {
            window
                .use_keyed_state(
                    ElementId::from(SharedString::from(format!("{id}:scroll"))),
                    cx,
                    |_, _| MoonVirtualListScrollHandle::new(),
                )
                .read(cx)
                .clone()
        });
        let focus_handle = window
            .use_keyed_state(
                ElementId::from(SharedString::from(format!("{id}:focus"))),
                cx,
                |_, cx| cx.focus_handle().tab_stop(true),
            )
            .read(cx)
            .clone();
        let row_count = self.row_count;
        let column_count = columns.len();
        let keyboard_state = state.clone();
        let keyboard_scroll = scroll_handle.clone();
        let table_context_state = state.clone();
        let table_context_builder = context_menu_builder.clone();
        let table_context_id = id.clone();
        let mut root = background_policy
            .apply(
                div()
                    .id(ElementId::from(id.clone()))
                    .relative()
                    .overflow_hidden(),
                style.body_bg,
                1.0,
            )
            .track_focus(&focus_handle)
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                let target = MoonDataTableContextTarget::Table;
                table_context_state.update(cx, |state, cx| {
                    state.open_context_menu(target.clone(), event.position);
                    cx.emit(MoonDataTableEvent::RightClickedRow(None));
                    cx.notify();
                });
                Self::show_context_menu_layer(
                    &table_context_id,
                    &table_context_state,
                    target,
                    event.position,
                    table_context_builder.as_ref(),
                    window,
                    cx,
                );
            })
            .on_key_down(move |event, window, cx| {
                if is_select_all_shortcut(event.keystroke.key.as_str(), event.keystroke.modifiers)
                    && let Some(on_select_all_rows) = &on_select_all_rows
                {
                    on_select_all_rows(window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if controlled_row_selection {
                    return;
                }
                let key = event.keystroke.key.as_str();
                let page_rows = {
                    let viewport_h =
                        f32::from(keyboard_scroll.0.borrow().base_handle.bounds().size.height);
                    (viewport_h / row_height).floor().max(1.0) as isize
                };
                let mut selected_row = None;
                let handled = match key {
                    "down" => {
                        keyboard_state.update(cx, |state, cx| {
                            state.move_selection(1, 0, row_count, column_count, cx);
                            selected_row = state.selected_row;
                            cx.notify();
                        });
                        true
                    }
                    "up" => {
                        keyboard_state.update(cx, |state, cx| {
                            state.move_selection(-1, 0, row_count, column_count, cx);
                            selected_row = state.selected_row;
                            cx.notify();
                        });
                        true
                    }
                    "right" => {
                        keyboard_state.update(cx, |state, cx| {
                            state.move_selection(0, 1, row_count, column_count, cx);
                            selected_row = state.selected_row;
                            cx.notify();
                        });
                        true
                    }
                    "left" => {
                        keyboard_state.update(cx, |state, cx| {
                            state.move_selection(0, -1, row_count, column_count, cx);
                            selected_row = state.selected_row;
                            cx.notify();
                        });
                        true
                    }
                    "home" => {
                        keyboard_state.update(cx, |state, cx| {
                            let column = state.selected_column.unwrap_or(0);
                            state.select_cell(0, column.min(column_count.saturating_sub(1)), cx);
                            selected_row = state.selected_row;
                            cx.notify();
                        });
                        true
                    }
                    "end" => {
                        keyboard_state.update(cx, |state, cx| {
                            let column = state.selected_column.unwrap_or(0);
                            state.select_cell(
                                row_count.saturating_sub(1),
                                column.min(column_count.saturating_sub(1)),
                                cx,
                            );
                            selected_row = state.selected_row;
                            cx.notify();
                        });
                        true
                    }
                    "pageup" | "page_up" => {
                        keyboard_state.update(cx, |state, cx| {
                            state.move_selection(-page_rows, 0, row_count, column_count, cx);
                            selected_row = state.selected_row;
                            cx.notify();
                        });
                        true
                    }
                    "pagedown" | "page_down" => {
                        keyboard_state.update(cx, |state, cx| {
                            state.move_selection(page_rows, 0, row_count, column_count, cx);
                            selected_row = state.selected_row;
                            cx.notify();
                        });
                        true
                    }
                    _ => false,
                };

                if handled {
                    if let Some(row) = selected_row {
                        keyboard_scroll.scroll_to_item(row, ScrollStrategy::Nearest);
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
            });
        if let Some(bounds) = self.bounds {
            root = root
                .absolute()
                .left(px(bounds.x))
                .top(px(bounds.y))
                .w(px(bounds.w))
                .h(px(bounds.h));
        } else {
            root = root.size_full();
        }

        let rows_id = id.clone();
        let rows_context_id = id.clone();
        let rows_context_builder = context_menu_builder.clone();
        // The list measures a fixed-height row twice before requesting its
        // visible range. Neither measurement needs cell contents.
        let visible = Rc::new(Cell::new(VisibleColumns::default()));
        let row_visible = visible.clone();
        let list_bounds = scroll_handle.0.borrow().base_handle.clone();
        let mut rows_list = MoonVirtualList::new(
            SharedString::from(format!("{id}:rows")),
            self.row_count,
            row_height,
            move |ix, window, cx| {
                let mut row = (render_row)(ix, window, cx);
                // Reorder cells to follow the (possibly drag-reordered) column order. Cells come
                // from `render_row` in the original column order; `cell_perm[d]` is the original
                // index of the column now displayed at position `d`. Skip if shapes disagree.
                if cell_perm.len() == row.cells.len() {
                    let mut taken: Vec<Option<MoonDataCell>> =
                        row.cells.drain(..).map(Some).collect();
                    row.cells = cell_perm
                        .iter()
                        .map(|&i| taken[i].take().unwrap_or_else(|| MoonDataCell::text("")))
                        .collect();
                }
                let selected_row =
                    !controlled_row_selection && state_for_rows.read(cx).selected_row == Some(ix);
                let selected_cell = if controlled_row_selection {
                    None
                } else {
                    state_for_rows.read(cx).selected_cell
                };
                row.selected = row.selected || selected_row;
                let row_selected = row.selected;

                let state_for_row_click = state_for_rows.clone();
                let state_for_row_right = state_for_rows.clone();
                let on_select_row = on_select_row.clone();
                let on_double_click_row = on_double_click_row.clone();
                let on_right_click_row = on_right_click_row.clone();
                let on_select_cell = on_select_cell.clone();
                let on_double_click_cell = on_double_click_cell.clone();
                let on_right_click_cell = on_right_click_cell.clone();
                let rows_id_for_cell = rows_id.clone();
                let table_id_for_row = rows_context_id.clone();
                let table_id_for_cells = rows_context_id.clone();
                let context_menu_builder_for_row = rows_context_builder.clone();
                let context_menu_builder_for_cells = rows_context_builder.clone();
                let state_for_cells = state_for_rows.clone();

                let tokens = MoonTheme::active_tokens(cx);
                let row_content = super::table::MoonTable::render_row_inline_with_cells(
                    &row_columns,
                    row_visible.get(),
                    row.as_table_row(),
                    ix,
                    row_height,
                    style,
                    p,
                    &tokens,
                    move |column_ix, cell| {
                        let mut cell = cell
                            .id(ElementId::from(SharedString::from(format!(
                                "{rows_id_for_cell}:cell:{ix}:{column_ix}"
                            ))))
                            .when(selected_cell == Some((ix, column_ix)), |this| {
                                this.bg(selected_background(p))
                            });

                        if cell_selectable {
                            let state_for_cell_click = state_for_cells.clone();
                            let state_for_cell_right = state_for_cells.clone();
                            let on_select_cell = on_select_cell.clone();
                            let on_double_click_cell = on_double_click_cell.clone();
                            let on_right_click_cell = on_right_click_cell.clone();
                            let table_id_for_cell = table_id_for_cells.clone();
                            let context_menu_builder_for_cell =
                                context_menu_builder_for_cells.clone();
                            cell = cell
                                .cursor_pointer()
                                .on_click(move |event, window, cx| {
                                    if !controlled_row_selection || event.click_count() == 2 {
                                        state_for_cell_click.update(cx, |state, cx| {
                                            if !controlled_row_selection {
                                                state.select_cell(ix, column_ix, cx);
                                            }
                                            if event.click_count() == 2 {
                                                cx.emit(MoonDataTableEvent::DoubleClickedCell(
                                                    ix, column_ix,
                                                ));
                                            }
                                            cx.notify();
                                        });
                                    }
                                    if let Some(on_select_cell) = &on_select_cell {
                                        on_select_cell(ix, column_ix, window, cx);
                                    }
                                    if event.click_count() == 2
                                        && let Some(on_double_click_cell) = &on_double_click_cell
                                    {
                                        on_double_click_cell(ix, column_ix, window, cx);
                                    }
                                    cx.stop_propagation();
                                })
                                .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                                    let target = MoonDataTableContextTarget::Cell(ix, column_ix);
                                    state_for_cell_right.update(cx, |state, cx| {
                                        state.open_context_menu(target.clone(), event.position);
                                        cx.emit(MoonDataTableEvent::RightClickedCell(
                                            ix, column_ix,
                                        ));
                                        cx.notify();
                                    });
                                    MoonDataTable::show_context_menu_layer(
                                        &table_id_for_cell,
                                        &state_for_cell_right,
                                        target,
                                        event.position,
                                        context_menu_builder_for_cell.as_ref(),
                                        window,
                                        cx,
                                    );
                                    if let Some(on_right_click_cell) = &on_right_click_cell {
                                        on_right_click_cell(ix, column_ix, window, cx);
                                    }
                                    cx.stop_propagation();
                                });
                        }

                        cell.into_any_element()
                    },
                )
                .absolute()
                .left(px(row_header_width))
                .top(px(0.0))
                .right(px(0.0));

                let mut row_el = div()
                    .id(ElementId::from(SharedString::from(format!(
                        "{rows_id}:row:{ix}"
                    ))))
                    .relative()
                    .w_full()
                    .h(px(row_height))
                    .cursor_pointer()
                    // `None` is the Flat skin, which keeps the theme's opaque hover role.
                    .map(|this| match facet_row_hover(&tokens) {
                        Some(hover) => this.hover(move |this| this.bg(hover)),
                        None => this.hover(|this| this.bg(cx.theme().table_hover)),
                    })
                    .on_click({
                        let on_select_row = on_select_row.clone();
                        move |event, window, cx| {
                            if !controlled_row_selection || event.click_count() == 2 {
                                state_for_row_click.update(cx, |state, cx| {
                                    if !controlled_row_selection {
                                        state.select_row(Some(ix), cx);
                                    }
                                    if event.click_count() == 2 {
                                        cx.emit(MoonDataTableEvent::DoubleClickedRow(ix));
                                    }
                                    cx.notify();
                                });
                            }
                            if let Some(on_select_row) = &on_select_row {
                                on_select_row(ix, window, cx);
                            }
                            if event.click_count() == 2
                                && let Some(on_double_click_row) = &on_double_click_row
                            {
                                on_double_click_row(ix, window, cx);
                            }
                        }
                    })
                    .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                        let target = MoonDataTableContextTarget::Row(ix);
                        state_for_row_right.update(cx, |state, cx| {
                            state.open_context_menu(target.clone(), event.position);
                            cx.emit(MoonDataTableEvent::RightClickedRow(Some(ix)));
                            cx.notify();
                        });
                        MoonDataTable::show_context_menu_layer(
                            &table_id_for_row,
                            &state_for_row_right,
                            target,
                            event.position,
                            context_menu_builder_for_row.as_ref(),
                            window,
                            cx,
                        );
                        if let Some(on_right_click_row) = &on_right_click_row {
                            on_right_click_row(ix, window, cx);
                        }
                        cx.stop_propagation();
                    });

                if row_header {
                    let state_for_header_click = state_for_rows.clone();
                    let on_select_row = on_select_row.clone();
                    let row_header_bg: Background = if row_selected {
                        selected_background(p)
                    } else {
                        rgba_from(style.body_bg, 0.0).into()
                    };
                    row_el = row_el.child(
                        div()
                            .id(ElementId::from(SharedString::from(format!(
                                "{rows_id}:row-header:{ix}"
                            ))))
                            .absolute()
                            .left(px(0.0))
                            .top(px(0.0))
                            .w(px(row_header_width))
                            .h(px(row_height))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(tokens.font(9.0)))
                            .line_height(px(tokens.line_height(11.0)))
                            .text_color(rgba_from(p.text_muted, 1.0))
                            .border_r(px(1.0))
                            .border_color(rgba_from(
                                style.header_separator,
                                style.header_separator_alpha,
                            ))
                            // The gutter's edge continues the header's rule under the Facet skin.
                            .when_some(style.header_facet(p, &tokens), |this, facet| {
                                this.border_color(facet.separator)
                            })
                            .bg(row_header_bg)
                            .child((ix + 1).to_string())
                            .on_click(move |_, window, cx| {
                                if !controlled_row_selection {
                                    state_for_header_click.update(cx, |state, cx| {
                                        state.select_row(Some(ix), cx);
                                        cx.notify();
                                    });
                                }
                                if let Some(on_select_row) = &on_select_row {
                                    on_select_row(ix, window, cx);
                                }
                                cx.stop_propagation();
                            }),
                    );
                }

                row_el.child(row_content)
            },
        )
        .on_visible_range(move |_, window, _| {
            // Only now has the parent scroller clamped its offset to this
            // frame's content width. The list origin includes that translation.
            visible.set(VisibleColumns::for_row(
                &table_columns,
                list_bounds.bounds().left(),
                px(row_header_width),
                window,
            ));
        })
        .surface(true)
        .background_policy(background_policy)
        .border(false)
        .radius(0.0)
        .tail_fill_color(style.body_bg);
        rows_list = rows_list.track_scroll(&scroll_handle);

        let mut content = div()
            .id(ElementId::from(SharedString::from(format!("{id}:content"))))
            .relative()
            .min_w(px(table_min_width))
            .w_full()
            .h_full()
            .child(header::render_header(
                &id,
                columns,
                &state,
                header_height,
                row_header_width,
                style,
                column_selectable,
                controlled_row_selection,
                on_select_column,
                on_right_click_column,
                context_menu_builder.clone(),
                on_sort,
                window,
                cx,
            ))
            // Register after the header to handle gesture events before its bubble listeners.
            .child(drag::resize_events(&state, available, width_policy))
            .child(
                div()
                    .absolute()
                    .left(px(0.0))
                    .top(px(header_height))
                    .right(px(0.0))
                    .bottom(px(horizontal_track_gutter))
                    .child(rows_list),
            );

        if row_header {
            content = content.child(
                div()
                    .id(ElementId::from(SharedString::from(format!(
                        "{id}:row-header-corner"
                    ))))
                    .absolute()
                    .left(px(0.0))
                    .top(px(0.0))
                    .w(px(row_header_width))
                    .h(px(header_height))
                    // The corner is a piece of the header and follows it under the Facet skin.
                    .map(|this| match style.header_facet(p, &tokens) {
                        Some(facet) => this
                            .when_some(facet.fill, |this, fill| this.bg(fill))
                            .border_b(px(1.0))
                            .border_r(px(1.0))
                            .border_color(facet.separator),
                        None => this
                            .bg(rgba_from(style.header_bg, 1.0))
                            .border_b(px(1.0))
                            .border_r(px(1.0))
                            .border_color(rgba_from(
                                style.header_separator,
                                style.header_separator_alpha,
                            )),
                    }),
            );
        }

        root = root.child(
            div()
                .id(ElementId::from(SharedString::from(format!(
                    "{id}:x-scroll"
                ))))
                .absolute()
                .left(px(0.0))
                .top(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .track_scroll(&horizontal_scroll_handle)
                .child(
                    canvas(
                        {
                            let state = state.clone();
                            move |bounds, _, cx| {
                                state.update(cx, |state, cx| {
                                    if state.set_viewport_width(f32::from(bounds.size.width)) {
                                        if let Some(floors) = restored_floors {
                                            state.restored_floors = floors;
                                        }
                                        cx.notify();
                                    }
                                });
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                )
                .child(content),
        );

        if let Some(scrollbar) = moon_scrollbar_overlay_with_palette(
            SharedString::from(format!("{id}:h-scrollbar")),
            &horizontal_scroll_handle,
            MoonScrollAxis::Horizontal,
            horizontal_scrollbar_visibility,
            p,
            window,
            cx,
        ) {
            root = root.child(scrollbar);
        }

        root
    }
}

#[cfg(test)]
mod tests;
