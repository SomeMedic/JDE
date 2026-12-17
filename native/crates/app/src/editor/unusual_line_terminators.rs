//! textModel.ts `removeUnusualLineTerminators`: LINE SEPARATOR and PARAGRAPH SEPARATOR (strings.ts
//! `UNUSUAL_LINE_TERMINATORS`) are deleted, as one edit each.

use super::{ContentChanged, EditReason, OpenEditor, Position};

fn is_unusual_line_terminator(c: char) -> bool {
    matches!(c, '\u{2028}' | '\u{2029}')
}

pub(super) fn count(text: &str) -> usize {
    if text.is_ascii() { 0 } else { text.matches(is_unusual_line_terminator).count() }
}

impl OpenEditor {
    pub fn remove_unusual_line_terminators(&mut self) -> Option<ContentChanged> {
        let mut edits = Vec::new();
        for (line, text) in self.document().lines.iter().enumerate() {
            for (column, _) in text.chars().enumerate().filter(|(_, c)| is_unusual_line_terminator(*c)) {
                edits.push((Position::new(line, column), Position::new(line, column + 1), String::new(), false));
            }
        }
        self.execute_edits(edits, None, EditReason::Unknown("removeUnusualLineTerminators"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::Selection;
    use crate::editor::edit::tests::editor;

    #[test]
    fn removes_every_ls_and_ps_and_keeps_the_cursor_on_its_text() {
        let mut editor = editor("a\u{2028}b\u{2029}c\nplain\n\u{2029}", "\n");
        assert_eq!(editor.text_model().unusual_terminators, 3);
        editor.selections = vec![Selection::caret(Position::new(0, 4))];
        let change = editor.remove_unusual_line_terminators().expect("edited");
        assert_eq!(editor.document().lines, ["abc", "plain", ""]);
        assert_eq!(editor.selections, [Selection::caret(Position::new(0, 2))]);
        assert_eq!(editor.text_model().unusual_terminators, 0);
        assert!(!change.is_undoing);
        editor.undo();
        assert!(editor.last_change_was_undo());
        assert_eq!(editor.text_model().unusual_terminators, 3);
        editor.redo().unwrap();
        assert_eq!(editor.text_model().unusual_terminators, 0);
    }

    #[test]
    fn offsets_and_separators_follow_multiline_edits_and_eol_changes() {
        let mut editor = editor("🌙a\nб\u{2028}\nthird\n", "\r\n");
        let check = |editor: &OpenEditor| {
            let model = editor.text_model();
            let lines = &model.document.lines;
            let eol = model.document.eol.len();
            assert_eq!(model.unusual_terminators, lines.iter().map(|line| count(line)).sum::<usize>());
            for (i, line) in lines.iter().enumerate().rev() {
                for col in 0..=line.chars().count() {
                    let pos = Position::new(i, col);
                    let offset = crate::editor::edit::document_offset(lines, eol, pos);
                    assert_eq!(model.offset_at(pos), offset);
                    assert_eq!(model.position_at(offset), pos);
                }
            }
        };
        check(&editor);
        let edit = (Position::new(0, 1), Position::new(2, 1), "ё\u{2029}\u{2028}\n🪐".into(), false);
        let change = editor.execute_edits(vec![edit], None, EditReason::ApplyEdits).unwrap();
        assert_eq!(change.changes[0].range_offset, 2);
        check(&editor);
        editor.push_undo_stop();
        editor.push_eol(0).unwrap();
        check(&editor);
        editor.undo().unwrap();
        check(&editor);
        editor.undo().unwrap();
        check(&editor);
        editor.redo().unwrap();
        check(&editor);
    }
}
