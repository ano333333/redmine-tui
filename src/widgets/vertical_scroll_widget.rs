use std::cmp::{max, min};

use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect, Size};
use ratatui::widgets::Widget;

use crate::stores::PreparedImage;

pub struct VerticalScrollWidgetState {
    /// 全てのWidgetを含む仮想バッファを考えた時、どのyからクライアントに転写するか
    offset_y: u16,
}

impl VerticalScrollWidgetState {
    pub fn new() -> Self {
        Self { offset_y: 0 }
    }

    /// `VerticalScrollWidget`の`render`毎に`VerticalScrollWidgetState`を更新すること
    ///
    /// # Arguments
    ///
    /// * `cursor_global_position` - 全てのWidgetの仮想バッファから見たカーソル位置
    /// * `height` - VerticalScrollWidgetの表示行数
    pub fn update(&mut self, cursor_global_position: Position, height: u16) {
        let cursor_y = cursor_global_position.y;
        if cursor_y < self.offset_y {
            self.offset_y = cursor_y;
        } else if cursor_y >= self.offset_y.saturating_add(height) {
            self.offset_y = cursor_y.saturating_sub(height).saturating_add(1);
        }
    }

    /// 内容が変わってカーソルが`previous_cursor_y`から`cursor_y`へ上がり、表示範囲の上に出るとき、
    /// カーソルの行を表示範囲の最下行に合わせる。`update`の前に呼ぶ。
    ///
    /// `update`だけではカーソルの行が表示範囲の先頭になり、短くなった内容がその上に隠れたままになるためである。
    ///
    /// # Arguments
    ///
    /// * `height` - VerticalScrollWidgetの表示行数
    pub fn follow_content_shift(&mut self, previous_cursor_y: u16, cursor_y: u16, height: u16) {
        if cursor_y < previous_cursor_y && cursor_y < self.offset_y {
            self.offset_y = cursor_y.saturating_add(1).saturating_sub(height);
        }
    }

    /// 全てのWidgetの仮想バッファから見たカーソル位置を、
    /// クライアント座標に変換する。
    ///
    /// # Arguments
    ///
    /// * `cursor_global_position` - 全てのWidgetの仮想バッファから見たカーソル位置
    /// * `area` - このWidgetを描画するクライアント領域
    pub fn calc_cursor_area_position(
        &self,
        cursor_global_position: Position,
        area: Rect,
    ) -> Position {
        Position {
            x: area.x + cursor_global_position.x,
            y: area.y + cursor_global_position.y.saturating_sub(self.offset_y),
        }
    }
}

pub struct VerticalScrollWidget<'a> {
    state: &'a VerticalScrollWidgetState,
    buffer: Buffer,
    line_count_sum: u16,
    images: Vec<ImagePlacement>,
}

/// 仮想バッファ上の画像の位置。
struct ImagePlacement {
    x: u16,
    y: u16,
    image: PreparedImage,
}

impl<'a> VerticalScrollWidget<'a> {
    pub fn new(state: &'a VerticalScrollWidgetState, size: Size) -> Self {
        let buffer = Buffer::empty(Rect::from(size));
        Self {
            state,
            buffer,
            line_count_sum: 0,
            images: Vec::new(),
        }
    }

    /// 次に`render_widget`で渡すWidgetが始まる、仮想バッファのy座標。
    pub fn next_widget_y(&self) -> u16 {
        self.line_count_sum
    }

    /// 全てのWidgetの仮想バッファから見た`(x, y)`に画像を置く。
    ///
    /// 画像は子Widgetの中では描かず、`render`で文字を転写した後にクライアントへ直接描く。
    /// 子Widgetを描く一時的なBufferに画像を描くと、Kittyの画像データを入れたセルが
    /// 画面に出ないまま捨てられることがあるためである。子Widgetは画像の行を空けておく。
    pub fn render_image(&mut self, position: Position, image: PreparedImage) {
        self.images.push(ImagePlacement {
            x: position.x,
            y: position.y,
            image,
        });
    }

    /// `VerticalScrollWidget::render`の前に、スクロール対象の子 Widget に対し上から順に呼び出す。
    ///
    /// # Arguments
    /// * `widget` - 子 Widget
    /// * `line_count` - `widget`の全てを描画するのに必要な行数
    pub fn render_widget<W: Widget>(&mut self, widget: W, line_count: u16) {
        let visible_start = self.state.offset_y;
        let visible_end = self.state.offset_y.saturating_add(self.buffer.area.height);
        let widget_start = self.line_count_sum;
        let widget_end = self.line_count_sum.saturating_add(line_count);

        if widget_end <= visible_start || widget_start >= visible_end {
            self.line_count_sum = self.line_count_sum.saturating_add(line_count);
            return;
        }

        // `widget`の先頭のうち表示範囲より上に切れる行数と、表示範囲での描き始めの行。
        let clipped_top = visible_start.saturating_sub(widget_start);
        let dst_top = widget_start.saturating_sub(visible_start);
        let visible_line_count = min(widget_end, visible_end) - max(widget_start, visible_start);
        let width = self.buffer.area.width;

        if visible_line_count == line_count {
            let area = Rect::new(0, dst_top, width, self.buffer.area.height - dst_top);
            widget.render(area, &mut self.buffer);
        } else {
            // 見える高さだけを渡すと、`Layout`で行を並べるWidgetが行を縮めてしまい、`line_count`で
            // 計算したカーソル位置とずれる。全体を描いてから、見える行だけを写す。
            let full_area = Rect::new(0, 0, width, line_count);
            let mut full_buffer = Buffer::empty(full_area);
            widget.render(full_area, &mut full_buffer);

            for y in 0..visible_line_count {
                for x in 0..width {
                    self.buffer[(x, dst_top + y)] = full_buffer[(x, clipped_top + y)].clone();
                }
            }
        }
        self.line_count_sum = self.line_count_sum.saturating_add(line_count);
    }
}

impl<'a> Widget for VerticalScrollWidget<'a> {
    /// `Widget`としての描画関数
    /// `render_widget`で受け取っていた子 Widgetでクライアントに表示されるものを`buf`に描画する
    ///
    /// # example
    ///
    /// ```rust,ignore
    /// let widget1 = Widget1::new();
    /// let widget2 = Widget2::new();
    /// let widget3 = Widget3::new();
    ///
    /// let vs_widget = VerticalScrollWidget::new(&state, Size::new(30, 60));
    /// vs_widget.render_widget(widget1);
    /// vs_widget.render_widget(widget2);
    /// vs_widget.render_widget(widget3);
    ///
    /// frame.render(vs_widget, Rect::new(0, 0, 20, 20));
    /// ```
    fn render(self, area: Rect, buf: &mut Buffer) {
        let width = min(self.buffer.area.width, buf.area.width);
        let height = min(self.buffer.area.height, buf.area.height);
        for y in 0..height {
            for x in 0..width {
                let src_x = x;
                let src_y = y;
                let dst_x = area.x + x;
                let dst_y = area.y + y;
                let Some(src_cell) = self.buffer.cell((src_x, src_y)).cloned() else {
                    continue;
                };
                if let Some(dst_cell) = buf.cell_mut((dst_x, dst_y)) {
                    *dst_cell = src_cell;
                }
            }
        }

        let client_area = Rect::new(area.x, area.y, width, height);
        for placement in &self.images {
            let y = i32::from(placement.y) - i32::from(self.state.offset_y);
            let image_height = i32::from(placement.image.size().height);
            if y >= i32::from(height) || y + image_height <= 0 {
                continue;
            }
            placement.image.render(
                client_area,
                buf,
                i16::try_from(placement.x).unwrap_or(i16::MAX),
                i16::try_from(y).unwrap_or(i16::MIN),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use ratatui::layout::{Constraint, Layout, Position, Rect, Size};
    use ratatui::widgets::Paragraph;

    use super::*;
    use crate::test_support::{
        render_snapshot, sample_png, sample_prepared_image, test_kitty_image_encoder,
    };

    #[test]
    fn calc_cursor_area_position_without_scroll() {
        let mut state = VerticalScrollWidgetState::new();
        state.update(Position { x: 3, y: 2 }, 5);

        assert_eq!(
            state.calc_cursor_area_position(Position { x: 3, y: 2 }, Rect::new(10, 20, 30, 5)),
            Position { x: 13, y: 22 }
        );
    }

    #[test]
    fn calc_cursor_area_position_after_scrolling_down() {
        let mut state = VerticalScrollWidgetState::new();
        state.update(Position { x: 2, y: 4 }, 3);

        assert_eq!(
            state.calc_cursor_area_position(Position { x: 2, y: 4 }, Rect::new(10, 20, 30, 3)),
            Position { x: 12, y: 22 }
        );
    }

    #[test]
    fn update_scrolls_back_up_when_cursor_is_above_visible_area() {
        let mut state = VerticalScrollWidgetState::new();
        state.update(Position { x: 0, y: 5 }, 3);
        state.update(Position { x: 0, y: 1 }, 3);

        assert_eq!(
            state.calc_cursor_area_position(Position { x: 0, y: 1 }, Rect::new(10, 20, 30, 3)),
            Position { x: 10, y: 20 }
        );
    }

    #[test]
    fn update_keeps_offset_when_cursor_is_visible() {
        let mut state = VerticalScrollWidgetState::new();
        state.update(Position { x: 0, y: 5 }, 3);
        state.update(Position { x: 0, y: 4 }, 3);

        assert_eq!(
            state.calc_cursor_area_position(Position { x: 0, y: 4 }, Rect::new(10, 20, 30, 3)),
            Position { x: 10, y: 21 }
        );
    }

    /// 表示4行でy=9までスクロールした状態。y=6〜9が見えている。
    fn state_scrolled_to_row_9() -> VerticalScrollWidgetState {
        let mut state = VerticalScrollWidgetState::new();
        state.update(Position { x: 0, y: 9 }, 4);
        state
    }

    #[test]
    fn follow_content_shift_puts_cursor_moved_above_visible_area_on_the_last_row() {
        let mut state = state_scrolled_to_row_9();

        state.follow_content_shift(9, 4, 4);

        assert_eq!(
            state.calc_cursor_area_position(Position { x: 0, y: 4 }, Rect::new(10, 20, 30, 4)),
            Position { x: 10, y: 23 }
        );
    }

    #[test]
    fn follow_content_shift_stops_at_the_top_when_rows_above_cursor_do_not_fill_the_area() {
        let mut state = state_scrolled_to_row_9();

        state.follow_content_shift(9, 1, 4);

        assert_eq!(
            state.calc_cursor_area_position(Position { x: 0, y: 1 }, Rect::new(10, 20, 30, 4)),
            Position { x: 10, y: 21 }
        );
    }

    #[test]
    fn follow_content_shift_keeps_offset_when_cursor_is_still_visible() {
        let mut state = state_scrolled_to_row_9();

        state.follow_content_shift(9, 7, 4);

        assert_eq!(
            state.calc_cursor_area_position(Position { x: 0, y: 7 }, Rect::new(10, 20, 30, 4)),
            Position { x: 10, y: 21 }
        );
    }

    #[test]
    fn follow_content_shift_keeps_offset_when_cursor_did_not_move_up() {
        let mut state = state_scrolled_to_row_9();

        state.follow_content_shift(4, 4, 4);
        state.update(Position { x: 0, y: 4 }, 4);

        assert_eq!(
            state.calc_cursor_area_position(Position { x: 0, y: 4 }, Rect::new(10, 20, 30, 4)),
            Position { x: 10, y: 20 }
        );
    }

    #[test]
    fn snapshot_vertical_scroll_without_offset() {
        let mut state = VerticalScrollWidgetState::new();
        state.update(Position { x: 0, y: 0 }, 4);

        let widget = build_scroll_widget(&state, 4);
        render_snapshot("vertical_scroll_without_offset", 10, 4, widget);
    }

    #[test]
    fn snapshot_vertical_scroll_clips_top() {
        let mut state = VerticalScrollWidgetState::new();
        state.update(Position { x: 0, y: 4 }, 3);

        let widget = build_scroll_widget(&state, 3);
        render_snapshot("vertical_scroll_clips_top", 10, 3, widget);
    }

    #[test]
    fn snapshot_vertical_scroll_when_cursor_moves_below_visible_area() {
        let mut state = VerticalScrollWidgetState::new();
        state.update(Position { x: 0, y: 0 }, 3);
        state.update(Position { x: 0, y: 4 }, 3);

        let widget = build_scroll_widget(&state, 3);
        render_snapshot(
            "vertical_scroll_when_cursor_moves_below_visible_area",
            10,
            3,
            widget,
        );
    }

    #[test]
    fn snapshot_vertical_scroll_when_cursor_moves_above_visible_area() {
        let mut state = VerticalScrollWidgetState::new();
        state.update(Position { x: 0, y: 4 }, 3);
        state.update(Position { x: 0, y: 1 }, 3);

        let widget = build_scroll_widget(&state, 3);
        render_snapshot(
            "vertical_scroll_when_cursor_moves_above_visible_area",
            10,
            3,
            widget,
        );
    }

    #[test]
    fn snapshot_vertical_scroll_when_cursor_moves_down_inside_visible_area() {
        let mut state = VerticalScrollWidgetState::new();
        state.update(Position { x: 0, y: 4 }, 3);
        state.update(Position { x: 0, y: 1 }, 3);

        state.update(Position { x: 0, y: 2 }, 3);

        let widget = build_scroll_widget(&state, 3);
        render_snapshot(
            "vertical_scroll_when_cursor_moves_down_inside_visible_area",
            10,
            3,
            widget,
        );
    }

    #[test]
    fn snapshot_vertical_scroll_when_cursor_moves_up_inside_visible_area() {
        let mut state = VerticalScrollWidgetState::new();
        state.update(Position { x: 0, y: 4 }, 3);

        state.update(Position { x: 0, y: 2 }, 3);

        let widget = build_scroll_widget(&state, 3);
        render_snapshot(
            "vertical_scroll_when_cursor_moves_up_inside_visible_area",
            10,
            3,
            widget,
        );
    }

    /// 3行目から2行分を空け、その位置に3x2セルの画像を置く。
    fn build_scroll_widget_with_image(
        state: &VerticalScrollWidgetState,
        height: u16,
    ) -> VerticalScrollWidget<'_> {
        let mut widget = VerticalScrollWidget::new(state, Size::new(10, height));
        widget.render_widget(Paragraph::new("first\nsecond"), 2);
        widget.render_widget(Paragraph::new(""), 2);
        widget.render_widget(Paragraph::new("fifth"), 1);
        widget.render_image(Position::new(1, 2), sample_prepared_image(30, 40));
        widget
    }

    #[test]
    fn snapshot_vertical_scroll_draws_a_visible_image() {
        let mut state = VerticalScrollWidgetState::new();
        state.update(Position { x: 0, y: 0 }, 5);

        let widget = build_scroll_widget_with_image(&state, 5);
        render_snapshot("vertical_scroll_draws_a_visible_image", 10, 5, widget);
    }

    #[test]
    fn snapshot_vertical_scroll_draws_the_bottom_of_an_image_cut_at_the_top() {
        let mut state = VerticalScrollWidgetState::new();
        state.update(Position { x: 0, y: 4 }, 2);

        let widget = build_scroll_widget_with_image(&state, 2);
        render_snapshot(
            "vertical_scroll_draws_the_bottom_of_an_image_cut_at_the_top",
            10,
            2,
            widget,
        );
    }

    #[test]
    fn snapshot_vertical_scroll_draws_the_top_of_an_image_cut_at_the_bottom() {
        let mut state = VerticalScrollWidgetState::new();
        state.update(Position { x: 0, y: 0 }, 3);

        let widget = build_scroll_widget_with_image(&state, 3);
        render_snapshot(
            "vertical_scroll_draws_the_top_of_an_image_cut_at_the_bottom",
            10,
            3,
            widget,
        );
    }

    #[test]
    fn kitty_image_cut_at_the_top_sends_its_data_in_the_first_visible_cell() {
        let image = test_kitty_image_encoder()
            .prepare(&sample_png(30, 40), u32::MAX)
            .unwrap();
        let mut state = VerticalScrollWidgetState::new();
        state.update(Position { x: 0, y: 4 }, 2);
        let mut widget = VerticalScrollWidget::new(&state, Size::new(10, 2));
        widget.render_widget(Paragraph::new(""), 5);
        widget.render_image(Position::new(1, 2), image);
        let mut buf = Buffer::empty(Rect::new(0, 0, 10, 2));

        widget.render(buf.area, &mut buf);

        // Kittyの画像データの送信列（tmux内ではpassthroughで包まれる`_G`のAPC）とplaceholderが、
        // 画面に出る左上のセルに入る。
        let symbol = buf[(1, 0)].symbol();
        assert!(symbol.contains("_G"));
        assert!(symbol.contains('\u{10EEEE}'));
    }

    #[test]
    fn snapshot_vertical_scroll_skips_an_image_above_the_visible_area() {
        let mut state = VerticalScrollWidgetState::new();
        state.update(Position { x: 0, y: 4 }, 1);

        let widget = build_scroll_widget_with_image(&state, 1);
        render_snapshot(
            "vertical_scroll_skips_an_image_above_the_visible_area",
            10,
            1,
            widget,
        );
    }

    /// 3行の項目を`Layout`で縦に並べるWidget。高さが足りないと項目が縮む。
    struct StackedRows;

    impl Widget for StackedRows {
        fn render(self, area: Rect, buf: &mut Buffer) {
            let rows = Layout::vertical([Constraint::Length(3); 3]).split(area);
            for (row, text) in rows.iter().zip(["a1\na2\na3", "b1\nb2\nb3", "c1\nc2\nc3"]) {
                Paragraph::new(text).render(*row, buf);
            }
        }
    }

    #[test]
    fn a_widget_cut_at_the_bottom_keeps_its_row_heights() {
        let state = VerticalScrollWidgetState::new();
        let mut widget = VerticalScrollWidget::new(&state, Size::new(2, 5));
        widget.render_widget(StackedRows, 9);
        let area = Rect::new(0, 0, 2, 5);
        let mut buffer = Buffer::empty(area);

        widget.render(area, &mut buffer);

        assert_eq!(buffer, Buffer::with_lines(["a1", "a2", "a3", "b1", "b2"]));
    }

    #[test]
    fn a_widget_cut_at_both_ends_keeps_its_row_heights() {
        let mut state = VerticalScrollWidgetState::new();
        state.update(Position { x: 0, y: 6 }, 5);
        let mut widget = VerticalScrollWidget::new(&state, Size::new(2, 5));
        widget.render_widget(StackedRows, 9);
        let area = Rect::new(0, 0, 2, 5);
        let mut buffer = Buffer::empty(area);

        widget.render(area, &mut buffer);

        assert_eq!(buffer, Buffer::with_lines(["a3", "b1", "b2", "b3", "c1"]));
    }

    fn build_scroll_widget(
        state: &VerticalScrollWidgetState,
        height: u16,
    ) -> VerticalScrollWidget<'_> {
        let mut widget = VerticalScrollWidget::new(state, Size::new(10, height));
        widget.render_widget(Paragraph::new("first"), 1);
        widget.render_widget(Paragraph::new("second\nthird\nfourth"), 3);
        widget.render_widget(Paragraph::new("fifth"), 1);
        widget
    }
}
