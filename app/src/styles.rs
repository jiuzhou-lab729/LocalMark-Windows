//! Shape one projected line. All offsets and lengths are UTF-8 bytes in that line.
//! The view model owns Markdown recognition and source-to-display mapping.
use std::{ops::Range, sync::LazyLock};

use gpui::{FontFallbacks, FontStyle, FontWeight, TextRun, UnderlineStyle, font, px, rgb};
use localmark_core::{Face, Kind, Span};

static FALLBACKS: LazyLock<FontFallbacks> = LazyLock::new(|| {
    FontFallbacks::from_fonts(vec![
        "Microsoft YaHei UI".into(),
        "Microsoft YaHei".into(),
        "Segoe UI Emoji".into(),
    ])
});

pub fn font_size(kind: Kind, active: bool) -> f32 {
    match kind {
        Kind::Code => 16.,
        Kind::Heading(level) if !active => match level {
            1 => 30.,
            2 => 25.,
            3 => 21.,
            4 => 19.,
            _ => 17.,
        },
        _ => 17.,
    }
}

const BOLD: usize = 0;
const ITALIC: usize = 1;
const CODE: usize = 2;
const LINK: usize = 3;
const MARKER: usize = 4;
const IME: usize = 5;
type Counts = [usize; 6];

fn style(kind: Kind, active: bool, faces: Counts) -> TextRun {
    let code = faces[CODE] > 0 || matches!(kind, Kind::Code);
    let marker = faces[MARKER] > 0;
    let mut family = font(if code { "Consolas" } else { "Segoe UI" });
    family.fallbacks = Some(FALLBACKS.clone());
    if faces[BOLD] > 0 && !marker {
        family.weight = FontWeight::BOLD;
    } else if !active && matches!(kind, Kind::Heading(_)) {
        family.weight = FontWeight::SEMIBOLD;
    }
    if faces[ITALIC] > 0 && !marker {
        family.style = FontStyle::Italic;
    }
    let ink = if marker && active {
        0x8250df
    } else if faces[LINK] > 0 {
        0x0969da
    } else if code {
        0x0a526e
    } else if marker || matches!(kind, Kind::Quote | Kind::Rule | Kind::Heading(6)) {
        0x57606a
    } else {
        0x1f2328
    };
    TextRun {
        font: family,
        color: rgb(ink).into(),
        background_color: (faces[CODE] > 0 && !matches!(kind, Kind::Code))
            .then(|| rgb(0xeff1f3).into()),
        underline: (faces[IME] > 0).then(|| UnderlineStyle {
            color: Some(rgb(0x0969da).into()),
            thickness: px(1.5),
            wavy: false,
        }),
        ..Default::default()
    }
}

pub fn runs(
    text: &str,
    kind: Kind,
    spans: &[Span],
    active: bool,
    marked: Option<Range<usize>>,
) -> Vec<TextRun> {
    if text.is_empty() {
        return vec![];
    }

    // Count overlapping ranges per face. Sorting their endpoints avoids scanning
    // the entire list once per run on lines with many inline spans.
    let mut edges = Vec::with_capacity(2 * (spans.len() + usize::from(marked.is_some())));
    let mut add = |range: Range<usize>, slot: usize| {
        if range.start < range.end
            && text.is_char_boundary(range.start)
            && text.is_char_boundary(range.end)
        {
            edges.push((range.start, slot, true));
            edges.push((range.end, slot, false));
        }
    };
    for span in spans {
        let slot = match span.face {
            Face::Bold => BOLD,
            Face::Italic => ITALIC,
            Face::Code => CODE,
            Face::Link => LINK,
            Face::Marker => MARKER,
        };
        add(span.range.clone(), slot);
    }
    if let Some(range) = marked {
        add(range, IME);
    }
    edges.sort_unstable();

    let mut result: Vec<TextRun> = Vec::with_capacity(edges.len() + 1);
    let mut counts = [0; 6];
    let mut previous = 0;
    let mut emit = |end, counts| {
        if end > previous {
            let mut run = style(kind, active, counts);
            run.len = end - previous;
            result.push(run);
            previous = end;
        }
    };
    for (offset, slot, entering) in edges {
        emit(offset, counts);
        if entering {
            counts[slot] += 1;
        } else {
            counts[slot] -= 1;
        }
    }
    emit(text.len(), counts);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(range: Range<usize>, face: Face) -> Span {
        Span { range, face }
    }

    #[test]
    fn composition_preserves_nested_faces_across_utf8_boundaries() {
        let text = "文ab🙂c";
        let spans = [
            span(4..9, Face::Italic),
            span(0..5, Face::Bold),
            span(3..9, Face::Bold),
        ];
        let r = runs(text, Kind::Paragraph, &spans, true, Some(4..9));
        assert_eq!(r.iter().map(|s| s.len).collect::<Vec<_>>(), [3, 1, 1, 4, 1]);
        for part in &r[2..4] {
            assert_eq!(part.font.weight, FontWeight::BOLD);
            assert_eq!(part.font.style, FontStyle::Italic);
            assert!(part.underline.is_some());
        }
        assert!(r[1].underline.is_none());
        assert!(r[4].underline.is_none());
        assert_eq!(r[4].font.weight, FontWeight::NORMAL);
    }

    #[test]
    fn invalid_ranges_cannot_split_a_scalar_or_extend_beyond_text() {
        let spans = [
            span(1..3, Face::Link),
            span(0..64, Face::Marker),
            span(0..0, Face::Code),
        ];
        let r = runs("字", Kind::Paragraph, &spans, false, Some(2..3));
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].len, 3);
        assert!(r[0].underline.is_none());
        assert!(runs("", Kind::Blank, &[], true, None).is_empty());
    }

    #[test]
    fn heading_source_and_preview_have_distinct_typography() {
        let h = Kind::Heading(1);
        let source = runs("# hi", h, &[span(0..1, Face::Marker)], true, None);
        let preview = runs("hi", h, &[], false, None);
        assert_ne!(source[0].color, source[1].color);
        assert_eq!(source[1].font.weight, FontWeight::NORMAL);
        assert_eq!(preview[0].font.weight, FontWeight::SEMIBOLD);
        assert!(font_size(h, true) < font_size(h, false));
        assert!(font_size(h, false) <= 30.);
    }

    #[test]
    fn code_is_monospace_inside_links_and_in_blocks() {
        let r = runs(
            "abc",
            Kind::Paragraph,
            &[span(0..3, Face::Link), span(1..2, Face::Code)],
            false,
            None,
        );
        assert_eq!(r[1].font.family.as_ref(), "Consolas");
        assert!(r[1].background_color.is_some());
        assert_eq!(r[1].color, r[0].color);
        assert_eq!(
            runs("x", Kind::Code, &[], true, None)[0]
                .font
                .family
                .as_ref(),
            "Consolas"
        );
    }
}
