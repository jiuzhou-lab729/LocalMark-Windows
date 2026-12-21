use super::*;
macro_rules! bindings {
    ($( $action:ident : $key:literal ),* $(,)?)=>{
        actions!(localmark,[$($action),*]);
        #[derive(Clone,Copy)]
        enum Command { $($action),* }
        pub(super) fn install(cx:&mut App){cx.bind_keys([$(KeyBinding::new($key,$action,Some("Editor"))),*]);}
        pub(super) fn bind(div:Div,cx:&mut Context<Sheet>)->Div{
            div$(.on_action(cx.listener(|s,_:&$action,w,cx|s.command(Command::$action,w,cx))))*
        }
    }
}
bindings! {
    Left:"left",Right:"right",Up:"up",Down:"down",Home:"home",End:"end",
    SelectLeft:"shift-left",SelectRight:"shift-right",SelectUp:"shift-up",SelectDown:"shift-down",
    StartDoc:"ctrl-home",EndDoc:"ctrl-end", SelectAll:"ctrl-a",
    Delete:"delete",Backspace:"backspace",Enter:"enter",Tab:"tab",
    Copy:"ctrl-c",Cut:"ctrl-x",Paste:"ctrl-v",Undo:"ctrl-z",Redo:"ctrl-y",Again:"ctrl-shift-z",
}
impl Sheet {
    fn command(&mut self, k: Command, w: &mut Window, cx: &mut Context<Self>) {
        use Command::*;
        let pos = self.doc.caret();
        let row = self.doc.row(pos);
        let sel = self.doc.selection.clone();
        let shift = matches!(k, SelectLeft | SelectRight | SelectUp | SelectDown);
        let end = self.doc.rope.len_bytes();
        let target = match k {
            Left if !sel.is_empty() => sel.start,
            Right if !sel.is_empty() => sel.end,
            Left | SelectLeft => self.doc.prev(pos),
            Right | SelectRight => self.doc.next(pos),
            Up | Down | SelectUp | SelectDown => {
                let down = matches!(k, Down | SelectDown);
                self.vertical(pos, down).unwrap_or_else(|| {
                    let other = if down {
                        (row + 1).min(self.doc.rope.len_lines() - 1)
                    } else {
                        row.saturating_sub(1)
                    };
                    let n = self.doc.rope.byte_to_char(pos) - self.doc.rope.line_to_char(row);
                    self.doc.line_start(other)
                        + self
                            .doc
                            .line(other)
                            .char_indices()
                            .nth(n)
                            .map(|(i, _)| i)
                            .unwrap_or_else(|| self.doc.line(other).len())
                })
            }
            Home => self.doc.line_start(row),
            End => self.doc.line_start(row) + self.doc.line(row).len(),
            StartDoc => 0,
            EndDoc => end,
            SelectAll => {
                self.doc.select(0..0, false);
                return self.move_caret(end, true, w, cx);
            }
            Copy | Cut => {
                if !sel.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(self.doc.slice(sel.clone())));
                    if matches!(k, Cut) {
                        self.replace(sel, "", w, cx)
                    }
                }
                return;
            }
            Paste => {
                if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
                    self.replace(sel, &text, w, cx)
                }
                return;
            }
            Enter => {
                let newline = if self.doc.rope.line(row).to_string().ends_with("\r\n") {
                    "\r\n"
                } else {
                    "\n"
                };
                return self.replace(sel, newline, w, cx);
            }
            Tab => return self.replace(sel, "\t", w, cx),
            Delete | Backspace => {
                let cut = if !sel.is_empty() {
                    sel
                } else if matches!(k, Delete) {
                    pos..self.doc.next(pos)
                } else {
                    self.doc.prev(pos)..pos
                };
                return self.replace(cut, "", w, cx);
            }
            Undo | Redo | Again => {
                if matches!(k, Undo) {
                    self.doc.undo()
                } else {
                    self.doc.redo()
                }
                return self.changed(w, cx);
            }
        };
        self.move_caret(target, shift, w, cx)
    }
}
