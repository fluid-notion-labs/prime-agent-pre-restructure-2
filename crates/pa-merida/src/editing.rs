//! Draft editing model for the composer: cursor, selection, and the
//! bash/zsh/VSCode-style motions and kills. Kills return the killed text —
//! the kill ring is the system clipboard, owned by the caller (every kill
//! replaces the clipboard's contents; `ctrl+y` yanks by pasting from it).

/// One rendered slice of a line: styled text, or an empty caret marker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub kind: SpanKind,
}

/// Why a span looks the way it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpanKind {
    /// Ordinary text.
    Plain,
    /// Inside the active selection.
    Selected,
    /// The block caret itself (the one character at the cursor, or empty
    /// when the cursor sits past the end of the line).
    Caret,
}

/// The composer draft with cursor and selection state. All offsets are
/// char offsets into `text`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Draft {
    text: String,
    cursor: usize,
    /// Selection anchor; `None` when nothing is selected. The selection
    /// head is always the cursor.
    anchor: Option<usize>,
}

impl Draft {
    /// A draft pre-filled with `text`, cursor at the end.
    pub fn new(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            cursor: text.chars().count(),
            anchor: None,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// The active selection as an ordered `(start, end)` char range.
    pub fn selection(&self) -> Option<(usize, usize)> {
        let anchor = self.anchor?;
        Some((anchor.min(self.cursor), anchor.max(self.cursor)))
    }

    /// The selected text, if any.
    pub fn selected_text(&self) -> Option<String> {
        let (start, end) = self.selection()?;
        Some(self.text.chars().skip(start).take(end - start).collect())
    }

    /// Cursor position as `(line, column)` in char units.
    pub fn cursor_line_col(&self) -> (usize, usize) {
        let before = self.text.chars().take(self.cursor).collect::<String>();
        let line = before.matches('\n').count();
        let col = before
            .rsplit('\n')
            .next()
            .map(str::chars)
            .map(Iterator::count)
            .unwrap_or(0);
        (line, col)
    }

    /// Replace the whole draft.
    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.anchor = None;
    }

    /// Insert `text` at the cursor, replacing any active selection.
    pub fn insert(&mut self, text: &str) {
        self.cut();
        let count = text.chars().count();
        let byte_at = char_byte(&self.text, self.cursor);
        self.text.insert_str(byte_at, text);
        self.cursor += count;
    }

    /// Backspace: kill the selection or the character before the cursor.
    /// Returns the killed text.
    pub fn backspace(&mut self) -> Option<String> {
        if let Some(killed) = self.cut() {
            return Some(killed);
        }
        if self.cursor == 0 {
            return None;
        }
        self.cursor -= 1;
        let byte_at = char_byte(&self.text, self.cursor);
        Some(self.text.remove(byte_at).to_string())
    }

    /// Forward delete: kill the selection or the character at the cursor.
    /// Returns the killed text.
    pub fn forward_delete(&mut self) -> Option<String> {
        if let Some(killed) = self.cut() {
            return Some(killed);
        }
        let byte_at = char_byte(&self.text, self.cursor);
        let ch = self.text[byte_at..].chars().next()?;
        self.text.remove(byte_at);
        Some(ch.to_string())
    }

    /// Cut: kill the selection (nothing when there is none). Returns the
    /// killed text for the clipboard.
    pub fn cut(&mut self) -> Option<String> {
        let selected = self.selected_text()?;
        self.delete_selection();
        Some(selected)
    }

    /// Kill from the start of the line to the cursor (bash `ctrl+u`); with
    /// a selection, kills the selection.
    pub fn kill_to_line_start(&mut self) -> Option<String> {
        if let Some(killed) = self.cut() {
            return Some(killed);
        }
        self.kill_range(self.line_start_char(), self.cursor)
    }

    /// Kill from the cursor to the end of the line (bash `ctrl+k`); with a
    /// selection, kills the selection.
    pub fn kill_to_line_end(&mut self) -> Option<String> {
        if let Some(killed) = self.cut() {
            return Some(killed);
        }
        self.kill_range(self.cursor, self.line_end_char())
    }

    /// Kill the previous word (`ctrl+w` / `alt+backspace`); with a
    /// selection, kills the selection.
    pub fn kill_prev_word(&mut self) -> Option<String> {
        if let Some(killed) = self.cut() {
            return Some(killed);
        }
        self.kill_range(self.prev_word_start(), self.cursor)
    }

    /// Kill the next word (`alt+d` / `ctrl+delete`); with a selection,
    /// kills the selection.
    pub fn kill_next_word(&mut self) -> Option<String> {
        if let Some(killed) = self.cut() {
            return Some(killed);
        }
        self.kill_range(self.cursor, self.next_word_end())
    }

    /// Kill the whole draft (`ctrl+c` with no selection, bash parity).
    pub fn kill_all(&mut self) -> Option<String> {
        if let Some(killed) = self.cut() {
            return Some(killed);
        }
        let killed = (!self.text.is_empty()).then(|| std::mem::take(&mut self.text));
        self.clear();
        killed
    }

    // ---- motions ----

    pub fn move_left(&mut self, extend: bool) {
        self.begin_move(extend);
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub fn move_right(&mut self, extend: bool) {
        self.begin_move(extend);
        self.cursor = (self.cursor + 1).min(self.text.chars().count());
    }

    /// Start of the line the cursor is on.
    pub fn move_line_start(&mut self, extend: bool) {
        self.begin_move(extend);
        self.cursor = self.line_start_char();
    }

    /// End of the line the cursor is on.
    pub fn move_line_end(&mut self, extend: bool) {
        self.begin_move(extend);
        self.cursor = self.line_end_char();
    }

    /// Start of the previous word: back over non-word characters, then over
    /// the word itself (bash `alt+b` / editor `ctrl+left`).
    pub fn move_prev_word(&mut self, extend: bool) {
        self.begin_move(extend);
        self.cursor = self.prev_word_start();
    }

    /// End of the next word: forward over non-word characters, then over
    /// the word itself (bash `alt+f` / editor `ctrl+right`).
    pub fn move_next_word(&mut self, extend: bool) {
        self.begin_move(extend);
        self.cursor = self.next_word_end();
    }

    /// Up one line, same column (clamped to that line's length).
    pub fn move_up(&mut self, extend: bool) {
        self.begin_move(extend);
        self.move_vertically(-1);
    }

    /// Down one line, same column (clamped to that line's length).
    pub fn move_down(&mut self, extend: bool) {
        self.begin_move(extend);
        self.move_vertically(1);
    }

    // ---- rendering support ----

    /// The draft as one string per line.
    pub fn lines(&self) -> impl Iterator<Item = &str> {
        self.text.split('\n')
    }

    /// The selection as `(start, end)` char offsets into `self.text`.
    pub fn selection_range(&self) -> (usize, usize) {
        self.selection().unwrap_or((0, 0))
    }

    // ---- internals ----

    fn prev_word_start(&self) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let mut at = self.cursor;
        while at > 0 && chars[at - 1].is_whitespace() {
            at -= 1;
        }
        while at > 0 && !chars[at - 1].is_whitespace() {
            at -= 1;
        }
        at
    }

    fn next_word_end(&self) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let len = chars.len();
        let mut at = self.cursor;
        while at < len && chars[at].is_whitespace() {
            at += 1;
        }
        while at < len && !chars[at].is_whitespace() {
            at += 1;
        }
        at
    }

    fn move_vertically(&mut self, delta: isize) {
        let (line, col) = self.cursor_line_col();
        let target = line as isize + delta;
        let lines: Vec<&str> = self.text.split('\n').collect();
        let Some(target_line) = lines.get(target.max(0) as usize) else {
            self.cursor = self.text.chars().count();
            return;
        };
        let col = col.min(target_line.chars().count());
        self.cursor = lines[..target.max(0) as usize]
            .iter()
            .map(|l| l.chars().count() + 1)
            .sum::<usize>()
            + col;
    }

    fn begin_move(&mut self, extend: bool) {
        if extend {
            self.anchor.get_or_insert(self.cursor);
        } else {
            self.anchor = None;
        }
    }

    fn delete_selection(&mut self) {
        let Some((start, end)) = self.selection() else {
            return;
        };
        let byte_start = char_byte(&self.text, start);
        let byte_end = char_byte(&self.text, end);
        self.text.replace_range(byte_start..byte_end, "");
        self.cursor = start;
        self.anchor = None;
    }

    fn kill_range(&mut self, start: usize, end: usize) -> Option<String> {
        self.cursor = start.min(end);
        self.anchor = None;
        if start >= end {
            return None;
        }
        let byte_start = char_byte(&self.text, start);
        let byte_end = char_byte(&self.text, end);
        let killed = self.text[byte_start..byte_end].to_owned();
        self.text.replace_range(byte_start..byte_end, "");
        Some(killed)
    }

    fn line_start_char(&self) -> usize {
        let before = self.text.chars().take(self.cursor).collect::<String>();
        before
            .rfind('\n')
            .map_or(0, |byte| before[..byte].chars().count() + 1)
    }

    fn line_end_char(&self) -> usize {
        self.text
            .chars()
            .skip(self.cursor)
            .take_while(|&ch| ch != '\n')
            .count()
            + self.cursor
    }
}

/// Byte offset of char offset `index` in `text`.
fn char_byte(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map_or(text.len(), |(byte, _)| byte)
}

/// Split one line into render spans: selection highlight and the block
/// caret as styled slices. `sel_start`/`sel_end` are char offsets into the
/// line; `caret` is the caret column, when the cursor is on this line. An
/// end-of-line caret arrives as an empty [`SpanKind::Caret`] span.
pub fn line_spans(line: &str, sel_start: usize, sel_end: usize, caret: Option<usize>) -> Vec<Span> {
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut spans = Vec::new();
    let mut at = 0;
    while at < len {
        if caret == Some(at) {
            spans.push(Span {
                text: chars[at].to_string(),
                kind: SpanKind::Caret,
            });
            at += 1;
            continue;
        }
        let is_sel = at >= sel_start && at < sel_end;
        let run_end = (at + 1..=len)
            .find(|&end| {
                let sel = end >= sel_start && end < sel_end;
                sel != is_sel || caret == Some(end)
            })
            .unwrap_or(len);
        spans.push(Span {
            text: chars[at..run_end].iter().collect(),
            kind: if is_sel {
                SpanKind::Selected
            } else {
                SpanKind::Plain
            },
        });
        at = run_end;
    }
    if caret == Some(len) {
        spans.push(Span {
            text: String::new(),
            kind: SpanKind::Caret,
        });
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(text: &str, cursor: usize) -> Draft {
        let mut d = Draft::new(text);
        d.cursor = cursor;
        d
    }

    #[test]
    fn insert_at_cursor_and_around_selection() {
        let mut d = Draft::new("ac");
        d.cursor = 1;
        d.insert("b");
        assert_eq!(d.text(), "abc");
        assert_eq!(d.cursor, 2);

        let mut d = Draft::new("hello");
        d.anchor = Some(0);
        d.cursor = 5;
        d.insert("x");
        assert_eq!(d.text(), "x");
        assert_eq!(d.cursor, 1);
    }

    #[test]
    fn backspace_and_forward_delete_return_killed_chars() {
        let mut d = draft("ab", 2);
        assert_eq!(d.backspace().as_deref(), Some("b"));
        assert_eq!(d.text(), "a");

        let mut d = draft("ab", 0);
        assert_eq!(d.forward_delete().as_deref(), Some("a"));
        assert_eq!(d.text(), "b");

        let mut d = draft("a", 1);
        assert!(d.forward_delete().is_none());
    }

    #[test]
    fn line_motions() {
        let mut d = draft("one\ntwo", 7);
        d.move_line_start(false);
        assert_eq!(d.cursor, 4);
        d.move_line_end(false);
        assert_eq!(d.cursor, 7);

        let mut d = draft("one\ntwo", 2);
        d.move_line_start(false);
        assert_eq!(d.cursor, 0);
        d.move_left(false);
        assert_eq!(d.cursor, 0);
    }

    #[test]
    fn word_motions_skip_whitespace_and_move_over_words() {
        // "foo  bar baz": foo 0-2, bar 5-7, baz 9-11.
        let mut d = draft("foo  bar baz", 12);
        d.move_prev_word(false);
        assert_eq!(d.cursor, 9);
        d.move_prev_word(false);
        assert_eq!(d.cursor, 5);
        d.move_prev_word(false);
        assert_eq!(d.cursor, 0);
        d.move_prev_word(false);
        assert_eq!(d.cursor, 0);

        let mut d = draft("foo  bar baz", 0);
        d.move_next_word(false);
        assert_eq!(d.cursor, 3);
        d.move_next_word(false);
        assert_eq!(d.cursor, 8);
        d.move_next_word(false);
        assert_eq!(d.cursor, 12);
        d.move_next_word(false);
        assert_eq!(d.cursor, 12);
    }

    #[test]
    fn up_down_preserve_column_and_clamp() {
        let mut d = draft("ab\nwxyz\ncd", 8);
        d.move_up(false);
        assert_eq!(d.cursor, 3);
        d.move_up(false);
        assert_eq!(d.cursor, 0);
        d.move_down(false);
        assert_eq!(d.cursor, 3);

        let mut d = draft("ab\nw", 2);
        d.move_down(false);
        assert_eq!(d.cursor, 4);
    }

    #[test]
    fn shift_motions_build_selections() {
        let mut d = draft("hello", 0);
        d.move_right(true);
        d.move_right(true);
        d.move_right(true);
        assert_eq!(d.selected_text().as_deref(), Some("hel"));

        d.move_left(false);
        assert_eq!(d.selection(), None);

        let mut d = draft("one\ntwo", 0);
        d.move_line_end(true);
        assert_eq!(d.selected_text().as_deref(), Some("one"));

        let mut d = draft("a bc", 0);
        d.move_next_word(true);
        assert_eq!(d.selected_text().as_deref(), Some("a"));
    }

    #[test]
    fn kills_go_to_the_clipboard_caller_and_update_the_draft() {
        let mut d = draft("hello world", 11);
        assert_eq!(d.kill_to_line_start().as_deref(), Some("hello world"));
        assert_eq!(d.text(), "");

        let mut d = draft("hello world", 0);
        assert_eq!(d.kill_to_line_end().as_deref(), Some("hello world"));
        assert_eq!(d.text(), "");

        let mut d = draft("one\ntwo", 3);
        assert_eq!(
            d.kill_to_line_end(),
            None,
            "ctrl+k at end of line kills nothing"
        );
        assert_eq!(d.text(), "one\ntwo");

        let mut d = draft("one\ntwo", 4);
        assert_eq!(
            d.kill_to_line_start(),
            None,
            "ctrl+u at line start kills nothing"
        );
        assert_eq!(d.text(), "one\ntwo");

        let mut d = draft("hello world", 11);
        assert_eq!(d.kill_prev_word().as_deref(), Some("world"));
        assert_eq!(d.text(), "hello ");

        let mut d = draft("hello world", 0);
        assert_eq!(d.kill_next_word().as_deref(), Some("hello"));
        assert_eq!(d.text(), " world");

        let mut d = draft("hi  there", 9);
        assert_eq!(d.kill_prev_word().as_deref(), Some("there"));
        assert_eq!(d.text(), "hi  ");
    }

    #[test]
    fn kills_with_a_selection_kill_the_selection() {
        let mut d = Draft::new("abcdef");
        d.anchor = Some(1);
        d.cursor = 4;
        assert_eq!(d.kill_to_line_start().as_deref(), Some("bcd"));
        assert_eq!(d.text(), "aef");
        assert_eq!(d.cursor, 1);
        assert_eq!(d.selection(), None);
    }

    #[test]
    fn cut_copy_paste_round_trip_through_the_caller() {
        let mut d = Draft::new("copy me");
        d.anchor = Some(5);
        d.cursor = 7;
        let killed = d.cut().unwrap();
        assert_eq!(&killed, "me");
        assert_eq!(d.text(), "copy ");
        d.insert(&killed);
        assert_eq!(d.text(), "copy me");
    }

    #[test]
    fn kill_all_clears_and_reports() {
        let mut d = draft("gone", 4);
        assert_eq!(d.kill_all().as_deref(), Some("gone"));
        assert_eq!(d.text(), "");

        let mut d = Draft::new("");
        assert_eq!(d.kill_all(), None);
    }

    #[test]
    fn cursor_line_col_reports_position() {
        assert_eq!(Draft::new("").cursor_line_col(), (0, 0));
        assert_eq!(draft("ab\ncd", 3).cursor_line_col(), (1, 0));
        assert_eq!(draft("ab\ncd", 5).cursor_line_col(), (1, 2));
    }

    #[test]
    fn line_spans_mark_selection_and_caret() {
        assert_eq!(
            line_spans("abc", 0, 0, Some(1)),
            vec![
                Span {
                    text: "a".into(),
                    kind: SpanKind::Plain
                },
                Span {
                    text: "b".into(),
                    kind: SpanKind::Caret
                },
                Span {
                    text: "c".into(),
                    kind: SpanKind::Plain
                },
            ]
        );
        assert_eq!(
            line_spans("abc", 0, 2, Some(2)),
            vec![
                Span {
                    text: "ab".into(),
                    kind: SpanKind::Selected
                },
                Span {
                    text: "c".into(),
                    kind: SpanKind::Caret
                },
            ]
        );
        assert_eq!(
            line_spans("ab", 0, 0, Some(2)),
            vec![
                Span {
                    text: "ab".into(),
                    kind: SpanKind::Plain
                },
                Span {
                    text: String::new(),
                    kind: SpanKind::Caret
                }
            ]
        );
        assert_eq!(
            line_spans("abc", 1, 3, None),
            vec![
                Span {
                    text: "a".into(),
                    kind: SpanKind::Plain
                },
                Span {
                    text: "bc".into(),
                    kind: SpanKind::Selected
                },
            ]
        );
        assert_eq!(
            line_spans("", 0, 0, Some(0)),
            vec![Span {
                text: String::new(),
                kind: SpanKind::Caret
            }]
        );
        assert_eq!(
            line_spans("abc", 0, 0, None),
            vec![Span {
                text: "abc".into(),
                kind: SpanKind::Plain
            }]
        );
    }
}
