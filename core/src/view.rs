//! Comrak owns the Markdown grammar. Projection never serializes or edits source.
use comrak::{Arena, Options, nodes::NodeValue, parse_document};
use std::{
    collections::{HashMap, HashSet, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    ops::Range,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Heading(u8),
    Paragraph,
    List,
    Quote,
    Code,
    Rule,
    Blank,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    Bold,
    Italic,
    Code,
    Link,
    Marker,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub face: Face,
}
#[derive(Clone, Debug)]
pub struct Line {
    pub block: usize,
    pub id: u64,
    pub hash: u64,
    pub kind: Kind,
    pub text: String,
    pub spans: Vec<Span>,
    pub map: Vec<usize>,
}
#[derive(Clone, Default, Debug)]
pub struct ViewModel {
    pub lines: Vec<Line>,
}

fn fingerprint(data: impl Hash) -> u64 {
    let mut state = DefaultHasher::new();
    data.hash(&mut state);
    state.finish()
}
fn mark(spans: &mut Vec<Span>, range: Range<usize>, face: Face) {
    if !range.is_empty() {
        spans.push(Span { range, face })
    }
}
pub fn syntax(source: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    for (i, c) in source.char_indices() {
        if "#*_[]()>~-`+".contains(c) {
            mark(&mut spans, i..i + 1, Face::Marker)
        }
    }
    spans
}

fn project(
    raw: &str,
    kind: Kind,
    src: &[Span],
    first: bool,
    last: bool,
    fence: Option<(u8, usize)>,
) -> (String, Vec<usize>, Vec<Span>) {
    let t = raw.trim_start();
    let lead = raw.len() - t.len();
    let mut start = 0;
    let mut end = raw.len();
    let mut bullet = None;
    match kind {
        Kind::Rule => end = 0,
        Kind::Heading(_) => {
            if t.starts_with('#') {
                start = raw.len() - t.trim_start_matches('#').trim_start().len();
                let tail = raw[start..].trim_end().trim_end_matches('#');
                if tail.ends_with([' ', '\t']) {
                    end = start + tail.trim_end().len()
                }
            } else if last && !first && t.trim_end().chars().all(|c| matches!(c, '-' | '=')) {
                end = 0
            }
        }
        Kind::Quote => start = raw.len() - t.trim_start_matches('>').trim_start().len(),
        Kind::List if ["- ", "+ ", "* "].iter().any(|s| t.starts_with(*s)) => bullet = Some(lead),
        Kind::Code => {
            if let Some((ch, n)) = fence {
                let marker = ch as char;
                if first {
                    start = raw.len() - t.trim_start_matches(marker).trim_start().len()
                } else if last && t.trim_end().len() >= n && t.trim_end().bytes().all(|c| c == ch) {
                    end = 0
                }
            } else if raw.starts_with("    ") {
                start = 4
            }
        }
        _ => {}
    }
    let mut hidden = if src.is_empty() {
        Vec::new()
    } else {
        vec![false; raw.len()]
    };
    for x in src.iter().filter(|x| x.face == Face::Marker) {
        if let Some(region) = hidden.get_mut(x.range.clone()) {
            region.fill(true)
        }
    }
    let mut text = String::with_capacity(raw.len() + 2);
    let mut map = Vec::with_capacity(raw.len() + 3);
    for (i, c) in raw.char_indices() {
        if i < start || i >= end || hidden.get(i) == Some(&true) {
            continue;
        }
        let glyph = if bullet == Some(i) { '•' } else { c };
        text.push(glyph);
        map.resize(text.len(), i);
    }
    map.push(end);
    let mut spans = Vec::new();
    for x in src.iter().filter(|s| s.face != Face::Marker) {
        let a = map.partition_point(|&v| v < x.range.start).min(text.len());
        let b = map.partition_point(|&v| v < x.range.end).min(text.len());
        mark(&mut spans, a..b, x.face)
    }
    (text, map, spans)
}

pub fn parse(text: &str) -> ViewModel {
    let arena = Arena::new();
    let root = parse_document(&arena, text, &Options::default());
    let raw: Vec<_> = text
        .split('\n')
        .map(|v| v.strip_suffix('\r').unwrap_or(v))
        .collect();
    let mut lines = Vec::with_capacity(raw.len());
    let mut styles = vec![Vec::new(); raw.len()];
    for (n, s) in raw.iter().enumerate() {
        let hash = fingerprint(*s);
        lines.push(Line {
            block: n,
            id: fingerprint((hash, n)),
            hash,
            kind: if s.trim().is_empty() {
                Kind::Blank
            } else {
                Kind::Paragraph
            },
            text: String::new(),
            map: vec![],
            spans: vec![],
        })
    }
    for block in root.children() {
        let data = block.data();
        let a = data.sourcepos.start.line.saturating_sub(1);
        let b = data.sourcepos.end.line.min(raw.len());
        if a >= b {
            continue;
        }
        let mut fence = None;
        let kind = match &data.value {
            NodeValue::Heading(h) => Kind::Heading(h.level),
            NodeValue::List(_) => Kind::List,
            NodeValue::BlockQuote => Kind::Quote,
            NodeValue::CodeBlock(code) => {
                if code.fenced {
                    fence = Some((code.fence_char, code.fence_length))
                }
                Kind::Code
            }
            NodeValue::ThematicBreak(_) => Kind::Rule,
            _ => Kind::Paragraph,
        };
        let hash = fingerprint(&raw[a..b]);
        let id = fingerprint((hash, a));
        for node in block.descendants() {
            let d = node.data();
            let row = d.sourcepos.start.line.saturating_sub(1);
            if row >= b || row < a || d.sourcepos.end.line != row + 1 {
                continue;
            }
            let l = d.sourcepos.start.column.saturating_sub(1);
            let r = d.sourcepos.end.column;
            let Some(s) = raw[row].get(l..r) else {
                continue;
            };
            let (left, right, face) = match &d.value {
                NodeValue::Strong(_) => (2, 2, Face::Bold),
                NodeValue::Emph(_) => (1, 1, Face::Italic),
                NodeValue::Code(code) => {
                    let n = code.num_backticks;
                    if l >= n
                        && raw[row].as_bytes().get(l - n) == Some(&b'`')
                        && raw[row].as_bytes().get(r) == Some(&b'`')
                    {
                        mark(&mut styles[row], l - n..l, Face::Marker);
                        mark(&mut styles[row], r..r + n, Face::Marker);
                        mark(&mut styles[row], l..r, Face::Code);
                        continue;
                    } else if s.starts_with('`') {
                        (n, n, Face::Code)
                    } else {
                        (0, 0, Face::Code)
                    }
                }
                NodeValue::Link(_) => {
                    if s.starts_with('[')
                        && let Some(idx) = s.rfind("](")
                    {
                        (1, s.len() - idx, Face::Link)
                    } else if s.starts_with('<') {
                        (1, 1, Face::Link)
                    } else {
                        (0, 0, Face::Link)
                    }
                }
                _ => continue,
            };
            if left + right > s.len()
                || !s.is_char_boundary(left)
                || !s.is_char_boundary(s.len() - right)
            {
                continue;
            }
            mark(&mut styles[row], l..l + left, Face::Marker);
            mark(&mut styles[row], l + left..r - right, face);
            mark(&mut styles[row], r - right..r, Face::Marker);
        }
        for n in a..b {
            let (text, map, spans) = project(raw[n], kind, &styles[n], n == a, n + 1 == b, fence);
            lines[n] = Line {
                block: a,
                id,
                hash,
                kind,
                text,
                spans,
                map,
            };
        }
    }
    for (l, s) in lines.iter_mut().zip(raw) {
        if l.map.is_empty() {
            l.text = s.into();
            l.map.extend(
                s.char_indices()
                    .flat_map(|(i, c)| std::iter::repeat_n(i, c.len_utf8()))
                    .chain([s.len()]),
            )
        }
    }
    ViewModel { lines }
}

impl ViewModel {
    pub fn reconcile(&mut self, old: &Self) {
        if old.lines.is_empty() {
            return;
        }
        // Match occurrence-qualified hashes via the longest increasing subsequence
        // of previous indices (LCS over these unique keys). O(n log n), also for blank rows.
        let mut counts = HashMap::new();
        let mut positions = HashMap::new();
        for (i, line) in old.lines.iter().enumerate().filter(|(n, l)| *n == l.block) {
            let count = counts.entry(line.hash).or_insert(0usize);
            positions.insert((line.hash, *count), i);
            *count += 1;
        }
        counts.clear();
        let mut tails: Vec<usize> = vec![];
        let mut path = Vec::new();
        let mut ends: Vec<usize> = Vec::new();
        for (i, line) in self.lines.iter().enumerate().filter(|(n, l)| *n == l.block) {
            let count = counts.entry(line.hash).or_insert(0usize);
            let prev = positions.get(&(line.hash, *count));
            *count += 1;
            let Some(&p) = prev else { continue };
            let at = tails.partition_point(|&x| x < p);
            let parent = if at > 0 { Some(ends[at - 1]) } else { None };
            let index = path.len();
            path.push((i, p, parent));
            if at == tails.len() {
                tails.push(p);
                ends.push(index)
            } else {
                tails[at] = p;
                ends[at] = index
            }
        }
        let mut cur = ends.last().copied();
        let mut reserved = HashSet::new();
        let mut matched = HashMap::new();
        while let Some(index) = cur {
            let (i, p, parent) = path[index];
            let id = old.lines[p].id;
            reserved.insert(id);
            matched.insert(i, id);
            cur = parent;
        }
        let mut current = 0;
        for (n, l) in self.lines.iter_mut().enumerate() {
            if n == l.block {
                current = if let Some(&id) = matched.get(&n) {
                    id
                } else {
                    let mut id = l.id;
                    while !reserved.insert(id) {
                        id = id.wrapping_add(1)
                    }
                    id
                }
            }
            l.id = current;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_projection() {
        let vm = parse(
            "# 你好\n\nA **bold** and *中文* with `x` and [site](https://example.invalid)\n\n---\n",
        );
        let out = vm
            .lines
            .iter()
            .map(|line| format!("{} {:?} {:?}", line.block, line.kind, line.text))
            .collect::<Vec<_>>()
            .join("\n");
        insta::assert_snapshot!(out,@r#"
        0 Heading(1) "你好"
        1 Blank ""
        2 Paragraph "A bold and 中文 with x and site"
        3 Blank ""
        4 Rule ""
        5 Blank ""
        "#);
        let line = &vm.lines[2];
        let styles = line
            .spans
            .iter()
            .map(|s| (s.face, &line.text[s.range.clone()]))
            .collect::<Vec<_>>();
        assert_eq!(
            styles,
            vec![
                (Face::Bold, "bold"),
                (Face::Italic, "中文"),
                (Face::Code, "x"),
                (Face::Link, "site")
            ]
        );
    }
    #[test]
    fn projection_maps_to_complete_source_characters() {
        let src = "# 漢🙂\r\n\r\n- **你好**\r\n- `item`\r\n\r\n> x\r\n> test\r\n\r\n~~~rust\r\nlet x = 0;\r\n~~~\r\n";
        let vm = parse(src);
        assert_eq!(vm.lines.len(), src.split('\n').count());
        for (row, raw) in vm.lines.iter().zip(src.split('\n')) {
            assert_eq!(row.map.len(), row.text.len() + 1);
            assert!(row.map.windows(2).all(|pair| pair[0] <= pair[1]));
            assert!(row.map.iter().all(|&b| raw.is_char_boundary(b)));
        }
        assert_eq!(vm.lines[2].text, "• 你好");
        assert_eq!(vm.lines[2].block, vm.lines[3].block);
        assert_eq!(vm.lines[2].map[4], 4);
        assert_eq!(vm.lines[5].kind, Kind::Quote);
        assert_eq!(vm.lines[6].text, "test");
        assert_eq!(vm.lines[8].text, "rust");
        assert_eq!(vm.lines[9].text, "let x = 0;");
        assert_eq!(vm.lines[10].text, "");
        assert_eq!(vm.lines[8].id, vm.lines[10].id);
    }
    #[test]
    fn matching_retains_duplicate_block_identities() {
        let old = parse("hello\n\nhello\n\n# End");
        let mut new = parse("# Intro\n\nhello\n\nhello\n\n# End");
        new.reconcile(&old);
        for n in [0, 2, 4] {
            assert_eq!(new.lines[n + 2].id, old.lines[n].id)
        }
        assert_ne!(new.lines[2].id, new.lines[4].id);
    }
}

impl ViewModel {
    /// Activate a single top-level Markdown block without touching document history.
    pub fn is_active(&self, row: usize, caret_row: usize) -> bool {
        row == caret_row
            || self
                .lines
                .get(row)
                .zip(self.lines.get(caret_row))
                .is_some_and(|(a, b)| a.block == b.block)
    }
}

#[cfg(test)]
mod activation {
    use super::*;
    use crate::Editor;
    #[test]
    fn caret_moves_flip_one_whole_block_without_edits() {
        let sample = "# Title\n\n- **first**\n- second\n\n> quote\n\n~~~\nabc\n~~~\n\n---\n";
        let vm = parse(sample);
        let mut doc = Editor::new(sample);
        for row in [0, 2, 3, 5, 8, 11, 12, 0] {
            let at = doc.line_start(row);
            doc.select(at..at, false);
            for (n, l) in vm.lines.iter().enumerate() {
                assert_eq!(
                    vm.is_active(n, doc.row(doc.caret())),
                    l.block == vm.lines[row].block
                );
            }
        }
        assert!(vm.is_active(3, 2));
        assert!(vm.is_active(7, 8) && vm.is_active(9, 8));
        assert!(!vm.is_active(2, 0));
        assert_eq!(vm.lines[0].text, "Title");
        assert_eq!(vm.lines[11].kind, Kind::Rule);
        doc.undo();
        assert_eq!(doc.revision, 0);
        assert_eq!(doc.rope.to_string(), sample);
    }
}
