//! Only rows intersecting the viewport are shaped. Coordinates outside the
//! active block map through the projection, including invisible delimiters.
use super::*;
use localmark_core::syntax;

// Until the worker finishes, reuse a row's source map only when its bytes
// still match. Inserting a newline moves following rows without changing them.
fn can_reuse_row(doc: &Editor, revision: Option<u64>, old: Option<&Rope>, n: usize) -> bool {
    revision == Some(doc.revision)
        || old.is_some_and(|source| source.get_line(n) == doc.rope.get_line(n))
}
pub(super) struct Row {
    number: usize,
    start: usize,
    end: usize,
    map: Vec<usize>,
    pub(super) text: WrappedLine,
    origin: Point<Pixels>,
    height: Pixels,
    step: Pixels,
    kind: Kind,
    pub(super) active: bool,
}
impl Row {
    pub fn contains(&self, b: usize) -> bool {
        self.start <= b && b <= self.end
    }
    pub fn overlaps(&self, r: &Range<usize>) -> bool {
        r.start <= self.end && r.end >= self.start
    }
    fn point(&self, b: usize) -> Point<Pixels> {
        let col = b.clamp(self.start, self.end) - self.start;
        let i = if self.map.is_empty() {
            col
        } else {
            self.map.partition_point(|n| *n < col)
        };
        self.origin
            + self
                .text
                .position_for_index(i.min(self.text.text.len()), self.step)
                .unwrap_or_default()
    }
    pub fn rect(&self, r: Range<usize>) -> Bounds<Pixels> {
        let p = self.point(r.start);
        let q = self.point(r.end);
        Bounds::new(p, size((q.x - p.x).max(px(2.)), self.step))
    }
    fn hit(&self, p: Point<Pixels>) -> usize {
        let delta = p - self.origin;
        let i = self
            .text
            .closest_index_for_position(point(delta.x.max(px(0.)), delta.y.max(px(0.))), self.step)
            .unwrap_or_else(|i| i);
        (self.start + self.map.get(i).copied().unwrap_or(i)).min(self.end)
    }
}
impl Sheet {
    pub fn hit(&self, p: Point<Pixels>) -> Option<usize> {
        let row = self
            .rows
            .iter()
            .find(|r| p.y < r.origin.y + r.height)
            .or_else(|| self.rows.last())?;
        Some(row.hit(p))
    }
    pub fn vertical(&self, pos: usize, down: bool) -> Option<usize> {
        let row = self.rows.iter().find(|r| r.contains(pos))?;
        let mut p = row.point(pos);
        p.y += if down { row.step + px(1.) } else { -px(2.) };
        self.rows
            .iter()
            .find(|r| p.y >= r.origin.y && p.y < r.origin.y + r.height)
            .map(|r| r.hit(p))
    }
    fn shape(&self, n: usize, x: Pixels, width: Pixels, w: &Window) -> Row {
        let current = self.doc.row(self.doc.caret());
        let projected =
            self.view.lines.get(n).filter(|_| {
                can_reuse_row(&self.doc, self.rendered, self.rendered_rope.as_ref(), n)
            });
        let active = self.view.is_active(n, current) || projected.is_none();
        let kind = projected.map(|l| l.kind).unwrap_or(Kind::Paragraph);
        let start = self.doc.line_start(n);
        let source = self.doc.line(n);
        let end = start + source.len();
        let marked = self.doc.marked.as_ref().and_then(|m| {
            let r = m.start.max(start)..m.end.min(end);
            (!r.is_empty()).then(|| r.start - start..r.end - start)
        });
        let (s, spans, map) = if let Some(line) = projected.filter(|_| !active) {
            (line.text.clone(), line.spans.clone(), line.map.clone())
        } else {
            let spans = syntax(&source);
            (source, spans, vec![])
        };
        let inset = if matches!(kind, Kind::Code | Kind::Quote) {
            px(18.)
        } else {
            px(0.)
        };
        let step = px(match (kind, active) {
            (Kind::Heading(1), false) => 50.,
            (Kind::Heading(_), false) => 42.,
            (Kind::Blank, false) => 16.,
            (Kind::Code, _) => 26.,
            _ => 32.,
        });
        let runs = styles::runs(&s, kind, &spans, active, marked);
        let text = if s.is_empty() {
            WrappedLine::default()
        } else {
            w.text_system()
                .shape_text(
                    s.into(),
                    px(styles::font_size(kind, active)),
                    &runs,
                    Some((width - inset * 2.).max(px(40.))),
                    None,
                )
                .ok()
                .and_then(|mut a| a.pop())
                .unwrap_or_default()
        };
        let height = text.size(step).height.max(step);
        Row {
            number: n,
            start,
            end,
            map,
            text,
            origin: point(x + inset, px(0.)),
            height,
            step,
            kind,
            active,
        }
    }
    fn layout(&mut self, b: Bounds<Pixels>, w: &Window) {
        let width = (b.size.width - px(68.)).clamp(px(60.), px(760.));
        let x = b.left() + (b.size.width - width) * 0.5;
        let count = self.doc.rope.len_lines();
        let caret = self.doc.caret();
        let current = self.doc.row(caret);
        self.top = self.top.min(count - 1);
        if self.reveal && (current < self.top || current > self.top + 50) {
            self.top = current.saturating_sub(3);
            self.scroll_y = 0.;
        }
        while self.scroll_y < 0. && self.top > 0 {
            self.top -= 1;
            self.scroll_y += f32::from(self.shape(self.top, x, width, w).height);
        }
        self.scroll_y = self.scroll_y.max(0.);
        let mut y = b.top() + px(18.) - px(self.scroll_y);
        self.rows.clear();
        for n in self.top..count {
            if y >= b.bottom() && (!self.reveal || n > current) {
                break;
            }
            let mut line = self.shape(n, x, width, w);
            line.origin.y = y;
            y += line.height;
            self.rows.push(line);
        }
        let mut dy = px(0.);
        if self.reveal
            && let Some(line) = self.rows.iter().find(|r| r.number == current)
        {
            let point = line.point(caret);
            if point.y + line.step > b.bottom() {
                dy = b.bottom() - line.step - point.y - px(4.)
            } else if point.y < b.top() {
                dy = b.top() - point.y + px(6.)
            }
        }
        if self.rows.last().is_some_and(|r| r.number == count - 1) && y + dy < b.bottom() - px(10.)
        {
            dy = b.bottom() - px(10.) - y;
            while self.top > 0 && self.rows[0].origin.y + dy > b.top() {
                self.top -= 1;
                let mut prev = self.shape(self.top, x, width, w);
                prev.origin.y = self.rows[0].origin.y - prev.height;
                self.rows.insert(0, prev);
            }
            if self.top == 0 {
                dy = dy.min(b.top() + px(18.) - self.rows[0].origin.y)
            }
        }
        for l in &mut self.rows {
            l.origin.y += dy
        }
        self.rows
            .retain(|l| l.origin.y + l.height > b.top() && l.origin.y < b.bottom());
        if let Some(first) = self.rows.first() {
            self.top = first.number;
            self.scroll_y = f32::from(b.top() + px(18.) - first.origin.y).max(0.);
        }
        self.reveal = false;
    }
    pub fn draw(&mut self, b: Bounds<Pixels>, w: &mut Window, cx: &mut Context<Self>) {
        w.handle_input(&self.focus, ElementInputHandler::new(b, cx.entity()), cx);
        if b.size.height < px(8.) {
            return;
        }
        self.layout(b, w);
        let width = (b.size.width - px(68.)).clamp(px(60.), px(760.));
        let x = b.left() + (b.size.width - width) * 0.5;
        let focused = self.focus.is_focused(w);
        let sel = &self.doc.selection;
        w.with_content_mask(Some(ContentMask { bounds: b }), |w| {
            for l in &self.rows {
                let y = l.origin.y;
                let rect = |x, y, width, height, color| {
                    fill(Bounds::new(point(x, y), size(width, height)), rgb(color))
                };
                match l.kind {
                    Kind::Code => w.paint_quad(rect(x, y, width, l.height, 0xf6f8fa)),
                    Kind::Quote => w.paint_quad(rect(x, y, px(4.), l.height, 0xd0d7de)),
                    Kind::Rule if !l.active => {
                        w.paint_quad(rect(x, y + px(15.), width, px(2.), 0xd8dee4))
                    }
                    Kind::Heading(1 | 2) if !l.active => {
                        w.paint_quad(rect(x, y + l.height - px(1.), width, px(1.), 0xd8dee4))
                    }
                    _ => {}
                }
                if l.active && l.number == self.doc.row(self.doc.caret()) {
                    w.paint_quad(rect(
                        x - px(14.),
                        y + px(4.),
                        px(2.),
                        l.height - px(8.),
                        0x54aeff,
                    ));
                }
                if !sel.is_empty() && l.overlaps(sel) {
                    let a = l.point(sel.start);
                    let z = l.point(sel.end);
                    let mut yy = a.y;
                    while yy <= z.y {
                        let left = if yy == a.y { a.x } else { l.origin.x };
                        let right = if yy == z.y { z.x } else { x + width };
                        w.paint_quad(rect(left, yy, (right - left).max(px(2.)), l.step, 0xcbe4ff));
                        yy += l.step;
                    }
                }
                if !l.text.text.is_empty() {
                    let _ = l.text.paint(l.origin, l.step, TextAlign::Left, None, w, cx);
                }
                if focused && sel.is_empty() && l.contains(sel.start) {
                    let p = l.point(sel.start);
                    w.paint_quad(rect(p.x, p.y + px(4.), px(1.8), l.step - px(8.), 0x0969da));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Edit, Editor, can_reuse_row};

    #[test]
    fn newline_invalidates_shifted_projection_until_reparse() {
        let mut doc = Editor::new("first\n**中文**\nlast");
        let old = doc.rope.clone();
        let rev = Some(doc.revision);
        doc.apply(Edit {
            range: 6..6,
            replacement: "\n".into(),
        });
        assert!(can_reuse_row(&doc, rev, Some(&old), 0));
        for n in 1..=3 {
            assert!(!can_reuse_row(&doc, rev, Some(&old), n));
        }
        doc.undo();
        assert!(can_reuse_row(&doc, rev, Some(&old), 1));
    }
}
