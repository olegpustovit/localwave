//! LocalWave's text styles: Swift's one-line `Text` (lines 1.4 times the size, end ellipsis, whole-pixel fitted width), in the
//! UI face (`TEXT_*`) or Geist Mono (`MONO_*`), and its wrapped running text (`PARAGRAPH_*`). Call sites add the box (`w`, `h`)
//! and the colour token. Its looks are named consts over colour tokens (`Rgba::token`), which pxui resolves from the theme's
//! colour table where a look is applied.
use super::*;

/// Swift's line height: 1.4 times the size, the one place the factor is written.
const LINE: f64 = 1.4;
/// One line of `points` text in the UI face: a line box 1.4 times the size high, end ellipsis, a whole-pixel fitted width.
pub(super) const fn line_style(points: f32) -> Label {
    Label::BODY
        .size(points)
        .line_height(points * 1.4)
        .h_px((points as f64 * LINE) as f32)
        .lines(1)
        .ellipsis()
        .whole_pixels()
}
/// Running text at `points` filling its parent's width: word wrapped, lines 1.4 times the size, read as a paragraph.
const fn paragraph_style(points: f32) -> Label {
    Label::BODY
        .size(points)
        .line_height(points * 1.4)
        .wrap()
        .grow()
        .role(Role::Paragraph)
}
pub(super) const MONO_9: Label = line_style(9.0).font(1);
pub(super) const MONO_11: Label = line_style(11.0).font(1);
pub(super) const MONO_12: Label = line_style(12.0).font(1);
pub(super) const MONO_13: Label = line_style(13.0).font(1);
pub(super) const PARAGRAPH_13: Label = paragraph_style(13.0);
pub(super) const PARAGRAPH_14: Label = paragraph_style(14.0);
pub(super) const PARAGRAPH_15: Label = paragraph_style(15.0);
/// The phone album title (Swift's `phoneAlbumMetadata`): 24 points medium, tracked -0.72, wrapping in 27.6-point lines.
pub(super) const PHONE_ALBUM_TITLE: Label = Label::BODY
    .size(24.0)
    .line_height(27.6)
    .weight(500)
    .tracking(TIGHT_3)
    .wrap()
    .grow()
    .role(Role::Paragraph)
    .color(INK);
pub(super) const TEXT_11: Label = line_style(11.0);
pub(super) const TEXT_12: Label = line_style(12.0);
pub(super) const TEXT_13: Label = line_style(13.0);
pub(super) const TEXT_14: Label = line_style(14.0);
pub(super) const TEXT_15: Label = line_style(15.0);
pub(super) const TEXT_16: Label = line_style(16.0);
pub(super) const TEXT_17: Label = line_style(17.0);
pub(super) const TEXT_18: Label = line_style(18.0);
pub(super) const TEXT_20: Label = line_style(20.0);
pub(super) const TEXT_24: Label = line_style(24.0);
pub(super) const TEXT_28: Label = line_style(28.0);
/// Secondary 13-point text: counts, captions, helper copy.
pub(super) const CAPTION: Label = TEXT_13.color(SECONDARY);
/// Secondary 12-point text.
pub(super) const FOOTNOTE: Label = TEXT_12.color(SECONDARY);
/// Secondary 14-point text.
pub(super) const BODY_DIM: Label = TEXT_14.color(SECONDARY);
/// Ink 14-point text.
pub(super) const BODY_INK: Label = TEXT_14.color(INK);
/// Ink 15-point text.
pub(super) const LEAD_INK: Label = TEXT_15.color(INK);
/// Secondary 15-point text.
pub(super) const LEAD_DIM: Label = TEXT_15.color(SECONDARY);
/// Secondary 12-point mono text.
pub(super) const MONO_DIM: Label = MONO_12.color(SECONDARY);
/// One line in the UI face filling its row: a `line_height`-point line box, end ellipsis (Swift's fixed-frame title `Text`).
const fn line_box(points: f32, line_height: f32, weight: u16, tracking: f32) -> Label {
    Label::BODY
        .size(points)
        .line_height(line_height)
        .weight(weight)
        .tracking(tracking)
        .lines(1)
        .ellipsis()
        .grow()
        .h_px(line_height)
}
/// A page title (Library, Settings, a list or folder name): 32 points, ink.
pub(super) const PAGE_TITLE: Label = line_box(32.0, 33.6, 500, -0.035).color(INK);
/// A desktop page title (a folder): 34 points medium, tracked -0.85, in its 34-point line.
pub(super) const DESKTOP_TITLE: Label = line_box(34.0, 34.0, 500, -0.025).color(INK);
/// An album page title: 40 points, ink.
pub(super) const ALBUM_TITLE: Label = line_box(40.0, 40.8, 500, TIGHT_3).color(INK);
/// A sheet title (Add music): 20 points, ink.
pub(super) const SHEET_TITLE: Label = line_box(20.0, 28.0, 500, -0.01).color(INK);
/// A sheet option title: 17 points, ink.
pub(super) const OPTION_TITLE: Label = line_box(17.0, 23.8, 500, 0.0).color(INK);
/// An album card title: 14 points, ink.
pub(super) const CARD_TITLE: Label = line_box(14.0, 17.5, 500, 0.0).color(INK);
/// A detail summary, kind or year: 13 points, secondary.
pub(super) const SUMMARY: Label = line_box(13.0, 18.2, 400, 0.0).color(SECONDARY);
/// A section caption (Songs, the song count): 13 points medium, secondary.
pub(super) const SECTION_CAPTION: Label = line_box(13.0, 18.2, 500, 0.0).color(SECONDARY);
/// One phone line at `points` filling its row: lines 1.4 times the size, end ellipsis, the theme's weight.
const fn phone_line(points: f32) -> Label {
    Label::BODY
        .size(points)
        .line_height(points * 1.4)
        .lines(1)
        .ellipsis()
        .grow()
        .h_px(points * 1.4)
}
/// A phone page title: 28 points, ink.
pub(super) const PHONE_TITLE: Label = phone_line(28.0).color(INK);
/// A phone song row title: 15 points, ink.
pub(super) const ROW_TITLE: Label = phone_line(15.0).color(INK);
/// The playing phone song row's title: 15 points, the accent.
pub(super) const ROW_TITLE_NOW: Label = phone_line(15.0).color(ColorToken::ACCENT);
/// An empty phone page's note: 14 points, secondary.
pub(super) const EMPTY_NOTE: Label = phone_line(14.0).color(SECONDARY);
/// A phone song row's artist or file note: 13 points, secondary.
pub(super) const ROW_NOTE: Label = phone_line(13.0).color(SECONDARY);
/// A small phone note (the mini player's artist, a row count, the player notice): 12 points, secondary.
pub(super) const SMALL_NOTE: Label = phone_line(12.0).color(SECONDARY);
/// A dialog's subject (the song, list or folder it acts on): 15-point running text, ink.
pub(super) const DIALOG_NAME: Label = PARAGRAPH_15.color(INK);
/// A dialog's consequences: 14-point running text, secondary.
pub(super) const DIALOG_NOTE: Label = PARAGRAPH_14.color(SECONDARY);
/// An Add music option's detail: 13-point running text, secondary.
pub(super) const OPTION_DETAIL: Label = PARAGRAPH_13.color(SECONDARY);

/// A button with no look of its own: its contents draw it.
pub(super) const BARE: States = States::of(Look::NONE);
/// A pressable that keeps its node's own look (the node draws itself, or its contents do).
pub(super) const PLAIN: pxui::Pressable = pxui::Pressable::DEFAULT;

/// The text look of `style`'s colour token, for text a node lays with `text_line_box` (which colours it from the node's look,
/// not the style); no look for a style without a colour.
pub(super) const fn text_look(style: Label) -> Look {
    match style.fields().color {
        Some(token) => Look::NONE.text(Rgba::token(token)),
        None => Look::NONE,
    }
}
/// The paper fill.
pub(super) const PAPER_FILL: Look = Look::NONE.fill(Rgba::token(PAPER));
/// The panel fill.
pub(super) const PANEL_FILL: Look = Look::NONE.fill(Rgba::token(PANEL));
/// The selected fill.
pub(super) const SELECTED_FILL: Look = Look::NONE.fill(Rgba::token(SELECTED));
/// The ink fill.
pub(super) const INK_FILL: Look = Look::NONE.fill(Rgba::token(INK));
/// The key fill.
pub(super) const KEY_FILL: Look = Look::NONE.fill(Rgba::token(KEY));
/// A `LINK` button's rule: ink by default, secondary under secondary text (Swift's `.underline()`), the hairline colour (onboarding).
const INK_RULE: States = States::of(INK_FILL);
pub(super) const SECONDARY_RULE: States = States::of(SECONDARY_FILL);
/// A secondary mark (the index rail's ticks).
pub(super) const SECONDARY_FILL: Look = Look::NONE.fill(Rgba::token(SECONDARY));
/// The hairline fill.
pub(super) const LINE_FILL: Look = Look::NONE.fill(Rgba::token(super::kit::LINE));
/// A 60 percent panel wash (an artist row while hovered or held).
pub(super) const PANEL_WASH: Look = Look::NONE.fill(Rgba::token(PANEL).alpha(153));
/// Ink text.
pub(super) const INK_TEXT: Look = Look::NONE.text(Rgba::token(INK));
/// Secondary text.
pub(super) const SECONDARY_TEXT: Look = Look::NONE.text(Rgba::token(SECONDARY));
/// An ink border 1.5 points wide (an error row).
pub(super) const INK_OUTLINE: Look = Look::NONE.border(Rgba::token(INK), 1.5);
/// A source folder card: paper with a hairline border.
pub(super) const FOLDER_CARD: Look = PAPER_FILL.border(Rgba::token(super::kit::LINE), 1.0);
/// A source folder card with an error: paper with an ink border.
pub(super) const FOLDER_CARD_ERROR: Look = PAPER_FILL.border(Rgba::token(INK), 1.0);
/// `color` text at `size` points.
const fn text(color: ColorToken, size: f32) -> Look {
    Look::NONE
        .text(Rgba::token(color))
        .font(Font::BODY.size(size))
}
/// Secondary 14-point text: a sidebar "+ label" row, a text link.
pub(super) const LINK_TEXT: Look = text(SECONDARY, 14.0);
/// An unselected settings choice: secondary 13-point text on the panel fill.
const CHOICE: Look = text(SECONDARY, 13.0).fill(Rgba::token(PANEL));
/// The selected settings choice: paper 13-point text on ink.
const CHOICE_ON: Look = text(PAPER, 13.0).fill(Rgba::token(INK));
const CHOICE_LOOKS: States = States::of(CHOICE);
const CHOICE_ON_LOOKS: States = States::of(CHOICE_ON);
/// A Find tool, a card or a row on paper.
pub(super) const PAPER_LOOKS: States = States::of(PAPER_FILL);
/// A key on the panel fill.
pub(super) const PANEL_LOOKS: States = States::of(PANEL_FILL);
/// A key on the ink fill (Play, Reconnect, an active mode key, an armed swipe action).
pub(super) const INK_LOOKS: States = States::of(INK_FILL);
/// A key with no plate in secondary ink (the phone back key).
pub(super) const DIM_LOOKS: States = States::of(SECONDARY_TEXT);
/// A play, shuffle or option key: ink on Swift's `key2` plate (a kept Keep offline key looks the same).
const PLAY_DISABLED: Look = PANEL_FILL.text(Rgba::token(TERTIARY));
pub(super) const PLAY_KEY_LOOKS: States =
    States::of(Look::NONE.fill(Rgba::token(KEY2)).text(Rgba::token(INK))).disabled(PLAY_DISABLED);
/// The phone Play key: paper on ink.
pub(super) const PLAY_PRIMARY_LOOKS: States =
    States::of(INK_FILL.text(Rgba::token(PAPER))).disabled(PLAY_DISABLED);
/// A selection deck key: ink on the key plate, tertiary while disabled.
pub(super) const DECK_LOOKS: States =
    States::of(KEY_FILL.text(Rgba::token(INK))).disabled(KEY_FILL.text(Rgba::token(TERTIARY)));
/// A phone mode key: ink on the key fill, paper on ink while on (checked).
pub(super) const MODE_KEY_LOOKS: States =
    States::of(KEY_FILL.text(Rgba::token(INK))).checked(INK_FILL.text(Rgba::token(PAPER)));
/// `rest` while idle, `lit` while hovered or held.
const fn lit(rest: Look, lit: Look) -> States {
    States::of(rest).hover(lit).pressed(lit)
}
/// An icon key with no resting plate: the panel fill while hovered or held, ink icon.
pub(super) const ICON_LOOKS: States = lit(INK_TEXT, INK_TEXT.fill(Rgba::token(PANEL)));
/// A secondary icon key with no resting plate (the phone rows' "…"): the panel fill while hovered or held.
pub(super) const ICON_DIM_LOOKS: States =
    lit(SECONDARY_TEXT, SECONDARY_TEXT.fill(Rgba::token(PANEL)));
/// An icon key on the key plate.
pub(super) const ICON_PLATE_LOOKS: States = lit(
    INK_TEXT.fill(Rgba::token(KEY)),
    INK_TEXT.fill(Rgba::token(PANEL)),
);
/// An icon key in inverse (Play, an active mode): paper icon on ink.
pub(super) const ICON_INVERSE_LOOKS: States = States::of(INK_FILL.text(Rgba::token(PAPER)));
/// A sidebar route row: paper, the panel fill while hovered or held, the selected fill while selected (checked).
pub(super) const SIDE_ROW_LOOKS: States = lit(PAPER_FILL, PANEL_FILL).checked(SELECTED_FILL);
/// The sidebar search row: the panel fill, the selected fill while hovered or held.
pub(super) const SEARCH_ROW_LOOKS: States = lit(PANEL_FILL, SELECTED_FILL);
/// How far a tappable surface gives under a press.
pub(super) const PRESSED: f32 = 0.96;
/// Scrim colours for modal and sidebar overlays.
pub(super) const SCRIM_LIGHT: Rgba = Rgba::rgb(10, 10, 10).alpha(71);
pub(super) const SCRIM_DARK: Rgba = Rgba::rgb(0, 0, 0).alpha(128);
pub(super) const SCRIM_LIGHT_FILL: Look = Look::NONE.fill(SCRIM_LIGHT);
pub(super) const SCRIM_DARK_FILL: Look = Look::NONE.fill(SCRIM_DARK);
/// The waveform's bars: ink at 42 percent (Swift's opacity 0.42 of an opaque ink).
pub(super) const BAR_INK: Rgba = Rgba::token(INK).alpha(107);
/// The phone Find field's text: 26 points medium with -0.52 points of tracking.
pub(super) const FIND_FONT: Font = Font::BODY.size(26.0).weight(500).tracking(-0.02);
/// The phone Find field's empty prompt: tertiary.
pub(super) const FIND_PROMPT: Look = Look::NONE
    .text(Rgba::token(SECONDARY))
    .font(Font::BODY.size(18.0));
/// A song or artist table row: paper, a 60 percent panel wash while hovered or held, the selected fill while selected (checked).
pub(super) const SONG_ROW_LOOKS: States = lit(PAPER_FILL, PANEL_WASH).checked(SELECTED_FILL);
/// The keyboard's row (focused): the kit's row focus treatment, a 1-point accent rule along its leading edge.
const FOCUS_RULE: Look = PAPER_FILL
    .border(Rgba::token(ColorToken::ACCENT), 1.0)
    .sides(pxui::draw::flags::rect::LEFT);
/// A phone song row: paper (a touch highlights through the row's gesture), a checkbox shows selection, and the accent rule marks the
/// keyboard's row.
pub(super) const PHONE_ROW_LOOKS: States = States::of(PAPER_FILL).focus(FOCUS_RULE);
/// Swift's quick hover and release fade (`motion::out(QUICK)`, 140 ms) as a node's own transition.
pub(super) const FADE: pxui::ui::Transition = pxui::ui::Transition::Bezier {
    duration: crate::motion::QUICK,
    points: crate::motion::OUT,
};
/// LocalWave's icon key `w` by `h` points: it dips to 0.96 while held, gliding in at the instant pace and back at the base pace.
pub(super) const fn icon_key(w: f32, h: f32) -> pxui::IconButton<'static> {
    pxui::IconButton::sized(w, h)
        .press_scale(0.96)
        .press_curves(&PRESS)
}
/// The icon key sizes LocalWave repeats: 36 and 44 points square, and 44 by 40.
pub(super) const ICON_36: pxui::IconButton = icon_key(36.0, 36.0);
pub(super) const ICON_44: pxui::IconButton = icon_key(44.0, 44.0);
pub(super) const ICON_44X40: pxui::IconButton = icon_key(44.0, 40.0);
const PRESS: [pxui::theme::Curve; 2] = [
    crate::motion::Timing::new(crate::motion::INSTANT, 8.0).curve(),
    crate::motion::Timing::new(crate::motion::BASE, 6.0).curve(),
];

/// The localwave-* body variants (`Button::variant`, `SelectionList::variant`, `Badge::variant`, `Progress::variant`): one number
/// each, so a body never mistakes another kind's variant for its own.
pub(super) mod variant {
    /// `localwave-button`: a full-width row (the sidebar's Search, "+ label" and shortcuts rows; source rows), laid out from its start;
    /// fit and centred, a phone word key (Select, Done) or swipe action.
    pub(in crate::shell) const ROW: u16 = 1;
    /// `localwave-row`: a sidebar route or list row.
    pub(in crate::shell) const SIDE_ROW: u16 = 2;
    /// `localwave-badge`: paper 11-point text on ink.
    pub(in crate::shell) const BADGE: u16 = 3;
    /// `localwave-progress`: the 4-point offline meter.
    pub(in crate::shell) const METER: u16 = 4;
    /// `localwave-button`: a 30-point tool key (Find's Play all/Keep offline, a folder's Play/Shuffle/Keep offline): icon and label.
    pub(in crate::shell) const TOOL: u16 = 5;
    /// `localwave-chip`: a Find filter chip.
    pub(in crate::shell) const CHIP: u16 = 6;
    /// `localwave-segmented`: the albums' sort keys, fit to their text, the chosen one framed in ink.
    pub(in crate::shell) const SORT: u16 = 7;
    /// `localwave-button`: a key with a leading icon and its own label colour (no look of its own unless the caller gives one).
    pub(in crate::shell) const KEY: u16 = 8;
    /// `localwave-search`: the desktop Find field, 44 points on paper, 15-point ink text, a 36-point clear key on the key plate.
    pub(in crate::shell) const DESKTOP: u16 = 9;
    /// `localwave-search`: the phone Find field, 56 points, 26-point medium text, the 44-point clear glyph, an ink rule under it.
    pub(in crate::shell) const COMPACT: u16 = 10;
    /// `localwave-row`: a desktop song row.
    pub(in crate::shell) const SONG_ROW: u16 = 11;
    /// `localwave-segmented`: the settings chips on the panel fill, the chosen one ink.
    pub(in crate::shell) const CHIPS: u16 = 12;
    /// `localwave-button`: a settings row (title, detail, the dotted chevron and the hairline).
    pub(in crate::shell) const SETTING: u16 = 13;
    /// `localwave-button`: an underlined text link, as wide as its text.
    pub(in crate::shell) const LINK: u16 = 14;
    /// `localwave-button`: the primary key, its label centred (on the caller's ink look).
    pub(in crate::shell) const PRIMARY: u16 = 15;
    /// `localwave-button`: a key for assistive technologies only (Swift's accessibility actions): 1 point, out of its row's flow,
    /// drawing nothing.
    pub(in crate::shell) const ASSISTIVE: u16 = 27;
    /// `localwave-sheet` (`Dialog::variant`): a form (Edit Metadata), its labels and fields 4 apart; its buttons the sheet's keys.
    pub(in crate::shell) const FORM: u16 = 16;
    /// `localwave-tabs`: the phone library modes and a phone folder's filters, each its label and count over a 2-point underline,
    /// 20 apart.
    pub(in crate::shell) const MODE: u16 = 17;
    /// `localwave-tabs`: the phone tab bar, its tabs sharing the bar 44 high.
    pub(in crate::shell) const TABBAR: u16 = 18;
    /// `localwave-chip`: the phone selection mark, a 20-point square (ink with a paper check when on, a secondary outline off).
    pub(in crate::shell) const MARK: u16 = 19;
    /// `localwave-row`: a phone song row.
    pub(in crate::shell) const PHONE_ROW: u16 = 20;
    /// `localwave-progress`: a plain 4-point bar, placed by its caller (the Folders page's meters).
    pub(in crate::shell) const BAR: u16 = 21;
    /// `localwave-sheet` (`Dialog::variant`): Swift's Add music sheet, its detailed buttons full-width choices (the button body, given
    /// the sheet's variant, `files::sheet_key`).
    pub(in crate::shell) const CHOICES: u16 = 22;
    /// `localwave-heading`: a desktop song column heading (any other table heading is the kit's).
    pub(in crate::shell) const SONG_HEADING: u16 = 23;
    /// `localwave-row` (`table_row`): a desktop folder table row, paper over a line rule in every state.
    pub(in crate::shell) const FOLDER_ROW: u16 = 24;
    /// `localwave-heading`: a desktop folder table heading.
    pub(in crate::shell) const FOLDER_HEADING: u16 = 25;
    /// `localwave-sheet` (`Dialog::variant`): a confirmation sheet; its buttons (the kit's, given the sheet's variant) the sheet's keys
    /// (`files::sheet_key`).
    pub(in crate::shell) const SHEET: u16 = 26;
    /// The shorter keys and editor of the playlist dialog.
    pub(in crate::shell) const LIST_DIALOG: u16 = 28;
    /// The strip of an artist page's sections: `MODE` in 14 points, 45 high.
    pub(in crate::shell) const STRIP: u16 = 42;
    pub(in crate::shell) const CATALOG_FILTER: u16 = 40;
    pub(in crate::shell) const CATALOG_FILTER_PHONE: u16 = 41;
    pub const ARTIST_RAIL: u16 = 1;
    pub(in crate::shell) const FIND_INDEX: u16 = 43;
    pub(in crate::shell) const ARTIST_SCOPE: u16 = 44;
    pub(in crate::shell) const FIND_FILTER: u16 = 45;
    pub(in crate::shell) const FIND_TABS: u16 = 46;
    pub(in crate::shell) const SHUFFLE: u16 = 47;
}

/// A tool key's label: 13 points in an 18.2-point line, whole-pixel width; the body inks it.
const TOOL_LABEL: Label = TEXT_13;
/// A tool key: paper, the panel fill while hovered or held, the selected fill while checked (the hover wash then stays off); its
/// icon and label secondary, ink while checked.
pub(super) const TOOL_LOOKS: States = lit(
    PAPER_FILL.text(Rgba::token(SECONDARY)),
    PANEL_FILL.text(Rgba::token(SECONDARY)),
)
.checked(
    SELECTED_FILL
        .text(Rgba::token(INK))
        .border(Rgba::token(INK), 1.5),
);
/// A tool key (`localwave-button` / `TOOL`): fit to its icon and label, 30 points high, 10 in at each side, 6 between.
pub(super) const TOOL: pxui::Button = pxui::Button::DEFAULT
    .variant(variant::TOOL)
    .size(Size::Fit, Size::Px(30.0))
    .pad(Edges::new(10.0, 0.0, 10.0, 0.0))
    .gap(6.0)
    .label(TOOL_LABEL)
    .look(&TOOL_LOOKS);
/// A Find filter chip (`localwave-chip` / `CHIP`).
pub(super) const CHIP: pxui::Checkbox = pxui::Checkbox::DEFAULT.variant(variant::CHIP);
/// The albums' sort keys (`localwave-segmented` / `SORT`): 30 points high, named for the strip.
pub(super) const SORT: pxui::Segmented = pxui::Segmented::DEFAULT
    .h_px(30.0)
    .name("Sort albums")
    .variant(variant::SORT);

/// Registers LocalWave's bodies once, outside frames and before its themes are parsed; the app themes' `KIND.body` lines select
/// them and a style's `variant` picks the structure inside one.
pub(crate) fn register_bodies(ui: &mut Ui) -> Result<(), pxui::Error> {
    ui.register_picker_field_body("localwave-palette", super::commands::field_body)?;
    ui.register_picker_body("localwave-palette", super::commands::row_body)?;
    ui.register_menu_row_body("localwave-menu", super::kit::menu_row_body)?;
    ui.register_toggle_body("localwave-toggle", super::settings::toggle_body)?;
    ui.register_dialog_body("localwave-sheet", super::files::sheet_body)?;
    ui.register_button_body("localwave-button", button_body)?;
    ui.register_selection_list_body("localwave-row", row_body)?;
    ui.register_table_row_body("localwave-row", table_row_body)?;
    ui.register_table_head_body("localwave-heading", super::songs::heading_body)?;
    ui.register_badge_body("localwave-badge", badge_body)?;
    ui.register_progress_body("localwave-progress", progress_body)?;
    ui.register_checkbox_body("localwave-chip", chip_body)?;
    ui.register_segmented_body("localwave-segmented", segment_body)?;
    ui.register_tabs_body("localwave-tabs", tabs_body)?;
    ui.register_section_index_body("localwave-index", index_body)?;
    ui.register_search_field_body("localwave-search", search_body)?;
    ui.register_modal_body("localwave-modal", modal_body)?;
    ui.register_inspector_section_body("localwave-disclosure", super::onboarding::disclosure_body)?;
    Ok(())
}

/// A row button's leading glyph (the shortcuts row's "?"): Geist Mono 11, secondary, in a 14-point column.
const ROW_GLYPH: Label = MONO_11.w_px(14.0).h_px(16.0).color(SECONDARY);
/// A row button's title without a `Button::label`: secondary 14-point text filling the row.
const ROW_TEXT: Look = LINK_TEXT;
/// LocalWave's button (registered as `localwave-button`). `ROW`: the box its caller sized, its contents in a row centred down it from
/// the start (`Button::pad`, `gap`): the leading glyph, the title (in `Button::label`, else secondary 14 points filling the row), the
/// detail (in `Button::detail_label`, else the caption; `Button::axis(Axis::Column)` stacks it under the title from the top) and the
/// accessory at the end (in `Button::accessory_label`, else Geist Mono 11, secondary); the caller's look per state. `TOOL`: the same
/// row led by the icon (`Button::icon`, `icon_size` square) and the label, both in the look's ink (the kit's state priority picks it:
/// disabled, checked, held, hovered; the danger colour for `Button::danger` unless disabled), its fill fading over Swift's quick 140 ms (`FADE`). `KEY`: as `TOOL` without the fade, inked in its look's colour for the state (else its label's), its detail before its label. Any other
/// variant is the kit's own button. `SETTING`: a settings row (`settings::row_body`). `LINK`: the label over a 1-point ink rule as wide
/// as it. `PRIMARY`: as `ROW`, its contents centred. `Button::centered` centres any of them along the row. `SHEET`, `FORM`, `CHOICES`:
/// a sheet's button, which the kit builds with its sheet's variant (`files::sheet_key`).
fn button_body(ui: &mut Ui, c: &pxui::bodies::ButtonConfig) {
    use pxui::bodies::BodyConfig;
    if c.variant == variant::SETTING {
        super::settings::row_body(ui, c);
        return;
    }
    if c.variant == variant::ASSISTIVE {
        ui.set_node_layout(&c.line, &Node::row().w_px(1.0).h_px(1.0).at(0.0, 0.0));
        return;
    }
    if [variant::SHEET, variant::FORM, variant::CHOICES].contains(&c.variant) {
        super::files::sheet_key(ui, c);
        return;
    }
    if ![
        variant::ROW,
        variant::TOOL,
        variant::KEY,
        variant::LINK,
        variant::PRIMARY,
        variant::SHUFFLE,
    ]
    .contains(&c.variant)
    {
        ui.slot(c.built_in);
        return;
    }
    let tool = ![variant::ROW, variant::PRIMARY].contains(&c.variant);
    let [l, t, r, b] = c.padding;
    ui.set_node_layout(
        &c.line,
        &Node::row()
            .w(c.width().unwrap_or(Size::Fit))
            .h(c.height().unwrap_or(Size::Fit)),
    );
    // a column (`Button::axis`): a ROW stacks its title over its detail from the top; a centred KEY (the deck) its icon over its label
    let row = if c.content_axis() == Some(Axis::Column) {
        Node::column().align(if c.centered() {
            Align::Center
        } else {
            Align::Start
        })
    } else {
        Node::row().align(Align::Center)
    };
    let row = row
        .w(if c.width().is_none() {
            Size::Fit
        } else {
            Size::Grow
        })
        .h(Size::Grow)
        .gap(c.gap);
    let row = if c.variant == variant::TOOL {
        row.transition(Some(FADE))
    } else {
        row
    };
    let row = if c.centered() || c.variant == variant::PRIMARY {
        row.justify(Justify::Center)
    } else {
        row
    };
    let padding = Edges::new(l, t, r, b);
    // a button given its own contents (`Ui::button_content`) has them laid out in `c.row`
    let given =
        c.icon().is_none() && c.text_of(&c.label).is_empty() && c.text_of(&c.lead).is_empty();
    if c.variant == variant::TOOL || given {
        ui.set_node_layout(&c.row, &row.padding(padding));
        button_parts(ui, c, &c.row, tool);
        return;
    }
    // the plate moves with its contents, so it is theirs, not the box's
    let width = if c.width().is_none() {
        Size::Fit
    } else {
        Size::Grow
    };
    ui.set_node_layout(&c.row, &Node::row().w(width).h(Size::Grow));
    let state = State::from(c.state);
    ui.press_scale(state.pressed, PRESSED, |ui| {
        let parts = ui.node("parts", row.padding(padding));
        ui.within(&parts, &mut |ui| button_parts(ui, c, &parts, tool));
    });
}

/// What a `localwave-button` shows inside its box, and the look of its `plate`.
fn button_parts(ui: &mut Ui, c: &pxui::bodies::ButtonConfig, plate: &Handle, tool: bool) {
    use pxui::bodies::BodyConfig;
    if c.variant == variant::LINK {
        // the text over a 1-point rule as wide as it, filled by the button's look (ink without one: `SECONDARY_RULE`)
        ui.column(Node::column().w(Size::Fit).h(Size::Fit), |ui| {
            ui.label(
                c.text_of(&c.label),
                c.label().unwrap_or(TEXT_14.color(SECONDARY)),
            );
            // a plain button's looks fill nothing: its rule is ink
            let rule = c
                .states_of(&c.states)
                .map(|s| s.pick(State::default()))
                .filter(|l| l.fill != BARE.pick(State::default()).fill)
                .unwrap_or(INK_RULE.pick(State::default()));
            ui.node(
                "underline",
                Node::column().w(Size::Grow).h_px(1.0).look(*rule),
            );
        });
        return;
    }
    let state = State::from(c.state);
    let states = c.states_of(&c.states);
    if let Some(states) = states {
        if c.variant == variant::SHUFFLE {
            // The keyed button keeps its interaction state, while its plate changes at release.
            ui.style(plate, &States::of(*states.pick(state)), State::default());
        } else {
            ui.style(plate, states, state);
        }
    }
    // a destructive key (`Button::danger`) inks in the danger colour unless disabled
    let ink = if c.danger() && !state.disabled {
        Some(Rgba::token(DANGER))
    } else {
        states
            .map(|s| s.pick(state).text)
            .or(c.label().and_then(|l| l.fields().color).map(Rgba::token))
    };
    let mut _icon = None;
    // a ROW's icon (the sidebar's lens and plus) inks in its label's colour; its look only fills
    let icon_ink = if tool {
        ink
    } else {
        c.label().and_then(|l| l.fields().color).map(Rgba::token)
    };
    if let (Some(pxui::Icon::Draw(draw, word)), Some(ink)) = (c.icon(), icon_ink) {
        let side = if c.icon_size > 0.0 { c.icon_size } else { 20.0 };
        let icon = ui.node("icon", Node::column().w_px(side).h_px(side));
        ui.canvas(&icon, move |paint, rect| draw(paint, rect, ink, word));
        _icon = Some(icon);
    }
    let (glyph, text, accessory) = (
        c.text_of(&c.lead),
        c.text_of(&c.label),
        c.text_of(&c.accessory),
    );
    if !glyph.is_empty() && !tool {
        ui.label(glyph, ROW_GLYPH);
    }
    let detail = c.text_of(&c.detail);
    // a KEY's detail (the phone queue key's count) leads its label
    let lead_detail = c.variant == variant::KEY && !detail.is_empty();
    if lead_detail {
        ui.label(detail, c.detail_label().unwrap_or(CAPTION));
    }
    match (text.is_empty(), c.label()) {
        (true, _) => {}
        // the tool's label is the button's name: no second accessible node
        (false, Some(style)) if tool => {
            let _copy = ui.label(
                text,
                style
                    .color(ink.and_then(Rgba::as_token).unwrap_or(SECONDARY))
                    .role(Role::Unknown),
            );
            #[cfg(test)]
            if let Some(icon) = _icon {
                super::find::tests::tool_built(text, icon, _copy)
            }
        }
        (false, Some(style)) => {
            ui.label(text, style);
        }
        (false, None) => {
            let title = ui.node(
                "title",
                Node::column().w(Size::Grow).h(Size::Grow).look(ROW_TEXT),
            );
            ui.text(&title, text);
        }
    }
    if !detail.is_empty() && !lead_detail {
        ui.label(detail, c.detail_label().unwrap_or(CAPTION));
    }
    if !accessory.is_empty() {
        ui.label(
            accessory,
            c.accessory_label().unwrap_or(MONO_11.color(SECONDARY)),
        );
    }
}

/// LocalWave's modal sheet (registered as `localwave-modal`): a bottom sheet (the queue), a top one (the palette and the shortcuts
/// card) and a full one (the phone's expanded player) are paper edge to edge. Centered sheets carry their own hairline.
fn modal_body(ui: &mut Ui, c: &pxui::bodies::ModalConfig) {
    if matches!(
        c.presentation(),
        pxui::Presentation::Bottom | pxui::Presentation::Top | pxui::Presentation::Full
    ) {
        let layout = ui.node_layout(&c.node).padding(Edges::ZERO);
        ui.set_node_layout(&c.node, &layout);
        // The player draws its moving paper inside the full-screen modal.
        let look = if c.presentation() == pxui::Presentation::Full {
            &BARE
        } else {
            &PAPER_LOOKS
        };
        ui.style(&c.node, look, State::default());
    } else {
        ui.style(&c.node, &States::of(FOLDER_CARD), State::default());
    }
    ui.slot(c.content);
}

/// LocalWave's segmented (registered as `localwave-segmented`). `CHIPS`: Swift's settings chips, the strip `padding` in on the panel
/// fill, each chip fit to its 13-point text 10 in at each side (28.2 high), the stored choice ink with paper text. Any other
/// variant, the `SORT` look: the
/// strip fit to its keys 8 apart; each key fit to its 13-point text 10 in at each side, secondary on paper, the chosen one ink on the
/// selected fill inside a 1.5-point ink border.
fn segment_body(ui: &mut Ui, c: &pxui::bodies::SegmentedConfig) {
    use pxui::bodies::BodyConfig;
    if c.variant == variant::CHIPS {
        let compact = super::compact(ui);
        let height = if compact { 44.0 } else { 28.0 };
        let strip = Node::row().w(Size::Fit).h_px(height).gap(6.0);
        ui.set_node_layout(&c.line, &strip);
        ui.set_node_layout(&c.strip, &strip);
        ui.style(&c.strip, &BARE, State::default());
        let chosen = c.stored().or(c.selected()) == Some(c.index);
        let key = Node::row().w(Size::Fit).h_px(height).align(Align::Center);
        let label = TEXT_13
            .color(if chosen { PAPER } else { SECONDARY })
            .role(Role::Unknown);
        let text = c.text_of(&c.text);
        if compact {
            ui.set_node_layout(&c.node, &key);
            let plate = key
                .h_px(32.0)
                .pad_x(12.0)
                .look(if chosen { CHOICE_ON } else { CHOICE });
            ui.row(plate, |ui| {
                ui.label(text, label);
            });
        } else {
            ui.set_node_layout(&c.node, &key.pad_x(10.0));
            ui.style(
                &c.node,
                if chosen {
                    &CHOICE_ON_LOOKS
                } else {
                    &CHOICE_LOOKS
                },
                State::default(),
            );
            ui.label(text, label);
        }
        return;
    }
    ui.set_node_layout(&c.line, &Node::row().w(Size::Fit).h_px(30.0));
    ui.set_node_layout(&c.strip, &Node::row().w(Size::Fit).h(Size::Grow).gap(8.0));
    ui.set_node_layout(
        &c.node,
        &Node::row()
            .w(Size::Fit)
            .h_px(30.0)
            .pad_x(10.0)
            .align(Align::Center),
    );
    let chosen = c.selected() == Some(c.index);
    ui.style(
        &c.node,
        if chosen { &SORT_CHOSEN } else { &PAPER_LOOKS },
        State::default(),
    );
    ui.label(
        c.text_of(&c.text),
        TEXT_13
            .color(if chosen { INK } else { SECONDARY })
            .role(Role::Unknown),
    );
}
/// The phone deck behind its tabs: the selected fill (Swift's panel2).
const TABBAR_DECK: States = States::of(SELECTED_FILL);
/// A phone deck tab (Swift's `navigationDeck`): the key plate, the panel while in use (checked).
const TABBAR_LOOKS: States = States::of(KEY_FILL).checked(PANEL_FILL);
/// A library mode's label: secondary, ink while in use.
const MODE_LOOKS: States = States::of(SECONDARY_TEXT).checked(INK_TEXT);
/// LocalWave's tabs (registered as `localwave-tabs`). `MODE`: Swift's phone library modes: the bar fit to its tabs 20 apart, 44
/// high; each tab its 15-point label and the caption count 6 apart in a 42-point line over a 2-point underline, the label and underline
/// ink on the tab in use. Any other variant, Swift's phone `navigationDeck`: the bar filling its parent on the selected fill, its tabs
/// sharing it 2 apart inside a 2-point top and side margin, each its secondary 15-point title centred on the key plate; the tab in use
/// on the panel, its title medium ink after a 6-point ink square.
fn tabs_body(ui: &mut Ui, c: &pxui::bodies::TabsConfig) {
    use pxui::bodies::BodyConfig;
    let state = State::from(c.state);
    // the bar draws nothing of its own (the kit's header look and its rule are off)
    ui.style(&c.bar, &BARE, State::default());
    if matches!(
        c.variant,
        variant::MODE | variant::STRIP | variant::FIND_TABS
    ) {
        ui.set_node_layout(&c.bar, &Node::row().w(Size::Fit).h_px(44.0).gap(20.0));
        ui.set_node_layout(&c.node, &Node::column().w(Size::Fit).h(Size::Grow));
        ui.row(
            Node::row()
                .w(Size::Fit)
                .h_px(42.0)
                .gap(6.0)
                .align(Align::Center),
            |ui| {
                let ink = MODE_LOOKS.pick(state).text.as_token().unwrap_or(SECONDARY);
                ui.label(
                    c.text_of(&c.text),
                    Label::BODY
                        .size(if c.variant != variant::MODE {
                            14.0
                        } else {
                            15.0
                        })
                        .line_height(21.0)
                        .h_px(21.0)
                        .lines(1)
                        .ellipsis()
                        .color(ink)
                        .role(Role::Unknown),
                );
                if c.variant != variant::FIND_TABS || !c.text_of(&c.detail).is_empty() {
                    ui.label(
                        c.text_of(&c.detail),
                        Label::BODY
                            .size(if c.variant == variant::FIND_TABS {
                                12.0
                            } else {
                                13.0
                            })
                            .line_height(18.2)
                            .h_px(18.2)
                            .lines(1)
                            .ellipsis()
                            .color(SECONDARY),
                    );
                }
            },
        );
        // Swift offsets it 1 point down from its 42-point line's foot
        let underline = ui.node(
            "underline",
            Node::row()
                .w(Size::Grow)
                .h_px(2.0)
                .margin(Edges::ZERO.t(-1.0)),
        );
        crate::motion::mark(ui, &underline, Rgba::token(INK), state.checked, false);
        return;
    }
    ui.set_node_layout(
        &c.bar,
        &Node::row()
            .w(Size::Grow)
            .h(Size::Grow)
            .gap(2.0)
            .padding(Edges::ZERO.l(2.0).t(2.0).r(2.0)),
    );
    ui.style(&c.bar, &TABBAR_DECK, State::default());
    // The regular captions sit one point above the center used by the selected caption and mark.
    let caption_inset = Edges::ZERO.b(if state.checked { 0.0 } else { 2.0 });
    ui.set_node_layout(
        &c.node,
        &Node::row()
            .w(Size::Grow)
            .h(Size::Grow)
            .gap(6.0)
            .padding(caption_inset)
            .align(Align::Center)
            .justify(Justify::Center),
    );
    // The nav switches plates as the tab releases. Page motion has its own clock.
    ui.style(
        &c.node,
        &States::of(*TABBAR_LOOKS.pick(state)),
        State::default(),
    );
    if state.checked {
        let square = Node::row().w_px(6.0).h_px(6.0);
        if c.text_of(&c.text) == "Find" {
            ui.node("mark", square.look(INK_FILL));
        } else {
            let mark = ui.node("mark", square);
            crate::motion::mark(ui, &mark, Rgba::token(INK), true, true);
        }
    }
    ui.label(
        c.text_of(&c.text),
        if state.checked {
            TEXT_15.color(INK).weight(500)
        } else {
            TEXT_15.color(SECONDARY)
        }
        .role(Role::Unknown),
    );
}

/// The chosen sort key: the selected fill inside a 1.5-point ink border.
const SORT_CHOSEN: States = States::of(SELECTED_FILL.border(Rgba::token(INK), 1.5));

/// The desktop Find field's text: 15 points, ink.
const SEARCH_TEXT: Look = INK_TEXT.font(Font::BODY.size(15.0));
/// The editor's plate is offset to align its text with the caption and shorten the Swift line's top inset.
/// The phone Find field's text: 26 points medium, ink.
const FIND_TEXT: Look = INK_TEXT.font(FIND_FONT);
/// LocalWave's search field (registered as `localwave-search`). `COMPACT`: Swift's phone Find field: a 56-point line of the 26-point
/// editor (the placeholder tertiary; the app focuses it when Find opens) and the 44-point clear glyph 10 points past the gutter, an ink rule
/// 1.5 points under it. Any other variant (`DESKTOP`): a 44-point paper line of the 15-point editor and a 36-point clear key on the key
/// plate. The clear key shows on an empty query too, as Swift's does.
fn search_body(ui: &mut Ui, c: &pxui::bodies::SearchFieldConfig) {
    if matches!(
        c.variant,
        variant::CATALOG_FILTER | variant::CATALOG_FILTER_PHONE
    ) {
        catalog_filter_body(ui, c);
        return;
    }
    let compact = c.variant == variant::COMPACT;
    let index = c.variant == variant::FIND_INDEX;
    let (height, side, keys) = if compact {
        (52.0, 44.0, &ICON_LOOKS)
    } else if index {
        (48.0, 44.0, &ICON_LOOKS)
    } else {
        (44.0, 36.0, &ICON_PLATE_LOOKS)
    };
    ui.set_node_layout(&c.line, &Node::row().w(Size::Grow));
    ui.set_node_layout(&c.well, &Node::column().w(Size::Grow));
    ui.style(
        &c.well,
        if compact || index {
            &BARE
        } else {
            &PAPER_LOOKS
        },
        State::default(),
    );
    let line = ui.node(
        "line",
        Node::row().w(Size::Grow).h_px(height).align(Align::Center),
    );
    ui.within(&line, &mut |ui| {
        let editor = ui.part(
            pxui::Part::EDITOR,
            Node::column()
                .w(Size::Grow)
                .h(Size::Grow)
                .inset(Edges::ZERO.l(if compact || index { 0.0 } else { 2.0 }))
                .look(if compact {
                    FIND_TEXT
                } else if index {
                    INK_TEXT.font(Font::BODY.size(28.0).weight(500).tracking(-0.025))
                } else {
                    SEARCH_TEXT
                }),
        );
        if !ui.slot(c.editor) && (compact || index) {
            let look = if index {
                FIND_PROMPT.font(Font::BODY.size(24.0).tracking(-0.02))
            } else {
                FIND_PROMPT
            };
            ui.style(&editor, &States::of(look), State::default());
        }
        if (!compact && !index) || ui.slot(c.editor) {
            let clear = ui.part(
                pxui::Part::CLEAR,
                Node::column()
                    .w_px(side)
                    .h_px(side)
                    .align(Align::Center)
                    .justify(Justify::Center)
                    .margin(Edges::ZERO.r(if compact { -13.0 } else { 0.0 })),
            );
            // the kit owns the key's state (U2b.4.23); its look's ink draws the X
            let state = State::from(c.clear);
            ui.style(&clear, keys, state);
            let ink = keys.pick(state).text;
            ui.within(&clear, &mut |ui| {
                let glyph = ui.node("glyph", Node::column().w_px(20.0).h_px(20.0));
                ui.canvas(&glyph, move |paint, rect| {
                    if compact || index {
                        crate::icons::close(
                            paint,
                            Rect::new(rect.x + 1.0, rect.y + 1.0, 18.0, 18.0),
                            ink,
                        );
                    } else {
                        paint_icon(paint, Icon::Clear, rect.x, rect.y, ink);
                    }
                });
            });
        } else {
            ui.node(
                "clear-space",
                Node::DEFAULT
                    .w_px(side)
                    .h_px(side)
                    .margin(Edges::ZERO.r(-13.0)),
            );
        }
    });
    if compact {
        // Swift's rule overlays the line's foot
        ui.node(
            "rule",
            Node::column()
                .w(Size::Grow)
                .h_px(1.5)
                .margin(Edges::ZERO.t(-1.5))
                .look(INK_FILL),
        );
    }
}

fn catalog_filter_body(ui: &mut Ui, c: &pxui::bodies::SearchFieldConfig) {
    let phone = c.variant == variant::CATALOG_FILTER_PHONE;
    let height = if phone { 44.0 } else { 30.0 };
    ui.set_node_layout(&c.line, &Node::row().w(Size::Grow));
    ui.set_node_layout(&c.well, &Node::column().w(Size::Grow));
    ui.style(&c.well, &PANEL_LOOKS, State::default());
    let state = State::from(c.state);
    let line = ui.row(
        Node::row()
            .w(Size::Grow)
            .h_px(height)
            .gap(8.0)
            .padding(Edges::ZERO.l(10.0).r(10.0))
            .align(Align::Center),
        |ui| {
            let search = ui.node("search-icon", Node::stack().w_px(14.0).h_px(14.0));
            ui.canvas(&search, |paint, rect| {
                crate::icons::search(paint, rect, Rgba::token(SECONDARY))
            });
            let font = Font::BODY.size(if phone { 16.0 } else { 13.0 });
            let editor = ui.part(
                pxui::Part::EDITOR,
                Node::column()
                    .w(Size::Grow)
                    .h(Size::Grow)
                    .look(INK_TEXT.font(font)),
            );
            if !ui.slot(c.editor) {
                ui.style(
                    &editor,
                    &States::of(SECONDARY_TEXT.font(font)),
                    State::default(),
                );
            } else {
                let clear = ui.part(
                    pxui::Part::CLEAR,
                    Node::stack().w_px(height).h_px(height).center(),
                );
                ui.style(&clear, &ICON_LOOKS, State::from(c.clear));
                ui.canvas(&clear, |paint, rect| {
                    let inset = (rect.w - 14.0) * 0.5;
                    crate::icons::close(
                        paint,
                        Rect::new(rect.x + inset, rect.y + inset, 14.0, 14.0),
                        Rgba::token(SECONDARY),
                    );
                });
            }
        },
    );
    if state.focused {
        ui.canvas_over(&line, |paint, rect| {
            let ink = Fill::new(Rgba::token(INK)).fractional();
            paint.fill(Rect::new(rect.x, rect.y, rect.w, 2.0), ink);
            paint.fill(Rect::new(rect.x, rect.y + rect.h - 2.0, rect.w, 2.0), ink);
            paint.fill(Rect::new(rect.x, rect.y, 2.0, rect.h), ink);
            paint.fill(Rect::new(rect.x + rect.w - 2.0, rect.y, 2.0, rect.h), ink);
        });
    }
}

/// A chip's text: 13 points, secondary, paper while checked.
const CHIP_LABEL: Label = TEXT_13;
/// LocalWave's checkbox (registered as `localwave-chip`). `MARK`: the phone selection mark (`variant::MARK`). Any other variant, the `CHIP` look: a
/// 28 points high and 10 in at each side on desktop, 32 and 12 on phone, ink while checked.
fn chip_body(ui: &mut Ui, c: &pxui::bodies::CheckboxConfig) {
    use pxui::bodies::BodyConfig;
    let on = c.on != 0;
    if c.variant == variant::MARK {
        ui.set_node_layout(&c.row, &Node::column().w_px(20.0).h_px(20.0));
        let (ink, outline, paper) = (Rgba::token(INK), Rgba::token(SECONDARY), Rgba::token(PAPER));
        ui.canvas(&c.row, move |paint, rect| {
            if on {
                paint.fill(Rect::new(rect.x, rect.y, 20.0, 20.0), Fill::new(ink));
                crate::icons::offline(
                    paint,
                    pxui::geom::Rect {
                        x: rect.x + 3.0,
                        y: rect.y + 3.0,
                        w: 14.0,
                        h: 14.0,
                    },
                    true,
                    paper,
                );
            } else {
                paint.stroke(
                    Rect::new(rect.x, rect.y, 20.0, 20.0),
                    Stroke::new(outline).width(1.5),
                );
            }
        });
        return;
    }
    if matches!(c.variant, variant::ARTIST_SCOPE | variant::FIND_FILTER) {
        ui.set_node_layout(
            &c.row,
            &Node::row().w(Size::Fit).h_px(44.0).align(Align::Center),
        );
        ui.row(
            Node::row()
                .w(Size::Fit)
                .h_px(32.0)
                .pad_x(12.0)
                .align(Align::Center)
                .look(if on { INK_FILL } else { PANEL_FILL }),
            |ui| {
                ui.label(
                    c.text_of(&c.label),
                    CHIP_LABEL
                        .color(if on { PAPER } else { SECONDARY })
                        .role(Role::Unknown),
                );
            },
        );
        return;
    }
    let (height, inset) = if super::compact(ui) {
        (32.0, 12.0)
    } else {
        (28.0, 10.0)
    };
    ui.set_node_layout(
        &c.row,
        &Node::row()
            .w(Size::Fit)
            .h_px(height)
            .pad_x(inset)
            .align(Align::Center)
            .flags(Flags::CLIP),
    );
    ui.style(
        &c.row,
        if on { &INK_LOOKS } else { &PANEL_LOOKS },
        State::default(),
    );
    ui.label(
        c.text_of(&c.label),
        CHIP_LABEL
            .color(if on { PAPER } else { SECONDARY })
            .role(Role::Unknown),
    );
}

/// LocalWave's selectable row (registered as `localwave-row`). `SIDE_ROW`: a 32-point sidebar row 8 points in, paper with the
/// panel fill while hovered or held, on the selected fill while selected or under a list's drop look. `SONG_ROW`: a song row as tall as
/// its cells (no inset; they place themselves), paper with the panel wash while hovered or held, on the selected fill while selected
/// (a payload carried over it draws no line: the songs list takes no drops). A 56-point phone song row is a paper stack
/// with the swipe actions below its content. Any other variant keeps the kit's row. The caller's cells follow.
fn row_body(ui: &mut Ui, c: &pxui::bodies::SelectionListConfig) {
    // one look table a variant; the kit picks its look for the state (disabled > checked > pressed > hovered > focused, U2b.4.20)
    let state = State::from(c.state);
    if c.variant == variant::SIDE_ROW {
        // as tall as its content (the sidebar's fitted row), under the menu's 2-point spacing the list's row height carries
        ui.set_node_layout(
            &c.row,
            &Node::row()
                .w(Size::Grow)
                .h(Size::Fit)
                .margin(Edges::ZERO.t(2.0))
                .pad_x(8.0)
                .align(Align::Center),
        );
        // A route change clears its sidebar selection before the new page travels.
        ui.style(
            &c.row,
            &States::of(*SIDE_ROW_LOOKS.pick(state)),
            State::default(),
        );
    } else if c.variant == variant::SONG_ROW {
        ui.set_node_layout(&c.row, &Node::column().w(Size::Grow).h(Size::Fit));
        ui.style(&c.row, &SONG_ROW_LOOKS, state);
    } else if c.variant == variant::PHONE_ROW {
        ui.set_node_layout(&c.row, &Node::stack().w(Size::Grow).h_px(56.0));
        ui.style(&c.row, &PHONE_ROW_LOOKS, state);
    }
    ui.slot(c.content);
}

/// LocalWave's table row (registered as `localwave-row` for `table_row`): a desktop folder row (`FOLDER_ROW`) on its look; any other
/// table row keeps the kit's.
fn table_row_body(ui: &mut Ui, c: &pxui::bodies::TableRowConfig) {
    if c.variant == variant::FOLDER_ROW {
        const LOOKS: States = States::of(Look::NONE).focus(FOCUS_RULE.fill(Rgba::rgba(0, 0, 0, 0)));
        ui.style(&c.row, &LOOKS, State::from(c.state));
        return super::files::row_body(ui, c);
    }
    ui.slot(c.content);
}

const INDEX_LETTER: Label = TEXT_11
    .line_height(11.0)
    .h_px(11.0)
    .color(SECONDARY)
    .role(Role::Unknown);
/// The rail keeps its width and divides the available height evenly, up to 17 points per letter.
/// PXUI reads touch positions from the same shares that lay out the labels.
fn index_body(ui: &mut Ui, c: &pxui::bodies::SectionIndexConfig) {
    use pxui::bodies::BodyConfig;
    let count = c.letters.len;
    let artists = c.variant == variant::ARTIST_RAIL;
    ui.set_node_layout(
        &c.node,
        &Node::column()
            .w_px(if artists { 36.0 } else { 28.0 })
            .h(Size::Grow)
            .max_h(count as f32 * 17.0)
            .margin(Edges::ZERO.r(if artists { 0.0 } else { 8.0 })),
    );
    for i in 0..count {
        ui.row(
            Node::row()
                .w(Size::Grow)
                .h(Size::Grow)
                .padding(Edges::ZERO.r(if artists { 8.0 } else { 0.0 }))
                .gap(3.0)
                .align(Align::Center)
                .justify(Justify::End),
            |ui| {
                ui.label(c.text_at(&c.letters, i), INDEX_LETTER);
                let tick = ui.node("tick", Node::row().w_px(8.0).h_px(1.5));
                ui.canvas(&tick, |paint, rect| {
                    paint.fill(rect, Fill::new(Rgba::token(SECONDARY)).fractional());
                });
            },
        );
    }
}

/// A badge's text: paper 11 points in its 15.4-point line.
const BADGE_TEXT: Label = TEXT_11.color(PAPER);
/// A badge's plate: paper 11-point text on ink.
const BADGE_PLATE: States = States::of(text(PAPER, 11.0).fill(Rgba::token(INK)));
/// LocalWave's badge (registered as `localwave-badge`): its text in paper 11 points on an ink plate 6 points wider each side and
/// 1 taller (Swift's `.padding(.horizontal, 6).padding(.vertical, 1)`).
fn badge_body(ui: &mut Ui, c: &pxui::bodies::BadgeConfig) {
    use pxui::bodies::BodyConfig;
    ui.set_node_layout(
        &c.node,
        &Node::row()
            .w(Size::Fit)
            .h(Size::Fit)
            .padding(Edges::new(6.0, 1.0, 6.0, 1.0)),
    );
    ui.style(&c.node, &BADGE_PLATE, State::default());
    ui.label(c.text_of(&c.text), BADGE_TEXT);
}

/// LocalWave's progress (registered as `localwave-progress`), the `METER` look: a 4-point line track 10 points under the row
/// above, 8 in from each side, filled in ink to the value (no label: the caller lays its own); `BAR` the track alone, as wide as
/// its row (the caller places it). Without a value, whatever the variant: `loading_dots`.
fn progress_body(ui: &mut Ui, c: &pxui::bodies::ProgressConfig) {
    if c.value().is_none() {
        loading_dots(ui, &c.row);
        return;
    }
    let bar = Node::row().w(Size::Grow).h_px(4.0);
    ui.set_node_layout(
        &c.row,
        &if c.variant == variant::BAR {
            bar
        } else {
            bar.margin(Edges::ZERO.t(10.0).l(8.0).r(8.0))
        },
    );
    let recolor = c.variant == variant::METER;
    let track = ui.part(
        pxui::Part::TRACK,
        Node::row()
            .w(Size::Grow)
            .h(Size::Grow)
            .look(if recolor { Look::NONE } else { LINE_FILL }),
    );
    if recolor {
        ui.canvas(&track, |paint, rect| {
            paint.fill(rect, Fill::new(Rgba::token(super::LINE)));
        });
    }
    let fraction = c.value().map_or(0.0, |v| v.clamp(0.0, 1.0));
    ui.within(&track, &mut |ui| {
        let fill = ui.node(
            "fill",
            Node::column()
                .w(Size::Pct(fraction))
                .h(Size::Grow)
                .look(if recolor { Look::NONE } else { INK_FILL }),
        );
        if recolor {
            ui.canvas(&fill, |paint, rect| {
                paint.fill(rect, Fill::new(Rgba::token(INK)));
            });
        }
    });
}

/// Indeterminate work: five dots run in, drift across the middle together and run out. Shows nothing with reduced motion, so
/// words must say the same.
fn loading_dots(ui: &mut Ui, row: &Handle) {
    use crate::motion::{ease_in, out};
    use pxui::{
        Fill, Keyframes,
        theme::{ColorToken, Curve},
        ui::Keyframe,
    };
    const DOT: f32 = 4.0;
    const LINEAR: Curve = Curve::Bezier {
        duration: 0.8,
        points: [0.25, 0.25, 0.75, 0.75],
    };
    const LAP: Keyframes = Keyframes::DEFAULT.repeat(pxui::Repeat::Forever);
    ui.set_node_layout(
        row,
        &Node::stack()
            .w(Size::Grow)
            .h_px(DOT)
            .flags(pxui::Flags::CLIP),
    );
    let width = ui.rect(row).w;
    if ui.tokens().reduced_motion || width <= 0.0 {
        return;
    }
    let fresh = ui.state(row, 0) != width.to_bits() as i64;
    ui.set_state(row, width.to_bits() as i64);
    ui.within(row, &mut |ui| {
        for index in 0..5 {
            let dot = ui.view_of(pxui::Key::Id(index), &0, |ui| {
                let dot = ui.node("dot", Node::column().w_px(DOT).h_px(DOT));
                ui.canvas(&dot, |paint, rect| {
                    paint.fill(rect, Fill::new(Rgba::token(ColorToken::ACCENT)))
                });
            });
            ui.set_node_layout(&dot, &Node::column().w_px(DOT).h_px(DOT).at(-DOT, 0.0));
            if fresh {
                let (near, far) = (width * 0.4, width * 0.6);
                ui.animate_keys(
                    &dot,
                    &[
                        Keyframe::offset(0.0, 0.0, 0.0),
                        Keyframe::offset(0.6, near, 0.0).curve(out(0.6)),
                        Keyframe::offset(1.4, far, 0.0).curve(LINEAR),
                        Keyframe::offset(2.0, width + DOT, 0.0).curve(ease_in(0.6)),
                        Keyframe::offset(2.6, width + DOT, 0.0),
                    ],
                    &LAP.offset(2.6 - index as f32 * 0.14),
                );
            }
        }
    });
}

#[cfg(test)]
mod body_tests {
    use super::*;
    use pxui::{FrameIn, Platform, ThemeHandle};

    /// The app theme with its U4a body lines (`localwave-button`, `-row`, `-heading`, `-badge`, `-progress`, `-chip`) or without them (the kit's
    /// bodies), the bodies registered either way.
    fn ui(app: bool) -> Ui {
        let mut ui = crate::test_ui(Platform::Apple, Some(15), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let source = include_str!("../../themes/app-light.theme");
        let kit: String = source
            .lines()
            .filter(|l| {
                ![
                    "button.body",
                    "selection_list.body",
                    "table_row.body",
                    "badge.body",
                    "progress.body",
                    "checkbox.body",
                    "segmented.body",
                    "search_field.body",
                    "modal.body",
                    "table_head.body",
                    "inspector_section.body",
                ]
                .iter()
                .any(|k| l.starts_with(k))
            })
            .map(|l| format!("{l}\n"))
            .collect();
        let mut theme = ThemeHandle::parse(if app { source } else { &kit }).unwrap();
        crate::apply_palette(&mut theme, false);
        ui.set_theme(&theme).unwrap();
        ui
    }
    fn frames(ui: &mut Ui, build: &mut dyn FnMut(&mut Ui)) {
        for _ in 0..2 {
            crate::testing::frame(ui, &FrameIn::new(200.0, 300.0).reduced_motion(true), build)
                .unwrap();
        }
    }
    fn node(ui: &Ui, name: &str) -> pxui::Rect {
        ui.a11y_nodes()
            .iter()
            .find(|n| ui.a11y_name_of(n) == name)
            .unwrap_or_else(|| panic!("no {name}"))
            .rect
    }
    fn colored(ui: &Ui, color: [u8; 4]) -> Vec<[f32; 4]> {
        ui.layers()
            .flat_map(|l| l.instances.iter())
            .filter(|i| i.color == color)
            .map(|i| i.rect)
            .collect()
    }
    const INK_RGBA: [u8; 4] = [0x11, 0x11, 0x11, 255];
    const SELECTED_RGBA: [u8; 4] = [0xD3, 0xD3, 0xD3, 255];

    /// U4a.7/U4a.8 bodies: `CHIPS` chips share their strip, 28 high, the stored choice on ink; a `SETTING` row is at least 60 high; a
    /// `LINK` underlines its text with a 1-point rule as wide as it, in the text's ink; `PRIMARY` centres its label on ink; `localwave-disclosure` is a
    /// 19.5-point header, its content under it while open. The kit's bodies draw none of these.
    #[test]
    fn settings_and_onboarding_bodies_draw_their_structures() {
        const ITEMS: [pxui::Segment; 2] = [
            pxui::Segment::new("4 GB").id(4),
            pxui::Segment::new("8 GB").id(8),
        ];
        const CHIPS: pxui::Segmented = pxui::Segmented::DEFAULT
            .h_px(32.0)
            .padding(2.0)
            .variant(variant::CHIPS)
            .w_px(120.0);
        const SETTING: pxui::Button = pxui::Button::DEFAULT
            .variant(variant::SETTING)
            .detail("Detail");
        const LINK: pxui::Button = pxui::Button::DEFAULT
            .variant(variant::LINK)
            .size(Size::Fit, Size::Px(44.0))
            .centered()
            .pad(Edges::ZERO)
            .label(LEAD_INK);
        const PRIMARY: pxui::Button = pxui::Button::DEFAULT
            .variant(variant::PRIMARY)
            .size(Size::Px(200.0), Size::Px(52.0))
            .label(TEXT_15.color(PAPER))
            .look(&INK_LOOKS);
        let mut build = |ui: &mut Ui| {
            ui.column(Node::column().w(Size::Grow), |ui| {
                ui.segmented("chips", &ITEMS, Some(1), &CHIPS);
                ui.button("rescan", "Rescan", &SETTING);
                ui.button("link", "Link", &LINK);
                ui.button("primary", "Go", &PRIMARY);
                ui.disclosure(
                    "more",
                    "More",
                    true,
                    &pxui::Disclosure::DEFAULT,
                    &mut |ui| {
                        ui.label("Inside", TEXT_13);
                    },
                );
            });
        };
        let (mut app, mut kit) = (ui(true), ui(false));
        frames(&mut app, &mut build);
        frames(&mut kit, &mut build);
        let ink_chips = |ui: &Ui| {
            colored(ui, INK_RGBA)
                .into_iter()
                .filter(|r| r[3] - r[1] == 32.0)
                .count()
        };
        assert_eq!(
            (ink_chips(&app), ink_chips(&kit)),
            (1, 0),
            "the stored chip is a 32-point ink chip on phone"
        );
        assert_eq!(
            (
                node(&app, "Rescan").h >= 60.0,
                node(&kit, "Rescan").h >= 60.0
            ),
            (true, false),
            "a settings row is at least 60 high"
        );
        let link = node(&app, "Link");
        let rules = |ui: &Ui| {
            colored(ui, INK_RGBA)
                .into_iter()
                .filter(|r| r[3] - r[1] == 1.0 && r[1] >= link.y && r[1] < link.y + link.h)
                .count()
        };
        assert!(
            rules(&app) >= 1 && rules(&kit) == 0,
            "the link is underlined in its text's ink"
        );
        let plates = |ui: &Ui| {
            colored(ui, INK_RGBA)
                .into_iter()
                .filter(|r| r[2] - r[0] == 200.0 && r[3] - r[1] == 52.0)
                .count()
        };
        let go = node(&app, "Go");
        let label = colored(&app, [0xF3, 0xF3, 0xF3, 255])
            .into_iter()
            .filter(|r| r[1] >= go.y && r[3] <= go.y + go.h)
            .fold((f32::MAX, 0.0f32), |(a, b), r| (a.min(r[0]), b.max(r[2])));
        assert_eq!(plates(&app), 1, "the primary key is an ink plate");
        assert!(
            ((label.0 - go.x) - (go.x + go.w - label.1)).abs() <= 1.0,
            "the primary key centres its label: {label:?} in {go:?}"
        );
        let (head, inside) = (node(&app, "More"), node(&app, "Inside"));
        assert_eq!(head.h, 19.5, "the disclosure header is 19.5 high");
        assert!(
            inside.y >= head.y + head.h,
            "the content is under the header"
        );
        assert_ne!(
            node(&kit, "More").h,
            19.5,
            "the theme line selects the disclosure body"
        );
    }

    /// `localwave-button` / `ROW` with `Button::axis(Axis::Column)`: the detail sits under the title, both from the box's start.
    #[test]
    fn a_row_column_stacks_its_detail_under_its_title() {
        const TITLES: pxui::Button = pxui::Button::DEFAULT
            .variant(variant::ROW)
            .size(Size::Grow, Size::Px(60.0))
            .align(Justify::Start)
            .axis(Axis::Column)
            .label(TEXT_20.grow())
            .detail_label(CAPTION.grow().h_px(18.2))
            .detail("From Library");
        let mut ui = ui(true);
        frames(&mut ui, &mut |ui| {
            ui.column(Node::column().w(Size::Grow), |ui| {
                ui.button("t", "Queue", &TITLES);
            });
        });
        // the button is named by its title; the detail starts under the title's 28-point line
        let (button, detail) = (node(&ui, "Queue"), node(&ui, "From Library"));
        assert_eq!(
            (detail.x, detail.y),
            (button.x, button.y + 28.0),
            "{button:?} {detail:?}"
        );
    }

    /// `modal.body = localwave-modal`: a bottom, top or full sheet's content starts at the sheet's own edge (no kit edge or inset); a
    /// centred modal is the kit's sheet, its content one point in.
    #[test]
    fn localwave_modal_dresses_bottom_sheets_and_leaves_centred_ones_to_the_kit() {
        for (present, inset) in [
            (pxui::Presentation::Bottom, 0.0),
            (pxui::Presentation::Top, 0.0),
            (pxui::Presentation::Full, 0.0),
            (pxui::Presentation::Centered, 1.0),
        ] {
            for (app, inset) in [(true, inset), (false, 1.0)] {
                let mut ui = ui(app);
                let sheet = Overlay::DEFAULT.present(present).name("Sheet");
                frames(&mut ui, &mut |ui| {
                    ui.modal("m", &sheet, |ui| {
                        let c =
                            ui.node("c", Node::column().w_px(100.0).h_px(50.0).role(Role::Label));
                        ui.a11y_name(&c, "Content");
                    });
                });
                let (s, c) = (node(&ui, "Sheet"), node(&ui, "Content"));
                assert_eq!(
                    (c.x - s.x, c.y - s.y),
                    (inset, inset),
                    "{present:?} app {app}: {s:?} {c:?}"
                );
            }
        }
    }

    /// `dialog.body = localwave-sheet`: `FORM` stacks its content 4 apart (Edit Metadata), any other variant 12.
    #[test]
    fn localwave_sheet_stacks_a_form_four_apart() {
        for (dialog, gap) in [
            (Dialog::DEFAULT.variant(variant::FORM), 4.0),
            (Dialog::DEFAULT, 12.0),
        ] {
            let mut ui = ui(true);
            frames(&mut ui, &mut |ui| {
                ui.dialog(
                    "d",
                    "Title",
                    &[DialogButton::new("OK")],
                    &dialog,
                    &mut |ui| {
                        ui.label("Above", TEXT_12.grow().h_px(16.0));
                        ui.label("Below", TEXT_12.grow().h_px(16.0));
                    },
                );
            });
            let (a, b) = (node(&ui, "Above"), node(&ui, "Below"));
            assert_eq!(
                b.y - (a.y + a.h),
                gap,
                "variant {}: {a:?} {b:?}",
                dialog.variant
            );
        }
    }

    /// U2b.4.38: a sheet's buttons are the kit's (`DialogConfig.built_in`), drawn by the button body as the sheet's keys for the sheet's
    /// variant: a confirmation sheet's keys 100 by 44 (a phone's plate) on the panel fill, a disabled one not enabled; an Add music
    /// sheet's detailed button a choice as wide as the sheet's content, its Close a 100-point key under it. The kit takes their presses.
    #[test]
    fn localwave_sheet_keys_are_the_kits_buttons_in_the_sheets_look() {
        let ui_of = ui;
        let button = |ui: &Ui, name: &str| {
            ui.a11y_nodes()
                .iter()
                .find(|n| n.is_role(Role::Button) && ui.a11y_name_of(n) == name)
                .map(|n| (n.rect, n.states & pxui::A11yStates::ENABLED.bits() != 0))
                .unwrap_or_else(|| panic!("no button {name}"))
        };
        let mut ui = ui(true);
        let chosen = std::cell::Cell::new(None);
        let mut build = |ui: &mut Ui| {
            let buttons = [
                DialogButton::new("Cancel").cancel(),
                DialogButton::new("Remove").danger().disabled(true),
            ];
            if let Some(i) = ui
                .dialog(
                    "d",
                    "Remove folder?",
                    &buttons,
                    &super::super::files::SHEET_DIALOG.w_px(180.0),
                    &mut |_| {},
                )
                .chosen
            {
                chosen.set(Some(i));
            }
        };
        frames(&mut ui, &mut build);
        let ((cancel, on), (remove, remove_on)) = (button(&ui, "Cancel"), button(&ui, "Remove"));
        assert_eq!(
            (cancel.w, cancel.h, remove.w, on, remove_on),
            (100.0, 44.0, 100.0, true, false),
            "{cancel:?} {remove:?}"
        );
        assert_eq!(
            remove.x - cancel.x,
            108.0,
            "the keys sit side by side from the start, 8 apart"
        );
        let id = ui
            .a11y_nodes()
            .iter()
            .find(|n| n.is_role(Role::Button) && ui.a11y_name_of(n) == "Cancel")
            .unwrap()
            .id;
        ui.inject_a11y(&[pxui::A11yAction {
            id,
            action_code: 1,
            ..Default::default()
        }]);
        crate::testing::frame(
            &mut ui,
            &FrameIn::new(200.0, 300.0).reduced_motion(true),
            &mut build,
        )
        .unwrap();
        assert_eq!(chosen.get(), Some(0), "the kit takes the key's press");
        let mut ui = ui_of(true);
        frames(&mut ui, &mut |ui| {
            let buttons = [
                DialogButton::new("A folder").detail("Watched for changes."),
                DialogButton::new("Close").cancel(),
            ];
            ui.dialog(
                "m",
                "Add music",
                &buttons,
                &Dialog::DEFAULT.variant(variant::CHOICES).w_px(180.0),
                &mut |_| {},
            );
        });
        let ((choice, _), (close, _)) = (button(&ui, "A folder"), button(&ui, "Close"));
        assert_eq!(
            (choice.w, close.w, close.x),
            (180.0 - 32.0 - 2.0, 100.0, choice.x),
            "a full-width choice (the sheet's content inside its 1-point border), Close a key under it: {choice:?} {close:?}"
        );
        assert!(
            close.y >= choice.y + choice.h + 8.0,
            "8 apart: {choice:?} {close:?}"
        );
    }

    /// `button.body = localwave-button`: a `ROW` button is exactly its size (the kit's line adds a margin round its box), its accessory
    /// a label at its end; a variant-0 button draws exactly what the kit's body draws (`built_in`).
    #[test]
    fn localwave_button_lays_out_rows_and_leaves_variant_zero_to_the_kit() {
        const ROW: pxui::Button = pxui::Button::DEFAULT
            .variant(variant::ROW)
            .size(Size::Grow, Size::Px(34.0))
            .align(Justify::Start)
            .pad(Edges::new(10.0, 0.0, 10.0, 0.0))
            .label(TEXT_14.grow().h_px(20.0).color(SECONDARY))
            .accessory("⌘K");
        let mut rows = |ui: &mut Ui| {
            ui.column(Node::column().w(Size::Grow), |ui| {
                ui.button("a", "Alpha", &ROW);
                ui.button("b", "Beta", &ROW);
            });
        };
        let (mut app, mut kit) = (ui(true), ui(false));
        frames(&mut app, &mut rows);
        frames(&mut kit, &mut rows);
        let (a, b) = (node(&app, "Alpha"), node(&app, "Beta"));
        assert_eq!(
            (a.h, b.y - a.y),
            (34.0, 34.0),
            "the ROW box is its size, stacked without a margin"
        );
        assert_ne!(
            node(&kit, "Beta").y - node(&kit, "Alpha").y,
            34.0,
            "the kit's line adds a margin: the theme line selects the body"
        );
        let accessory = app
            .a11y_nodes()
            .iter()
            .filter(|n| app.a11y_name_of(n) == "⌘K")
            .map(|n| n.rect)
            .next()
            .unwrap();
        assert!(
            (accessory.x + accessory.w - (a.x + a.w - 10.0)).abs() < 1.0,
            "the accessory ends 10 in: {accessory:?} in {a:?}"
        );
        // a KEY given its own contents centres them in its box (the phone's "Show all 12 songs")
        let mut given = |ui: &mut Ui| {
            const KEY: pxui::Button = pxui::Button::DEFAULT
                .variant(variant::KEY)
                .size(Size::Grow, Size::Px(56.0))
                .centered()
                .look(&PANEL_LOOKS)
                .name("Show all");
            ui.button_content("given", &KEY, |ui, _| {
                ui.label("Inside", TEXT_12);
            });
        };
        let mut content = ui(true);
        frames(&mut content, &mut given);
        let (key, inside) = (node(&content, "Show all"), node(&content, "Inside"));
        assert!(
            (inside.x + inside.w / 2.0 - key.x - key.w / 2.0).abs() < 1.0,
            "{inside:?} is centred in {key:?}"
        );
        let mut plain = |ui: &mut Ui| {
            ui.button_content(
                "k",
                &pxui::Button::sized(60.0, 24.0)
                    .name("Key")
                    .look(&PANEL_LOOKS),
                |ui, _| {
                    ui.label("Key", TEXT_12);
                },
            );
        };
        let (mut app, mut kit) = (ui(true), ui(false));
        frames(&mut app, &mut plain);
        frames(&mut kit, &mut plain);
        let draw = |ui: &Ui| {
            ui.layers()
                .flat_map(|l| l.instances.iter())
                .map(|i| (i.rect, i.color))
                .collect::<Vec<_>>()
        };
        assert_eq!(draw(&app), draw(&kit), "variant 0 is the kit's button");
    }

    /// `selection_list.body = localwave-row`: a `SIDE_ROW` row is as tall as its content (the sidebar's fitted 32 points here) under
    /// the 2-point spacing its list row carries, on the selected fill when selected (the kit's list row has its own look).
    #[test]
    fn localwave_side_row_draws_the_sidebar_row() {
        const LIST: pxui::SelectionList = pxui::SelectionList::DEFAULT
            .row_h(34.0)
            .variant(variant::SIDE_ROW)
            .bare()
            .fit();
        let state = std::cell::RefCell::new(pxui::ListState {
            rows: vec![pxui::ListState::SELECTED, 0],
            ..pxui::ListState::new()
        });
        let mut build = |ui: &mut Ui| {
            ui.selection_list(
                "rows",
                2,
                &|i| i as i64,
                &mut state.borrow_mut(),
                &LIST,
                &mut |ui, part, _| {
                    if let SectionPart::Row(i) = part {
                        ui.row(Node::row().w(Size::Grow).h_px(32.0), |ui| {
                            ui.label(["One", "Two"][i], SIDE_TEXT);
                        });
                    }
                },
            );
        };
        const SIDE_TEXT: Label = TEXT_14.grow().h_px(20.0).color(SECONDARY);
        let (mut app, mut kit) = (ui(true), ui(false));
        frames(&mut app, &mut build);
        frames(&mut kit, &mut build);
        assert_eq!(
            colored(&app, SELECTED_RGBA),
            vec![[0.0, 2.0, 200.0, 34.0]],
            "the selected row on the selected fill"
        );
        assert!(
            colored(&kit, SELECTED_RGBA).is_empty(),
            "the kit's row has its own look: the theme line selects the body"
        );
    }

    /// A phone row is 56 points and keeps its paper when selected.
    #[test]
    fn localwave_phone_row_draws_the_phone_row() {
        const LIST: pxui::SelectionList = pxui::SelectionList::DEFAULT
            .mode(pxui::SelectMode::Toggle)
            .row_h(56.0)
            .variant(variant::PHONE_ROW)
            .bare()
            .fit();
        let state = std::cell::RefCell::new(pxui::ListState {
            rows: vec![0, pxui::ListState::SELECTED],
            ..pxui::ListState::new()
        });
        let mut build = |ui: &mut Ui| {
            ui.selection_list(
                "rows",
                2,
                &|i| i as i64,
                &mut state.borrow_mut(),
                &LIST,
                &mut |ui, part, _| {
                    if let SectionPart::Row(_) = part {
                        ui.node("content", Node::row().w(Size::Grow).h_px(20.0));
                    }
                },
            );
        };
        let (mut app, mut kit) = (ui(true), ui(false));
        frames(&mut app, &mut build);
        frames(&mut kit, &mut build);
        assert!(
            colored(&app, SELECTED_RGBA).is_empty(),
            "marking keeps the paper"
        );
        assert!(
            colored(&kit, SELECTED_RGBA).is_empty(),
            "the kit's row has its own look: the theme line selects the body"
        );
    }

    /// Review 2: a list or table that selects nothing (`SelectMode::None`) still shows the keyboard's row. After an arrow key reaches
    /// the window's default key target, the phone row (`PHONE_ROW`) and the folder table row (`FOLDER_ROW`) under the keyboard draw the
    /// accent rule along their leading edge; the other rows do not.
    #[test]
    fn the_keyboard_row_of_a_list_that_selects_nothing_is_styled_focused() {
        const LIST: pxui::SelectionList = pxui::SelectionList::DEFAULT
            .mode(pxui::SelectMode::None)
            .open_on_click(true)
            .row_h(56.0)
            .variant(variant::PHONE_ROW)
            .bare();
        const COLUMNS: [pxui::Column; 1] = [pxui::Column::new("Name").share(1.0)];
        const TABLE: pxui::Table = pxui::Table::DEFAULT
            .mode(pxui::SelectMode::None)
            .open_on_click(true)
            .bare()
            .row_h(38.0)
            .head(pxui::TableHead::DEFAULT.h_px(38.0))
            .variant(variant::FOLDER_ROW);
        let list = std::cell::RefCell::new(pxui::ListState {
            rows: vec![0; 3],
            ..pxui::ListState::new()
        });
        let table = std::cell::RefCell::new(pxui::TableState::new());
        let mut phone = |ui: &mut Ui| {
            let r = ui.selection_list(
                "rows",
                3,
                &|i| i as i64,
                &mut list.borrow_mut(),
                &LIST,
                &mut |ui, part, _| {
                    if let SectionPart::Row(_) = part {
                        ui.node("content", Node::row().w(Size::Grow).h_px(20.0));
                    }
                },
            );
            ui.focus_default(&r.handle);
        };
        let mut folder = |ui: &mut Ui| {
            let r = ui.table(
                "entries",
                &COLUMNS,
                3,
                &|i| i as i64,
                &mut table.borrow_mut(),
                &TABLE,
                &mut |ui, _, _, _| {
                    ui.node("cell", Node::row().w(Size::Grow).h_px(20.0));
                },
            );
            ui.focus_default(&r.rows.handle);
        };
        for (build, row_h, top) in [
            (&mut phone as &mut dyn FnMut(&mut Ui), 56.0, 0.0),
            (&mut folder, 38.0, 38.0),
        ] {
            let mut ui = ui(true);
            let accent = {
                let a = ui.theme().tokens.accent;
                [a.r, a.g, a.b, a.a]
            };
            frames(&mut ui, build);
            // the accent's 1-point leading rules, by the row they start in
            let rules = |ui: &Ui| {
                colored(ui, accent)
                    .into_iter()
                    .filter(|r| r[2] - r[0] == 1.0)
                    .map(|r| ((r[1] - top) / row_h) as usize)
                    .collect::<Vec<_>>()
            };
            assert!(
                rules(&ui).is_empty(),
                "no keyboard row before a key: {:?}",
                rules(&ui)
            );
            {
                let code = input::Key::ArrowDown.code();
                let events = [
                    pxui::Event::key(pxui::Event::KEY_PRESSED, code),
                    pxui::Event::key(pxui::Event::KEY_RELEASED, code),
                ];
                let mut frame = FrameIn::new(200.0, 300.0);
                frame = frame.events(&events[..]);
                crate::testing::frame(&mut ui, &frame, build).unwrap();
                frames(&mut ui, build);
            }
            assert_eq!(
                rules(&ui),
                vec![1],
                "row height {row_h}: the keyboard's row (the second, after one arrow) is styled focused"
            );
        }
    }

    /// `selection_list.body = localwave-row` / `SONG_ROW`: a song row is as tall as its cells (no inset; the list's row height is only
    /// the estimate), on the selected fill when selected. `table_head.body = localwave-heading`: the "#" heading's text starts 32
    /// points into its column and Title's 8 (the kit's heading insets both alike).
    #[test]
    fn localwave_song_row_and_heading_draw_their_structures() {
        const LIST: pxui::SelectionList = pxui::SelectionList::DEFAULT
            .mode(pxui::SelectMode::Multi)
            .row_h(38.0)
            .measured()
            .variant(variant::SONG_ROW)
            .bare();
        const COLUMNS: [pxui::Column; 2] = [
            pxui::Column::new("#").id(0).w_px(59.0).grip(false),
            pxui::Column::new("Title").id(1).w_px(139.0).grip(false),
        ];
        let state = std::cell::RefCell::new(pxui::ListState {
            rows: vec![pxui::ListState::SELECTED, 0],
            ..pxui::ListState::new()
        });
        let table = std::cell::RefCell::new(pxui::TableState::new());
        let mut build = |ui: &mut Ui| {
            ui.column(Node::column().w(Size::Grow).h_px(40.0), |ui| {
                ui.table_head(
                    "head",
                    &COLUMNS,
                    &mut table.borrow_mut(),
                    &pxui::TableHead::DEFAULT
                        .h_px(40.0)
                        .variant(variant::SONG_HEADING),
                );
            });
            ui.column(Node::column().w(Size::Grow).h(Size::Grow), |ui| {
                ui.selection_list(
                    "rows",
                    2,
                    &|i| i as i64,
                    &mut state.borrow_mut(),
                    &LIST,
                    &mut |ui, part, _| {
                        if let SectionPart::Row(_) = part {
                            ui.node("cells", Node::column().w(Size::Grow).h_px(44.0));
                        }
                    },
                );
            });
        };
        let (mut app, mut kit) = (ui(true), ui(false));
        frames(&mut app, &mut build);
        frames(&mut kit, &mut build);
        assert_eq!(
            colored(&app, SELECTED_RGBA),
            vec![[0.0, 40.0, 200.0, 84.0]],
            "the selected row, as tall as its cells (44), on the selected fill"
        );
        assert!(
            colored(&kit, SELECTED_RGBA).is_empty(),
            "the kit's row has its own look: the theme line selects the body"
        );
        // the headings' text: the glyphs in the heading band (instance rects are x0, y0, x1, y1), leftmost in each column
        let first = |ui: &Ui, from: f32, to: f32| {
            ui.layers()
                .flat_map(|l| l.instances.iter())
                .map(|i| i.rect)
                .filter(|r| r[3] <= 40.0 && r[2] - r[0] < 20.0 && r[0] >= from && r[0] < to)
                .map(|r| r[0])
                .fold(f32::MAX, f32::min)
        };
        let (number, title) = (first(&app, 0.0, 60.0), first(&app, 60.0, 200.0));
        assert!(
            (32.0..34.0).contains(&number) && (68.0..70.0).contains(&title),
            "headings 32 and 8 in: # at {number}, Title at {title}"
        );
        let (number, title) = (first(&kit, 0.0, 60.0), first(&kit, 60.0, 200.0));
        assert!(
            (title - 60.0 - number).abs() < 2.0,
            "the kit insets both alike: # at {number}, Title at {title}"
        );
    }

    /// `table_head.body = localwave-heading` (U2b.4.36): a heading that is not a song column's (no `SONG_HEADING`) runs the kit's
    /// built-in heading, drawing exactly what the kit draws (instances and accessibility).
    #[test]
    fn localwave_heading_draws_the_kit_heading_for_other_tables() {
        const COLUMNS: [pxui::Column; 2] = [
            pxui::Column::new("Name").share(1.0),
            pxui::Column::new("Time").w_px(84.0).grip(false),
        ];
        let table = std::cell::RefCell::new(pxui::TableState::new());
        let mut build = |ui: &mut Ui| {
            ui.column(Node::column().w(Size::Grow).h_px(38.0), |ui| {
                ui.table_head(
                    "head",
                    &COLUMNS,
                    &mut table.borrow_mut(),
                    &pxui::TableHead::DEFAULT.h_px(38.0),
                );
            });
        };
        let (mut app, mut kit) = (ui(true), ui(false));
        frames(&mut app, &mut build);
        frames(&mut kit, &mut build);
        let drawn = |ui: &Ui| {
            (
                format!(
                    "{:?}",
                    ui.layers()
                        .flat_map(|l| l.instances.iter())
                        .collect::<Vec<_>>()
                ),
                ui.a11y_nodes()
                    .iter()
                    .map(|n| (n.role, n.states, ui.a11y_name_of(n).to_owned()))
                    .collect::<Vec<_>>(),
            )
        };
        let (app, kit) = (drawn(&app), drawn(&kit));
        assert!(
            kit.1.iter().any(|n| n.2 == "Name"),
            "the kit names its headings"
        );
        assert_eq!(
            app, kit,
            "the app body hands another table's heading to the kit"
        );
    }

    /// `badge.body = localwave-badge` and `progress.body = localwave-progress`: the badge is paper text on an ink plate 16 points high;
    /// the meter a 4-point track 10 under its row's top and 8 in, inked to the value.
    #[test]
    fn localwave_badge_and_meter_draw_their_structures() {
        const BADGE_STYLE: pxui::Badge = pxui::Badge::DEFAULT.variant(variant::BADGE);
        const METER_STYLE: pxui::Progress = pxui::Progress::DEFAULT.variant(variant::METER);
        let mut build = |ui: &mut Ui| {
            ui.row(Node::row(), |ui| {
                ui.badge("badge", "Reconnect", "Reconnect", &BADGE_STYLE);
            });
            ui.column(Node::column().w_px(200.0), |ui| {
                ui.progress("meter", "Offline space", Some(0.25), &METER_STYLE);
            });
        };
        let (mut app, mut kit) = (ui(true), ui(false));
        frames(&mut app, &mut build);
        frames(&mut kit, &mut build);
        let plates = colored(&app, INK_RGBA);
        // Swift's 11-point line padded 1 above and below and 6 each side
        assert!(
            plates.iter().any(|r| r[1] == 0.0
                && (r[3] - r[1] - 17.4).abs() < 0.5
                && r[2] - r[0] > 12.0
                && r[2] - r[0] < 120.0),
            "an ink plate 17.4 high, as wide as its text and 12: {plates:?}"
        );
        let track = node(&app, "Offline space");
        assert_eq!(
            (track.x, track.w, track.h),
            (8.0, 184.0, 4.0),
            "the track 8 in from each side, 4 high"
        );
        assert!(
            plates
                .iter()
                .any(|r| r[0] == 8.0 && r[2] == 8.0 + 46.0 && (r[1] - track.y).abs() < 0.5),
            "the fill inked to a quarter: {plates:?} on {track:?}"
        );
        let kit_track = node(&kit, "Offline space");
        assert_ne!(
            (kit_track.x, kit_track.w),
            (8.0, 184.0),
            "the kit's progress: the theme line selects the body"
        );
    }

    /// `localwave-button` `TOOL`: the key fits its 10-point sides, icon, 6-point gap and whole-pixel label, 30 high, the selected fill
    /// while checked; `checkbox.body = localwave-chip`: a 32-point pill on ink while on.
    #[test]
    fn localwave_tool_and_chip_draw_their_structures() {
        let mut build = |ui: &mut Ui| {
            ui.row(Node::row(), |ui| {
                ui.button(
                    "play",
                    "Play all",
                    &TOOL
                        .icon(super::super::kit::icon_drawing(
                            super::super::kit::Icon::Play,
                        ))
                        .icon_size(16.0)
                        .selected(true),
                );
                ui.checkbox("flac", "flac", true, &CHIP);
            });
        };
        let (mut app, mut kit) = (ui(true), ui(false));
        frames(&mut app, &mut build);
        frames(&mut kit, &mut build);
        let width = app
            .text_service()
            .width("Play all", TOOL_LABEL, None)
            .unwrap()
            .ceil();
        let tool = node(&app, "Play all");
        assert_eq!(
            (tool.w, tool.h),
            (10.0 + 16.0 + 6.0 + width + 10.0, 30.0),
            "the tool fits its parts"
        );
        assert!(
            colored(&app, SELECTED_RGBA).contains(&[
                tool.x,
                tool.y,
                tool.x + tool.w,
                tool.y + tool.h
            ]),
            "checked: the selected fill"
        );
        assert_ne!(
            node(&kit, "Play all").w,
            tool.w,
            "the kit's button lays out its own way: the theme line selects the body"
        );
        let chip = node(&app, "flac");
        assert_eq!(chip.h, 32.0);
        assert!(
            colored(&app, INK_RGBA).contains(&[chip.x, chip.y, chip.x + chip.w, chip.y + chip.h]),
            "on: the ink plate"
        );
        assert!(
            !colored(&kit, INK_RGBA).iter().any(|r| r[3] - r[1] == 32.0),
            "the kit's checkbox: the theme line selects the body"
        );
    }

    /// `localwave-button` `KEY` inks its label in its look's colour for the state (U2b.4.30, the caller's table as given): the phone
    /// mode key's label is ink on the key fill, and paper (no ink glyph) on the ink fill while on.
    #[test]
    fn localwave_key_inks_its_label_in_its_looks_colour() {
        const MODE: pxui::Button = pxui::Button::DEFAULT
            .variant(variant::KEY)
            .size(Size::Fit, Size::Px(44.0))
            .gap(6.0)
            .label(TEXT_14)
            .look(&MODE_KEY_LOOKS);
        for on in [false, true] {
            let mut ui = ui(true);
            frames(&mut ui, &mut |ui| {
                ui.button("k", "Shuffle", &MODE.selected(on));
            });
            let key = node(&ui, "Shuffle");
            let glyphs = colored(&ui, INK_RGBA)
                .iter()
                .filter(|r| {
                    r[0] > key.x && r[2] < key.x + key.w && r[1] >= key.y && r[3] <= key.y + key.h
                })
                .count();
            assert_eq!(glyphs > 0, !on, "on {on}: {glyphs} ink glyphs in {key:?}");
        }
    }

    /// `segmented.body = localwave-segmented` (`SORT`): keys fit to their text 8 apart, 30 high, the chosen one bordered in a 1.5-point ink
    /// line; `localwave-button` `KEY` fits its icon and label like `TOOL`, with no look of its own.
    #[test]
    fn localwave_sort_and_key_draw_their_structures() {
        const ITEMS: [pxui::Segment; 2] =
            [pxui::Segment::new("Artist"), pxui::Segment::new("Year")];
        const KEY: pxui::Button = pxui::Button::DEFAULT
            .variant(variant::KEY)
            .size(Size::Fit, Size::Px(30.0))
            .pad(Edges::new(10.0, 0.0, 10.0, 0.0))
            .gap(6.0)
            .icon(super::super::kit::icon_drawing(
                super::super::kit::Icon::Shuffle,
            ))
            .icon_size(16.0)
            .label(CAPTION);
        let mut build = |ui: &mut Ui| {
            ui.segmented("sort", &ITEMS, Some(1), &SORT);
            ui.button("shuffle", "Shuffle all", &KEY);
        };
        let (mut app, mut kit) = (ui(true), ui(false));
        frames(&mut app, &mut build);
        frames(&mut kit, &mut build);
        let (artist, year) = (node(&app, "Artist"), node(&app, "Year"));
        assert_eq!(
            (year.x - (artist.x + artist.w), artist.h),
            (8.0, 30.0),
            "keys 8 apart, 30 high"
        );
        // the border's edges in ink along the chosen key (whole-pixel snapped), over its selected fill
        let edged = |ui: &Ui, key: pxui::Rect| {
            colored(ui, INK_RGBA)
                .iter()
                .filter(|r| {
                    r[0] == key.x
                        && r[2] == key.x + key.w
                        && (r[1] == key.y.max(0.0) || r[3] == key.y + key.h)
                })
                .count()
        };
        assert_eq!(
            edged(&app, year),
            2,
            "the chosen key's ink border, top and bottom"
        );
        assert!(
            colored(&app, SELECTED_RGBA)
                .iter()
                .any(|r| r[0] == year.x && r[2] == year.x + year.w),
            "on the selected fill"
        );
        assert_eq!(
            edged(&kit, node(&kit, "Year")),
            0,
            "the kit's strip: the theme line selects the body"
        );
        let width = app
            .text_service()
            .width("Shuffle all", CAPTION, None)
            .unwrap()
            .ceil();
        assert_eq!(
            node(&app, "Shuffle all").w,
            10.0 + 16.0 + 6.0 + width + 10.0,
            "the key fits its parts"
        );
    }

    #[test]
    fn shuffle_plate_takes_the_checked_fill_on_the_first_frame() {
        const SHUFFLE: pxui::Button = pxui::Button::sized(80.0, 44.0)
            .variant(variant::SHUFFLE)
            .centered()
            .look(&MODE_KEY_LOOKS);
        let mut ui = ui(true);
        for (on, time) in [(false, 0.1), (true, 0.2), (false, 0.3)] {
            let frame = FrameIn::new(200.0, 100.0).time(time);
            crate::testing::frame(&mut ui, &frame, &mut |ui| {
                ui.button("shuffle", "Shuffle", &SHUFFLE.selected(on));
            })
            .unwrap();
            let ink_plate = colored(&ui, INK_RGBA)
                .iter()
                .any(|rect| rect[2] - rect[0] == 80.0);
            assert_eq!(ink_plate, on);
        }
    }
}
