//! Win32 IME talks UTF-16; everything past this boundary uses source bytes.
use super::*;

// GPUI's Windows backend forwards an empty, range-less IME message on
// cancellation. It can arrive again after the empty preedit restored a selection.
fn commit(doc: &mut Editor, explicit: Option<Range<usize>>, text: &str) -> bool {
    if explicit.is_none() && text.is_empty() {
        if doc.marked.is_none() {
            return false;
        }
        doc.cancel_composition();
    } else {
        let range = explicit
            .or_else(|| doc.marked.clone())
            .unwrap_or_else(|| doc.selection.clone());
        doc.apply(Edit {
            range,
            replacement: text.into(),
        });
    }
    true
}
impl Sheet {
    fn utf16(&self, r: Range<usize>) -> Range<usize> {
        self.doc.to_utf16(r.start)..self.doc.to_utf16(r.end)
    }
    fn bytes(&self, r: Range<usize>) -> Range<usize> {
        self.doc.from_utf16(r.start)..self.doc.from_utf16(r.end)
    }
    fn target(&self, range: Option<Range<usize>>) -> Range<usize> {
        range
            .map(|r| self.bytes(r))
            .or_else(|| self.doc.marked.clone())
            .unwrap_or_else(|| self.doc.selection.clone())
    }
}
impl EntityInputHandler for Sheet {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.bytes(r);
        *actual = Some(self.utf16(range.clone()));
        Some(self.doc.slice(range))
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.utf16(self.doc.selection.clone()),
            reversed: self.doc.reversed,
        })
    }
    fn set_selected_text_range(&mut self, r: Range<usize>, w: &mut Window, cx: &mut Context<Self>) {
        self.doc.select(self.bytes(r), false);
        self.reveal = true;
        w.notify_text_selection_changed(&self.focus);
        cx.notify()
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.doc.rope.len_utf16_cu())
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.doc.marked.clone().map(|r| self.utf16(r))
    }
    fn unmark_text(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.doc.unmark();
        w.notify_text_input_changed(&self.focus);
        cx.notify();
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let explicit = r.map(|r| self.bytes(r));
        if commit(&mut self.doc, explicit, text) {
            self.changed(w, cx);
        }
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        sel: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.doc.compose(
            Edit {
                range: self.target(r),
                replacement: text.into(),
            },
            sel,
        );
        self.changed(w, cx);
    }
    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let r = self.bytes(r);
        self.rows
            .iter()
            .find(|l| l.contains(r.start))
            .map(|l| l.rect(r))
    }
    fn selection_bounds_for_range(
        &mut self,
        r: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        let r = self.bytes(r);
        self.rows
            .iter()
            .filter(|l| l.overlaps(&r))
            .map(|l| l.rect(r.clone()))
            .collect()
    }
    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        self.hit(p).map(|b| self.doc.to_utf16(b))
    }
}

#[cfg(test)]
mod tests {
    use super::{Edit, Editor, commit};

    #[test]
    fn repeated_ime_cancel_preserves_selection_but_explicit_delete_still_works() {
        let mut doc = Editor::new("a旧b");
        doc.select(1..4, true);
        assert!(!commit(&mut doc, None, ""));
        doc.compose(
            Edit {
                range: 1..4,
                replacement: "jiu".into(),
            },
            None,
        );
        assert!(commit(&mut doc, None, ""));
        let revision = doc.revision;
        assert!(!commit(&mut doc, None, ""));
        assert_eq!(doc.revision, revision);
        assert_eq!(doc.rope.to_string(), "a旧b");
        assert_eq!(doc.selection, 1..4);
        assert!(doc.reversed);
        assert!(commit(&mut doc, Some(1..4), ""));
        assert_eq!(doc.rope.to_string(), "ab");
        doc.undo();
        assert_eq!(doc.rope.to_string(), "a旧b");
    }
}
