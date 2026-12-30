use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Direction, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Widget, Wrap};

use crate::components::markdown_view::{MarkdownImages, MarkdownView};
use crate::i18n::tr;
use crate::widgets::VerticalScrollWidget;
use crate::widgets::theme::{ACCENT, FOCUS_BG};

/// スクロールはセルの先頭行に合わせるため、これより長い値は途中を画面に出せないことがある。
const PLAIN_TEXT_MAX_LINES: usize = 3;

/// 描画と行数の計算で同じ折り返しを使うため、説明文の`Paragraph`はここで作る。
fn message_paragraph() -> Paragraph<'static> {
    Paragraph::new(message()).wrap(Wrap { trim: false })
}

fn message() -> String {
    tr!("property-conflict-message")
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IssuePropertyConflictFocus {
    After,
    Server,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IssuePropertyConflictButton {
    Cancel,
    Continue,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum IssuePropertyConflictValueFormat {
    PlainText,
    Markdown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IssuePropertyConflictRow {
    property_name: String,
    before: String,
    after: String,
    server: String,
    focused_choice: IssuePropertyConflictFocus,
    value_format: IssuePropertyConflictValueFormat,
}

impl IssuePropertyConflictRow {
    /// プレーンテキストとして描画する競合行を作成する。
    pub fn new(
        property_name: impl Into<String>,
        before: impl Into<String>,
        after: impl Into<String>,
        server: impl Into<String>,
        focused_choice: IssuePropertyConflictFocus,
    ) -> Self {
        Self::new_with_format(
            property_name,
            before,
            after,
            server,
            focused_choice,
            IssuePropertyConflictValueFormat::PlainText,
        )
    }

    /// Markdownとして描画する競合行を作成する。
    pub fn new_markdown(
        property_name: impl Into<String>,
        before: impl Into<String>,
        after: impl Into<String>,
        server: impl Into<String>,
        focused_choice: IssuePropertyConflictFocus,
    ) -> Self {
        Self::new_with_format(
            property_name,
            before,
            after,
            server,
            focused_choice,
            IssuePropertyConflictValueFormat::Markdown,
        )
    }

    fn new_with_format(
        property_name: impl Into<String>,
        before: impl Into<String>,
        after: impl Into<String>,
        server: impl Into<String>,
        focused_choice: IssuePropertyConflictFocus,
        value_format: IssuePropertyConflictValueFormat,
    ) -> Self {
        Self {
            property_name: property_name.into(),
            before: before.into(),
            after: after.into(),
            server: server.into(),
            focused_choice,
            value_format,
        }
    }

    /// 現在フォーカス表示されている採用元を返す。
    pub fn focused_choice(&self) -> IssuePropertyConflictFocus {
        self.focused_choice
    }

    /// フォーカス表示する採用元を差し替えた行を返す。
    pub fn with_focused_choice(mut self, focused_choice: IssuePropertyConflictFocus) -> Self {
        self.focused_choice = focused_choice;
        self
    }
}

/// 競合の表を、タイトル付きの枠で囲んで描くWidget。
pub struct IssuePropertyConflictPopupWidget<'a> {
    content: VerticalScrollWidget<'a>,
}

impl<'a> IssuePropertyConflictPopupWidget<'a> {
    pub fn new(content: VerticalScrollWidget<'a>) -> Self {
        Self { content }
    }

    pub fn content_area(area: Rect) -> Rect {
        Block::default().borders(Borders::ALL).inner(area)
    }
}

impl Widget for IssuePropertyConflictPopupWidget<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.width < 3 || area.height < 3 {
            return;
        }
        Clear.render(area, buf);
        let block = Block::default()
            .borders(Borders::ALL)
            .title(format!(" {} ", tr!("property-conflict-title")))
            .title_style(Style::default().fg(ACCENT).add_modifier(Modifier::BOLD));
        let content_area = block.inner(area);
        block.render(area, buf);
        self.content.render(content_area, buf);
    }
}

/// Markdownの行の値を、選んだ側の配色で描いたもの。
pub struct IssuePropertyConflictWidgetState {
    /// 行ごとの、編集前・編集後・サーバーの値。プレーンテキストの行は持たない。
    markdown_cells: Vec<Option<[MarkdownView; 3]>>,
}

impl IssuePropertyConflictWidgetState {
    pub fn new() -> Self {
        Self {
            markdown_cells: Vec::new(),
        }
    }

    /// `IssuePropertyConflictWidget`を描く幅`width`に合わせて、`rows`のMarkdownの値を描き直す。
    pub fn update(&mut self, width: u16, rows: &[IssuePropertyConflictRow]) {
        self.markdown_cells.resize_with(rows.len(), || None);
        let cols = column_areas(Rect::new(0, 0, width, 1));
        for (row, cells) in rows.iter().zip(&mut self.markdown_cells) {
            if row.value_format != IssuePropertyConflictValueFormat::Markdown {
                *cells = None;
                continue;
            }
            let views = cells.get_or_insert_with(|| {
                [
                    MarkdownView::expanded(false),
                    MarkdownView::expanded(false),
                    MarkdownView::expanded(false),
                ]
            });
            let values = [
                (&row.before, false),
                (
                    &row.after,
                    row.focused_choice == IssuePropertyConflictFocus::After,
                ),
                (
                    &row.server,
                    row.focused_choice == IssuePropertyConflictFocus::Server,
                ),
            ];
            for ((view, (text, focused)), col) in views.iter_mut().zip(values).zip(&cols[1..]) {
                view.set_style(focus_style(focused));
                view.update(col.width, text, &MarkdownImages::none());
            }
        }
    }

    fn views(&self, row_index: usize) -> Option<&[MarkdownView; 3]> {
        self.markdown_cells.get(row_index)?.as_ref()
    }
}

/// `state`は、同じ`rows`と描く幅で`update`しておく。
pub struct IssuePropertyConflictWidget<'a> {
    rows: &'a [IssuePropertyConflictRow],
    state: &'a IssuePropertyConflictWidgetState,
    focused_button: Option<IssuePropertyConflictButton>,
}

impl<'a> IssuePropertyConflictWidget<'a> {
    /// 競合行一覧からWidgetを作成する。
    pub fn new(
        rows: &'a [IssuePropertyConflictRow],
        state: &'a IssuePropertyConflictWidgetState,
    ) -> Self {
        Self {
            rows,
            state,
            focused_button: None,
        }
    }

    fn row_line_counts(&self, width: u16) -> impl Iterator<Item = usize> + '_ {
        self.rows
            .iter()
            .enumerate()
            .map(move |(index, row)| row_line_count(row, self.state.views(index), width))
    }

    /// フォーカス表示するボタンを指定したWidgetを返す。
    pub fn with_focused_button(
        mut self,
        focused_button: Option<IssuePropertyConflictButton>,
    ) -> Self {
        self.focused_button = focused_button;
        self
    }

    /// 指定幅で全体を描画するために必要な行数を返す。
    pub fn line_count(&self, width: u16) -> usize {
        if width == 0 {
            return 0;
        }

        let message_line_count = message_paragraph().line_count(width);
        let row_line_count = self.row_line_counts(width).sum::<usize>();

        message_line_count
            .saturating_add(1)
            .saturating_add(1)
            .saturating_add(row_line_count)
            .saturating_add(1)
            .saturating_add(3)
    }

    /// 指定セルの仮想バッファ上のカーソル位置を返す。
    pub fn cursor_position_for_cell(
        &self,
        row_index: usize,
        column: IssuePropertyConflictFocus,
        width: u16,
    ) -> Position {
        let row_y = self.row_y(row_index, width);
        Position {
            x: choice_column_x(column, width),
            y: row_y,
        }
    }

    /// 指定ボタンの仮想バッファ上のカーソル位置を返す。
    pub fn cursor_position_for_button(
        &self,
        button: IssuePropertyConflictButton,
        width: u16,
    ) -> Position {
        Position {
            x: button_x(button, width),
            y: self.line_count(width).saturating_sub(2) as u16,
        }
    }

    fn row_y(&self, row_index: usize, width: u16) -> u16 {
        if width == 0 {
            return 0;
        }

        let rows_before = self.row_line_counts(width).take(row_index).sum::<usize>();
        message_paragraph()
            .line_count(width)
            .saturating_add(1)
            .saturating_add(1)
            .saturating_add(rows_before) as u16
    }
}

impl Widget for IssuePropertyConflictWidget<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.width == 0 || area.height == 0 {
            return;
        }

        let message_line_count = message_paragraph().line_count(area.width) as u16;
        let mut row_constraints = Vec::with_capacity(self.rows.len() + 5);
        row_constraints.push(Constraint::Length(message_line_count));
        row_constraints.push(Constraint::Length(1));
        row_constraints.push(Constraint::Length(1));
        row_constraints.extend(
            self.row_line_counts(area.width)
                .map(|line_count| Constraint::Length(line_count as u16)),
        );
        row_constraints.push(Constraint::Length(1));
        row_constraints.push(Constraint::Length(3));
        let row_areas = Layout::default()
            .direction(Direction::Vertical)
            .constraints(row_constraints)
            .split(area);

        message_paragraph().render(row_areas[0], buf);

        render_header(row_areas[2], buf);

        for ((index, row), area) in self.rows.iter().enumerate().zip(row_areas.iter().skip(3)) {
            render_row(row, self.state.views(index), *area, buf);
        }

        if let Some(button_area) = row_areas.last() {
            render_buttons(*button_area, buf, self.focused_button);
        }
    }
}

fn render_header(area: Rect, buf: &mut Buffer) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let cols = column_areas(area);
    render_header_cell(tr!("property-conflict-name"), cols[0], buf);
    render_header_cell(tr!("property-conflict-before"), cols[1], buf);
    render_header_cell(tr!("property-conflict-after"), cols[2], buf);
    render_header_cell(tr!("property-conflict-server"), cols[3], buf);
}

fn render_header_cell(text: String, area: Rect, buf: &mut Buffer) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let area = Rect {
        width: area.width.saturating_sub(1),
        ..area
    };
    if area.width == 0 {
        return;
    }

    Paragraph::new(Line::styled(
        text,
        Style::default().add_modifier(Modifier::BOLD),
    ))
    .wrap(Wrap { trim: false })
    .render(area, buf);
}

fn render_row(
    row: &IssuePropertyConflictRow,
    views: Option<&[MarkdownView; 3]>,
    area: Rect,
    buf: &mut Buffer,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let cols = column_areas(area);
    let values = [
        (&row.before, false),
        (
            &row.after,
            row.focused_choice == IssuePropertyConflictFocus::After,
        ),
        (
            &row.server,
            row.focused_choice == IssuePropertyConflictFocus::Server,
        ),
    ];

    render_cell(&row.property_name, None, cols[0], buf, false);
    for (index, ((text, focused), col)) in values.into_iter().zip(&cols[1..]).enumerate() {
        render_cell(text, views.map(|views| &views[index]), *col, buf, focused);
    }
}

fn column_areas(area: Rect) -> [Rect; 4] {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(25),
            Constraint::Length(1),
            Constraint::Percentage(25),
            Constraint::Length(1),
            Constraint::Percentage(25),
            Constraint::Length(1),
            Constraint::Percentage(25),
        ])
        .split(area);
    [cols[0], cols[2], cols[4], cols[6]]
}

/// `view`があればそのMarkdownを、なければ`text`をプレーンテキストとして描く。
fn render_cell(
    text: &str,
    view: Option<&MarkdownView>,
    area: Rect,
    buf: &mut Buffer,
    focused: bool,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let style = focus_style(focused);
    for y in area.y..area.y.saturating_add(area.height) {
        let blank = " ".repeat(area.width as usize);
        buf.set_line(area.x, y, &Line::styled(blank, style), area.width);
    }

    match view {
        None => {
            plain_text_paragraph(text, area.width)
                .style(style)
                .render(area, buf);
        }
        Some(view) => {
            view.copy_to(area, buf);
            if focused {
                // 見出しやコードは独自の背景色を持つので、選んだ側は描いたあとに選択色へ戻す。
                buf.set_style(area, Style::default().bg(FOCUS_BG));
            }
        }
    }
}

fn render_buttons(
    area: Rect,
    buf: &mut Buffer,
    focused_button: Option<IssuePropertyConflictButton>,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Fill(1),
            Constraint::Length(14),
            Constraint::Length(1),
            Constraint::Length(10),
        ])
        .split(area);

    render_button(
        tr!("button-cancel"),
        cols[1],
        buf,
        focused_button == Some(IssuePropertyConflictButton::Cancel),
    );
    render_button(
        tr!("button-continue"),
        cols[3],
        buf,
        focused_button == Some(IssuePropertyConflictButton::Continue),
    );
}

fn render_button(text: String, area: Rect, buf: &mut Buffer, focused: bool) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    Paragraph::new(Line::from(text))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(button_border_style(focused)),
        )
        .render(area, buf);
}

fn row_line_count(
    row: &IssuePropertyConflictRow,
    views: Option<&[MarkdownView; 3]>,
    width: u16,
) -> usize {
    let cols = column_areas(Rect::new(0, 0, width, 1));
    let name = plain_text_line_count(&row.property_name, cols[0].width);
    let values = match views {
        Some(views) => views
            .iter()
            .map(|view| usize::from(view.line_count()))
            .max(),
        None => [&row.before, &row.after, &row.server]
            .into_iter()
            .zip(&cols[1..])
            .map(|(text, col)| plain_text_line_count(text, col.width))
            .max(),
    };
    name.max(values.unwrap_or(1))
}

fn plain_text_line_count(text: &str, width: u16) -> usize {
    if width == 0 {
        return 0;
    }
    plain_text_paragraph(text, width).line_count(width)
}

/// `width`で折り返して`PLAIN_TEXT_MAX_LINES`行を超える文字列は、末尾を`…`にして行数内に収める。
fn plain_text_paragraph(text: &str, width: u16) -> Paragraph<'_> {
    let paragraph = Paragraph::new(text).wrap(Wrap { trim: false });
    if paragraph.line_count(width) <= PLAIN_TEXT_MAX_LINES {
        return paragraph;
    }
    // 単語単位で折り返すため、収まる長さは文字幅の合計からは決まらない。収まるまで1文字ずつ削る。
    let line = Line::raw(text);
    let mut kept: Vec<&str> = line
        .styled_graphemes(Style::default())
        .map(|grapheme| grapheme.symbol)
        .take(PLAIN_TEXT_MAX_LINES * usize::from(width))
        .collect();
    loop {
        let truncated =
            Paragraph::new(format!("{}…", kept.concat().trim_end())).wrap(Wrap { trim: false });
        if truncated.line_count(width) <= PLAIN_TEXT_MAX_LINES || kept.pop().is_none() {
            return truncated;
        }
    }
}

fn focus_style(focused: bool) -> Style {
    if focused {
        Style::default().bg(FOCUS_BG)
    } else {
        Style::default()
    }
}

fn button_border_style(focused: bool) -> Style {
    if focused {
        Style::default().fg(Color::LightGreen)
    } else {
        Style::default()
    }
}

fn choice_column_x(column: IssuePropertyConflictFocus, width: u16) -> u16 {
    let cols = column_areas(Rect::new(0, 0, width, 1));
    match column {
        IssuePropertyConflictFocus::After => cols[2].x,
        IssuePropertyConflictFocus::Server => cols[3].x,
    }
}

fn button_x(button: IssuePropertyConflictButton, width: u16) -> u16 {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Fill(1),
            Constraint::Length(14),
            Constraint::Length(1),
            Constraint::Length(10),
        ])
        .split(Rect::new(0, 0, width, 3));

    match button {
        IssuePropertyConflictButton::Cancel => cols[1].x.saturating_add(1),
        IssuePropertyConflictButton::Continue => cols[3].x.saturating_add(1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{find_text, render_snapshot};

    fn state(width: u16, rows: &[IssuePropertyConflictRow]) -> IssuePropertyConflictWidgetState {
        let mut state = IssuePropertyConflictWidgetState::new();
        state.update(width, rows);
        state
    }

    #[test]
    fn snapshot_issue_property_conflict_widget_renders_full_area_with_message_rows_and_buttons() {
        let rows = vec![
            IssuePropertyConflictRow::new(
                "ステータス",
                "New",
                "In Progress after local editing",
                "Closed by server side update",
                IssuePropertyConflictFocus::After,
            ),
            IssuePropertyConflictRow::new(
                "期日",
                "2026-02-01",
                "2026-02-15",
                "2026-02-20",
                IssuePropertyConflictFocus::Server,
            ),
        ];

        render_snapshot(
            "issue_property_conflict_widget_full_area_with_message_rows_and_buttons",
            120,
            28,
            IssuePropertyConflictWidget::new(&rows, &state(120, &rows)),
        );
    }

    #[test]
    fn line_count_includes_message_header_rows_and_buttons() {
        let rows = vec![
            IssuePropertyConflictRow::new(
                "ステータス",
                "New",
                "In Progress",
                "Closed",
                IssuePropertyConflictFocus::After,
            ),
            IssuePropertyConflictRow::new(
                "期日",
                "2026-02-01",
                "2026-02-15",
                "2026-02-20",
                IssuePropertyConflictFocus::Server,
            ),
        ];
        let state = state(80, &rows);
        let widget = IssuePropertyConflictWidget::new(&rows, &state);

        assert_eq!(widget.line_count(80), 9);
    }

    #[test]
    fn snapshot_issue_property_conflict_widget_renders_description_row_as_markdown() {
        let rows = vec![IssuePropertyConflictRow::new_markdown(
            "説明",
            "# Before\n\n- old item",
            "# After\n\n- local item",
            "# Server\n\n- remote item",
            IssuePropertyConflictFocus::Server,
        )];

        render_snapshot(
            "issue_property_conflict_widget_description_markdown_row",
            120,
            28,
            IssuePropertyConflictWidget::new(&rows, &state(120, &rows)),
        );
    }

    /// 123桁で編集後の列は30桁になる。見出しとインラインコードの行を30桁ちょうどにして、選んだ列を文字で埋める。
    const FULL_WIDTH_HEADING_AND_CODE: &str = concat!(
        "# HHHHHHHHHHHHHHHHHHHHHHHHHHHH\n",
        "\n",
        "`CCCCCCCCCCCCCCCCCCCCCCCCCCCCCC`",
    );

    #[test]
    fn snapshot_selected_cell_keeps_selection_background_under_full_width_heading_and_code() {
        let rows = vec![IssuePropertyConflictRow::new_markdown(
            "説明",
            FULL_WIDTH_HEADING_AND_CODE,
            FULL_WIDTH_HEADING_AND_CODE,
            FULL_WIDTH_HEADING_AND_CODE,
            IssuePropertyConflictFocus::After,
        )];

        render_snapshot(
            "issue_property_conflict_widget_full_width_heading_and_code",
            123,
            28,
            IssuePropertyConflictWidget::new(&rows, &state(123, &rows)),
        );
    }

    #[test]
    fn render_breaks_line_at_single_newline_in_markdown_cell() {
        let rows = vec![IssuePropertyConflictRow::new_markdown(
            "説明",
            "first line\nsecond line",
            "after",
            "server",
            IssuePropertyConflictFocus::Server,
        )];
        let area = Rect::new(0, 0, 120, 28);
        let mut buffer = Buffer::empty(area);

        IssuePropertyConflictWidget::new(&rows, &state(120, &rows)).render(area, &mut buffer);

        let (x, y) = find_text(&buffer, "first line").expect("first line should be rendered");
        assert_eq!(find_text(&buffer, "second line"), Some((x, y + 1)));
    }

    /// 列幅より長く、折り返すと複数行になる値。末尾の`TAIL`が描かれていれば、折り返した行も切れていない。
    const LONG_VALUE: &str =
        "word word word word word word word word word word word word word word TAIL";

    #[test]
    fn long_markdown_cell_is_rendered_to_its_last_wrapped_line() {
        let rows = vec![IssuePropertyConflictRow::new_markdown(
            "説明",
            "before",
            "after",
            LONG_VALUE,
            IssuePropertyConflictFocus::Server,
        )];
        let area = Rect::new(0, 0, 80, 28);
        let mut buffer = Buffer::empty(area);

        IssuePropertyConflictWidget::new(&rows, &state(80, &rows)).render(area, &mut buffer);

        assert!(find_text(&buffer, "TAIL").is_some());
    }

    /// 80桁で値の列幅は19桁になる。
    fn render_plain_server_value(value: &str) -> Buffer {
        let rows = vec![IssuePropertyConflictRow::new(
            "name",
            "before",
            "after",
            value,
            IssuePropertyConflictFocus::Server,
        )];
        let area = Rect::new(0, 0, 80, 28);
        let mut buffer = Buffer::empty(area);
        IssuePropertyConflictWidget::new(&rows, &state(80, &rows)).render(area, &mut buffer);
        buffer
    }

    #[test]
    fn plain_text_cell_of_three_lines_is_not_truncated() {
        let buffer = render_plain_server_value("customer portal renewal, second phase, TAIL");

        assert!(find_text(&buffer, "TAIL").is_some());
        assert!(find_text(&buffer, "…").is_none());
    }

    #[test]
    fn plain_text_cell_longer_than_three_lines_ends_with_an_ellipsis_in_the_third_line() {
        let buffer = render_plain_server_value(LONG_VALUE);

        let (_, first_y) = find_text(&buffer, "word").expect("value should be rendered");
        let (_, ellipsis_y) = find_text(&buffer, "…").expect("value should be truncated");
        assert_eq!(ellipsis_y, first_y + 2);
        assert!(find_text(&buffer, "TAIL").is_none());
    }

    #[test]
    fn full_width_plain_text_cell_is_truncated_within_three_lines() {
        let buffer = render_plain_server_value(&"東".repeat(97));

        let (_, first_y) = find_text(&buffer, "東").expect("value should be rendered");
        let (_, ellipsis_y) = find_text(&buffer, "…").expect("value should be truncated");
        assert_eq!(ellipsis_y, first_y + 2);
    }

    #[test]
    fn truncation_does_not_split_a_combining_character() {
        // 「é」は2文字なので、切る位置が偶数でも奇数でも、どちらかは「é」の途中に当たる。
        for prefix in ["", "a"] {
            let buffer = render_plain_server_value(&format!("{prefix}{}", "e\u{301}".repeat(100)));

            let ellipsis = buffer
                .content
                .iter()
                .position(|cell| cell.symbol() == "…")
                .expect("value should be truncated");
            assert_eq!(buffer.content[ellipsis - 1].symbol(), "e\u{301}");
        }
    }

    #[test]
    fn message_narrower_than_the_width_is_rendered_to_its_last_wrapped_line() {
        let rows = vec![IssuePropertyConflictRow::new(
            "題名",
            "before",
            "after",
            "server",
            IssuePropertyConflictFocus::Server,
        )];
        let area = Rect::new(0, 0, 30, 28);
        let mut buffer = Buffer::empty(area);

        IssuePropertyConflictWidget::new(&rows, &state(30, &rows)).render(area, &mut buffer);

        // 英語の説明文の末尾の語。
        assert!(find_text(&buffer, "keep.").is_some());
    }
}
