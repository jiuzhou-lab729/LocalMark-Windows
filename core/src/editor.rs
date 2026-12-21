//! Edits and selections use absolute UTF-8 byte offsets. Only the IME boundary uses UTF-16.
use ropey::Rope;
use std::ops::Range;
use unicode_segmentation::{GraphemeCursor, GraphemeIncomplete};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub replacement: String,
}

// Rope clones share unchanged leaves. A snapshot is constant time even for a large document.
struct Snapshot {
    rope: Rope,
    selection: Range<usize>,
    reversed: bool,
}

struct Composition {
    before: Snapshot,
    original: Range<usize>,
    current: Range<usize>,
}

pub struct Editor {
    pub rope: Rope,
    pub revision: u64,
    pub selection: Range<usize>,
    pub marked: Option<Range<usize>>,
    pub reversed: bool,
    // Entries before the cursor are undoable, entries after it are redoable.
    history: Vec<Snapshot>,
    cursor: usize,
    composing: Option<Composition>,
}

impl Editor {
    pub fn new(source: &str) -> Self {
        Self {
            rope: Rope::from_str(source),
            revision: 0,
            selection: 0..0,
            marked: None,
            reversed: false,
            history: Vec::new(),
            cursor: 0,
            composing: None,
        }
    }

    pub fn caret(&self) -> usize {
        if self.reversed {
            self.selection.start
        } else {
            self.selection.end
        }
    }

    fn boundary(&self, byte: usize) -> usize {
        self.rope
            .char_to_byte(self.rope.byte_to_char(byte.min(self.rope.len_bytes())))
    }

    fn valid_range(&self, range: Range<usize>) -> Range<usize> {
        let a = self.boundary(range.start);
        let b = self.boundary(range.end);
        a.min(b)..a.max(b)
    }

    pub fn select(&mut self, range: Range<usize>, reversed: bool) {
        self.selection = self.valid_range(range);
        self.reversed = reversed && !self.selection.is_empty();
    }

    pub fn to_utf16(&self, byte: usize) -> usize {
        self.rope
            .char_to_utf16_cu(self.rope.byte_to_char(byte.min(self.rope.len_bytes())))
    }

    pub fn from_utf16(&self, offset: usize) -> usize {
        self.rope.char_to_byte(
            self.rope
                .utf16_cu_to_char(offset.min(self.rope.len_utf16_cu())),
        )
    }

    pub fn row(&self, byte: usize) -> usize {
        self.rope.byte_to_line(byte.min(self.rope.len_bytes()))
    }

    pub fn line_start(&self, row: usize) -> usize {
        self.rope.line_to_byte(row.min(self.rope.len_lines()))
    }

    pub fn line(&self, row: usize) -> String {
        let Some(line) = self.rope.get_line(row) else {
            return String::new();
        };
        let mut line = line.to_string();
        if line.ends_with('\n') {
            line.pop();
            if line.ends_with('\r') {
                line.pop();
            }
        }
        line
    }

    pub fn slice(&self, range: Range<usize>) -> String {
        self.rope.byte_slice(self.valid_range(range)).to_string()
    }

    pub fn prev(&self, byte: usize) -> usize {
        self.neighbor(byte, false)
    }

    pub fn next(&self, byte: usize) -> usize {
        self.neighbor(byte, true)
    }

    // A combining sequence, flag or ZWJ cluster can straddle arbitrary rope leaves.
    fn neighbor(&self, byte: usize, forward: bool) -> usize {
        let len = self.rope.len_bytes();
        let at = self.boundary(byte);
        if (!forward && at == 0) || (forward && at == len) {
            return at;
        }
        let mut gc = GraphemeCursor::new(at, len, true);
        let mut probe = at;
        loop {
            let (chunk, start, _, _) = self.rope.chunk_at_byte(probe);
            let result = if forward {
                gc.next_boundary(chunk, start)
            } else {
                gc.prev_boundary(chunk, start)
            };
            match result {
                Ok(Some(found)) => return found,
                Ok(None) => return if forward { len } else { 0 },
                Err(GraphemeIncomplete::PrevChunk) => probe = start - 1,
                Err(GraphemeIncomplete::NextChunk) => probe = start + chunk.len(),
                Err(GraphemeIncomplete::PreContext(end)) => {
                    let (context, origin, _, _) = self.rope.chunk_at_byte(end - 1);
                    gc.provide_context(&context[..end - origin], origin);
                }
                Err(GraphemeIncomplete::InvalidOffset) => {
                    unreachable!("cursor must remain on a character boundary")
                }
            }
        }
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            rope: self.rope.clone(),
            selection: self.selection.clone(),
            reversed: self.reversed,
        }
    }

    // Track only the touched interval so cancelling an IME operation does not
    // need to compare the entire document or invalidate a pending redo.
    fn replace(&mut self, edit: Edit) -> Range<usize> {
        let range = self.valid_range(edit.range);
        let inserted = range.start..range.start + edit.replacement.len();
        if self.rope.byte_slice(range.clone()) != edit.replacement.as_str() {
            if self.composing.is_none() {
                self.composing = Some(Composition {
                    before: self.snapshot(),
                    original: range.clone(),
                    current: range.clone(),
                });
            }
            let txn = self.composing.as_mut().unwrap();
            txn.original.start = txn.original.start.min(range.start);
            txn.original.end += range.end.saturating_sub(txn.current.end);
            txn.current.start = txn.original.start;
            txn.current.end = txn.current.end.max(range.end) - range.len() + inserted.len();
            let start = self.rope.byte_to_char(range.start);
            if !range.is_empty() {
                self.rope.remove(start..self.rope.byte_to_char(range.end));
            }
            if !edit.replacement.is_empty() {
                self.rope.insert(start, &edit.replacement);
            }
            self.revision += 1;
        }
        self.selection = inserted.end..inserted.end;
        self.reversed = false;
        inserted
    }

    pub fn apply(&mut self, edit: Edit) {
        self.replace(edit);
        self.unmark();
    }

    pub fn compose(&mut self, edit: Edit, relative_utf16: Option<Range<usize>>) {
        // An empty preedit is cancellation. A deliberate deletion uses apply().
        if edit.replacement.is_empty() {
            self.cancel_composition();
            return;
        }
        // Capture the selection even if the initial IME preedit equals the selected text.
        if self.composing.is_none() {
            let range = self.valid_range(edit.range.clone());
            self.composing = Some(Composition {
                before: self.snapshot(),
                original: range.clone(),
                current: range,
            });
        }
        let inserted = self.replace(edit);
        if let Some(rel) = relative_utf16 {
            let start = self.to_utf16(inserted.start);
            let length = self.to_utf16(inserted.end) - start;
            let a = self.from_utf16(start + rel.start.min(length));
            let b = self.from_utf16(start + rel.end.min(length));
            self.select(a..b, a > b);
        }
        self.marked = Some(inserted);
    }

    /// Discard preedit text, including a preedit that replaced an existing selection.
    /// Do not create a history entry or lose a redo branch on Escape.
    pub fn cancel_composition(&mut self) {
        self.marked = None;
        if let Some(txn) = self.composing.take() {
            if txn.before.rope.byte_slice(txn.original) != self.rope.byte_slice(txn.current) {
                self.revision += 1;
            }
            self.rope = txn.before.rope;
            self.selection = txn.before.selection;
            self.reversed = txn.before.reversed;
        }
    }

    pub fn unmark(&mut self) {
        self.marked = None;
        if let Some(txn) = self.composing.take()
            && txn.before.rope.byte_slice(txn.original) != self.rope.byte_slice(txn.current)
        {
            self.history.truncate(self.cursor);
            self.history.push(txn.before);
            self.cursor += 1;
        }
    }

    fn swap_history(&mut self) {
        let other = &mut self.history[self.cursor];
        std::mem::swap(&mut self.rope, &mut other.rope);
        std::mem::swap(&mut self.selection, &mut other.selection);
        std::mem::swap(&mut self.reversed, &mut other.reversed);
        self.revision += 1;
    }

    pub fn undo(&mut self) {
        self.unmark();
        if self.cursor > 0 {
            self.cursor -= 1;
            self.swap_history();
        }
    }

    pub fn redo(&mut self) {
        self.unmark();
        if self.cursor < self.history.len() {
            self.swap_history();
            self.cursor += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use unicode_segmentation::UnicodeSegmentation;

    fn edit(range: Range<usize>, value: &str) -> Edit {
        Edit {
            range,
            replacement: value.into(),
        }
    }

    // Bias arbitrary Unicode towards text where byte, scalar, grapheme and
    // UTF-16 offsets often disagree, and include literal Markdown delimiters.
    fn source(max: usize) -> impl Strategy<Value = String> {
        prop::collection::vec(prop_oneof![
            4=>any::<char>().prop_map(|c|c.to_string()),
            6=>prop::sample::select(vec!["\r\n","\n","\0","🤝🏽","e\u{301}","中","👩‍💻","**"," - ","🇨🇳","\t"]).prop_map(String::from),
        ],0..=max).prop_map(|pieces|pieces.concat())
    }

    fn byte(text: &str, seed: usize) -> usize {
        text.char_indices()
            .nth(seed % (text.chars().count() + 1))
            .map_or(text.len(), |(i, _)| i)
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(128))]
        #[test]
        fn source_bytes_match_replayed_edits(
            initial in source(64),
            edits in prop::collection::vec((any::<usize>(),any::<usize>(),source(12)),1..48),
        ){
            let mut doc=Editor::new(&initial);
            let mut replay=initial.clone();
            let mut states=vec![initial];
            for (a,b,replacement) in edits{
                let a=byte(&replay,a);
                let b=byte(&replay,b);
                let range=a.min(b)..a.max(b);
                let expected_caret=range.start+replacement.len();
                doc.select(range.clone(), a>b);
                replay.replace_range(range.clone(),&replacement);
                doc.apply(Edit{range,replacement});
                prop_assert_eq!(doc.caret(),expected_caret);
                prop_assert_eq!(doc.rope.to_string().into_bytes(),replay.as_bytes());
                if states.last()!=Some(&replay){states.push(replay.clone());}
            }
            for expected in states.iter().rev().skip(1){
                doc.undo();
                prop_assert_eq!(doc.rope.to_string().into_bytes(),expected.as_bytes());
            }
            for expected in states.iter().skip(1){
                doc.redo();
                prop_assert_eq!(doc.rope.to_string().into_bytes(),expected.as_bytes());
            }
        }

        #[test]
        fn utf16_offsets_round_trip(text in source(80)){
            let doc=Editor::new(&text);
            let mut units=0;
            for (offset,c) in text.char_indices(){
                prop_assert_eq!(doc.to_utf16(offset),units);
                prop_assert_eq!(doc.from_utf16(units),offset);
                if c.len_utf16()==2 {prop_assert_eq!(doc.from_utf16(units+1),offset);}
                units+=c.len_utf16();
            }
            prop_assert_eq!(doc.to_utf16(usize::MAX),units);
            prop_assert_eq!(doc.from_utf16(usize::MAX),text.len());
        }
    }

    #[test]
    fn composition_replaces_reversed_selection_in_one_history_step() {
        let mut doc = Editor::new("a🙂旧b");
        doc.select(5..8, true);
        doc.compose(edit(5..8, "ni"), Some(2..2));
        doc.compose(edit(5..7, "你🙂好"), Some(1..3));
        assert_eq!(doc.selection, 8..12);
        assert_eq!(doc.marked, Some(5..15));
        doc.apply(edit(5..15, "你好"));
        assert!(doc.marked.is_none());
        assert_eq!(doc.rope.to_string(), "a🙂你好b");
        let rev = doc.revision;
        doc.undo();
        assert!(doc.revision > rev);
        assert_eq!(doc.rope.to_string(), "a🙂旧b");
        assert_eq!(doc.selection, 5..8);
        assert!(doc.reversed);
        doc.redo();
        assert_eq!(doc.rope.to_string(), "a🙂你好b");
    }

    #[test]
    fn activation_and_cancelled_composition_do_not_discard_redo() {
        let mut doc = Editor::new("one\r\n\r\ntwo");
        doc.apply(edit(0..0, "*"));
        doc.undo();
        let rev = doc.revision;
        let start = doc.line_start(2);
        doc.select(start..start, false);
        assert_eq!(doc.revision, rev);
        assert_eq!(doc.line(0), "one");
        assert_eq!(doc.line(1), "");
        assert_eq!(doc.row(start), 2);
        doc.compose(edit(start..start, "ce"), None);
        doc.compose(edit(start..start + 2, ""), None);
        assert!(doc.marked.is_none());
        doc.redo();
        assert_eq!(doc.rope.to_string(), "*one\r\n\r\ntwo");
        doc.undo();
        doc.apply(edit(0..0, "# "));
        doc.redo();
        assert_eq!(doc.rope.to_string(), "# one\r\n\r\ntwo");
    }

    #[test]
    fn escape_restores_text_and_direction_without_a_new_undo_step() {
        let mut doc = Editor::new("a🙂旧b");
        doc.select(5..8, true);
        doc.compose(edit(5..8, "jiu"), None);
        let rev = doc.revision;
        doc.compose(edit(5..8, ""), None);
        assert!(doc.revision > rev);
        assert_eq!(doc.rope.to_string(), "a🙂旧b");
        assert_eq!(doc.selection, 5..8);
        assert!(doc.reversed);
        assert!(doc.marked.is_none());
        let rev = doc.revision;
        doc.undo();
        assert_eq!(doc.revision, rev);
    }

    #[test]
    fn explicit_composition_range_can_expand_in_both_directions() {
        let mut doc = Editor::new("0123456789");
        doc.compose(edit(3..4, "中"), None);
        doc.compose(edit(1..8, "👩‍💻"), Some(0..1000));
        assert_eq!(doc.rope.to_string(), "0👩‍💻6789");
        assert_eq!(doc.selection, 1..12);
        doc.apply(edit(1..12, "文字"));
        doc.undo();
        assert_eq!(doc.rope.to_string(), "0123456789");
        doc.redo();
        assert_eq!(doc.rope.to_string(), "0文字6789");
    }

    #[test]
    fn ranges_clamp_to_unicode_scalar_boundaries() {
        let mut doc = Editor::new("a🙂b");
        assert_eq!(doc.slice(2..5), "🙂");
        doc.select(2..usize::MAX, true);
        assert_eq!(doc.selection, 1..6);
        doc.apply(edit(3..5, "x"));
        assert_eq!(doc.rope.to_string(), "axb");
        doc.undo();
        assert_eq!(doc.rope.to_string(), "a🙂b");
    }

    #[test]
    fn graphemes_cross_rope_leaves() {
        let long = format!("a{}b", "\u{301}".repeat(1600));
        let mixed = "e\u{301}🇨🇳👩‍💻🤝🏽\r\n中".repeat(220);
        for text in [long, mixed] {
            let doc = Editor::new(&text);
            assert!(doc.rope.chunks().count() > 1);
            for (start, cluster) in text.grapheme_indices(true) {
                let end = start + cluster.len();
                assert_eq!(doc.next(start), end, "forward at {start}");
                assert_eq!(doc.prev(end), start, "backward at {end}");
            }
            assert_eq!(doc.prev(0), 0);
            assert_eq!(doc.next(text.len()), text.len());
        }
    }
}
