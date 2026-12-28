//! Moon terminal-facing components that live inside the Moonbot Longbridge fork.

mod accordion;
mod alert;
mod avatar;
mod background;
mod badge;
mod breadcrumb;
mod button;
mod checkbox;
mod collapsible;
mod color_picker;
mod colors;
mod combobox;
mod context_menu;
mod data_table;
mod date_picker;
mod date_time_picker;
mod description_list;
mod dialog;
mod disclosure;
mod dock;
mod dropdown;
mod form;
mod group_box;
mod hotkey_input;
mod hover_card;
mod icons;
mod index_path;
mod input;
mod input_mask;
mod kbd;
mod label;
mod link;
mod list;
mod menu;
mod notification;
mod number_input;
mod pagination;
mod picker_field;
mod placement;
mod popover;
mod preset;
mod primitives;
mod progress;
mod progress_circle;
mod radio;
mod rating;
mod resizable;
mod root;
mod scroll_area;
mod segment;
mod select;
mod selectable_card;
mod selector;
mod separator;
mod setting;
mod sheet;
mod sidebar;
mod skeleton;
mod skin;
mod slider;
mod spinner;
mod stacked_bar;
mod status_bar;
mod stepper;
mod steps;
mod surface;
pub(crate) mod svg;
mod tab;
mod table;
mod tag;
mod text;
mod text_area;
mod theme;
mod time_picker;
mod time_wheel;
mod toggle;
mod tokens;
mod tooltip;
mod tree;
mod virtual_list;
mod window_ext;
mod window_frame;

pub mod foundation;

/// An SVG icon by asset path (`MoonIcon::empty().path("icons/cpu.svg")`), for builders such as
/// `MoonSidebarMenuItem::icon` that take one.
pub use crate::icon::Icon as MoonIcon;
pub use crate::scroll::ScrollableElement as MoonScrollableElement;
pub use accordion::{MoonAccordion, MoonAccordionItem};
pub use alert::MoonAlert;
pub use avatar::{MoonAvatar, MoonAvatarGroup, MoonAvatarSize};
pub use background::{MoonBackgroundPolicy, MoonBackgroundPolicyExt};
pub use badge::{MoonBadge, MoonBadgeSize, MoonBadgeVariant};
pub use breadcrumb::{MoonBreadcrumb, MoonBreadcrumbItem};
pub use button::{
    MoonButton, MoonButtonIconSlot, MoonButtonSegment, MoonButtonSize, MoonButtonVariant,
};
pub(crate) use button::{resolve_button_size, tier_button_metrics};
pub use checkbox::{MoonCheckbox, MoonCheckboxSize};
pub use collapsible::MoonCollapsible;
pub use color_picker::{MoonColorPicker, MoonColorPickerEvent, MoonColorPickerState};
// Exported on its own line so the recorded API item above stays byte-identical.
pub use color_picker::MoonColorPickerTrigger;
pub use colors::MoonColors;
pub use combobox::{
    MoonCombobox, MoonComboboxChange, MoonComboboxEvent, MoonComboboxMenuChrome, MoonComboboxState,
    MoonComboboxTriggerCtx, MoonComponentIndexPath, MoonSearchableGroup, MoonSearchableListChange,
    MoonSearchableListDelegate, MoonSearchableListItem, MoonSearchableListState, MoonSearchableVec,
};
pub use context_menu::{MoonContextMenu, MoonContextMenuOverlay, MoonContextMenuWindowExt};
pub use data_table::MoonDataTableWidthPolicy;
pub use data_table::{
    MoonDataCell, MoonDataRow, MoonDataTable, MoonDataTableColumn, MoonDataTableState,
};
pub use date_picker::{
    MoonCalendar, MoonCalendarEvent, MoonCalendarState, MoonDate, MoonDateMatcher, MoonDatePicker,
    MoonDatePickerEvent, MoonDatePickerState, MoonDateRangePreset, MoonDateRangePresetValue,
};
pub use date_time_picker::{MoonDateTimePicker, MoonDateTimePickerEvent, MoonDateTimePickerState};
pub use description_list::MoonDescriptionList;
pub use dialog::{MoonDialog, MoonDialogContent};
pub use disclosure::{MoonDisclosure, MoonDisclosureDirection};
pub use dock::{
    DockAddTabPredicate, DockArea, DockAreaState, DockEvent, DockItem, DockPanelControlTooltips,
    DockPlacement, DockSplitPlacement, MoonDockPanel, Panel, PanelEvent, PanelInfo, PanelState,
    PanelView, TabPanel, register_panel,
};
pub use dock::{DockNamedLayout, DockTopologyByName, DockTopologyNode, DockTopologySide};
pub(crate) use dropdown::{MENU_CHECK_WIDTH, menu_row_metrics};
pub use dropdown::{MoonDropdown, MoonMenuItem, MoonMenuSize, MoonPopupMenu};
pub use form::MoonFormRow;
pub use foundation::{
    MoonSize, StyledExt, ThemeMode, h_flex, init, moon_cubic_bezier, moon_shadow_sm, v_flex,
};
pub use group_box::MoonGroupBox;
pub use hotkey_input::{
    MoonHotkeyCapture, MoonHotkeyChangeHandler, MoonHotkeyInput, MoonHotkeyInputSize,
    moon_hotkey_capture,
};
// Not part of the control's builder API: an application drives this one itself, so that the key it
// records and the key it later matches are decided by the same implementation.
pub use hotkey_input::MoonHotkeyModifierWatch;
pub use hover_card::{MoonHoverCard, MoonHoverCardState};
pub use icons::{MOON_ICON_CARET_DOWN, MOON_ICON_CHECK};
pub use index_path::IndexPath;
pub use input::{MoonInput, MoonInputEvent, MoonInputSize, MoonInputState, MoonInputValidator};
pub use input_mask::{MoonInputMaskPattern, MoonInputMaskToken};
pub use kbd::{MoonKbd, MoonKbdSize};
pub use label::MoonLabel;
pub use link::MoonLink;
pub use list::{
    MoonList, MoonListDelegate, MoonListEvent, MoonListItem, MoonListSeparatorItem, MoonListState,
};
pub use menu::MoonNativeMenu;
pub use notification::MoonNotification;
pub use number_input::MoonNumberInput;
pub use pagination::MoonPagination;
pub use placement::MoonPlacement;
pub use popover::{MoonPopover, MoonPopoverPlacement};
// Exported on its own line so the recorded API item above stays byte-identical: the API guard
// compares whole re-export statements, and widening one reads as changing it.
pub use popover::MoonPopoverChrome;
pub use preset::{MoonPresetItem, MoonPresetStrip};
pub use primitives::{MoonColor, MoonColorScale};
pub use progress::MoonProgress;
pub use progress_circle::{MoonProgressCircle, MoonProgressCircleSize};
pub use radio::{MoonRadio, MoonRadioSize};
pub use rating::MoonRating;
pub use resizable::{
    MoonResizablePanel, MoonResizablePanelEvent, MoonResizablePanelGroup, MoonResizableState,
    moon_h_resizable, moon_resizable_panel, moon_v_resizable,
};
pub use root::{MoonRoot, MoonRoot as Root};
pub use scroll_area::MOON_SCROLLBAR_TRACK;
pub use scroll_area::{
    MoonScrollAxis, MoonScrollbarVisibility, moon_scrollbar_overlay_with_palette,
};
pub use segment::{MoonAccent, MoonSegmentItem, MoonSegmentedControl};
// Exported on its own line so the recorded API item above stays byte-identical.
pub use segment::{MoonSegmentDensity, MoonSegmentSelection};
pub use select::{MoonSelect, MoonSelectEvent, MoonSelectItem, MoonSelectState};
pub use selectable_card::MoonSelectableCard;
pub use selector::{MoonSelectorPill, MoonSelectorSegment};
pub use separator::{MoonSeparator, MoonSeparatorAxis};
pub use setting::{
    MoonNumberFieldOptions, MoonSettingField, MoonSettingFieldElement, MoonSettingFieldType,
    MoonSettingGroup, MoonSettingItem, MoonSettingPage, MoonSettingRenderOptions, MoonSettings,
    MoonSettingsSelectIndex,
};
pub use sheet::{MoonSheet, MoonSheetSettings};
pub use sidebar::{
    MoonSidebar, MoonSidebarCollapsible, MoonSidebarFooter, MoonSidebarGroup, MoonSidebarHeader,
    MoonSidebarItem, MoonSidebarMenu, MoonSidebarMenuItem, MoonSidebarToggleButton,
};
pub use skeleton::MoonSkeleton;
pub use skin::{
    MoonFacet, MoonFacetKind, MoonFacetTint, MoonSkin, facet, facet_glow, facet_tinted,
    fading_rule_h, fading_rule_v, moon_ambient_light, moon_backdrop,
};
pub use slider::{MoonSlider, MoonSliderEvent, MoonSliderState};
pub use spinner::{MoonSpinner, MoonSpinnerSize};
pub use stacked_bar::{MoonBarSegment, MoonStackedBar};
pub use status_bar::{MoonStatusBar, MoonStatusIndicator, MoonStatusItem};
pub use stepper::{MoonStepper, MoonStepperSize};
pub use steps::{MoonStepState, MoonSteps};
pub use surface::{MoonSurface, MoonSurfaceVariant};
pub use tab::{
    MoonTabItem, MoonTabStrip, moon_active_tab_underline, moon_active_tab_underline_scaled,
};
pub use table::{MoonTableAlign, MoonTableCell, MoonTableColumn, MoonTableRow, MoonTableStyle};
pub use tag::MoonTag;
// Exported on its own line so the recorded API item above stays byte-identical.
pub use tag::{MoonTagRadius, MoonTagVariant};
pub use text::MoonText;
pub use text_area::{MoonTextArea, MoonTextAreaEvent, MoonTextAreaSize, MoonTextAreaState};
pub use theme::MoonThemeScope;
pub use theme::{
    MoonScale, MoonTextMetrics, MoonTheme, MoonThemeConfig, MoonThemeConfigError, MoonThemeTokens,
    MoonTypography,
};
pub(crate) use theme::{ThemeOverride, init_theme_overrides};
pub use time_picker::{MoonTimePicker, MoonTimePickerEvent, MoonTimePickerState};
pub use toggle::{
    MoonToggle, MoonToggleLabelSide, MoonToggleMetrics, MoonToggleSize, MoonToggleVariant,
};
pub use tokens::{MoonMetrics, MoonPalette, MoonRect, MoonTone, rgba_from};
pub use tooltip::{MoonTooltip, MoonTooltipPlacement, MoonTooltipSize, MoonTooltipView};
pub use tree::{
    MoonTree, MoonTreeEntry, MoonTreeEvent, MoonTreeItem, MoonTreeRowMeta, MoonTreeSelectionMode,
    MoonTreeState,
};
pub use virtual_list::{MoonVirtualList, MoonVirtualListScrollHandle};
pub use window_ext::MoonWindowExt;
pub use window_frame::{
    MoonWindowFrame, MoonWindowFrameBrand, MoonWindowFrameControls, MoonWindowFrameKind,
};
