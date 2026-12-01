//! A doc's lines drawn as they read (DOC-040…DOC-042, DOC-047): each line
//! styled by what it is, its marks hidden. The editor draws every line but
//! the caret's this way; the caret's line shows its marks (`marks: true`).
//! Lengths are in [`fu`], so a doc reads the same open on the board, where
//! they scale with it, and in the session window, where they're pixels.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, FontWeight, IntoElement, ParentElement, Rgba, SharedString, StrikethroughStyle, Styled, StyledText,
    TextRun, div, px,
};
use nodus_domain::markdown::{MdKind, MdLine, md_inline};

use crate::board::cards::para::font;
use crate::board::units::fu;
use crate::components::icon::{Icon, icon};
use crate::theme::fonts;
use crate::theme::tokens::Tokens;

/// DOC-040: the text's size and line height.
pub const TEXT: f32 = 15.0;
pub const LINE: f32 = 1.7;
/// DOC-042: a blank line off the caret's line, in lines.
pub const BLANK: f32 = 0.55;
/// DOC-041: how far a list item's text is in, and each level of indent.
pub const ITEM_IN: f32 = 22.0;
/// DOC-041: a list item's `•`, in from the item's edge.
const BULLET_IN: f32 = 7.0;
/// DOC-041: a task's box.
const BOX: f32 = 13.0;
/// DOC-041: a quote's text, in from its bar's edge.
const QUOTE_IN: f32 = 14.0;
/// DOC-041: code and tables, comments, and the raw markdown (DOC-047).
const CODE: f32 = 13.0;
const COMMENT: f32 = 12.0;
pub const RAW: f32 = 13.5;
/// DOC-041: `**bold**` and a level 1 heading.
const HEAVY: FontWeight = FontWeight(650.0);

/// How a line's words are drawn before their own styles: the face, its
/// weight and colour, and whether the whole line is struck.
#[derive(Debug, Clone, Copy)]
pub struct Ink {
    pub family: &'static str,
    pub weight: FontWeight,
    pub color: Rgba,
    pub strike: bool,
}

impl Ink {
    pub fn body(t: &Tokens) -> Self {
        Self {
            family: fonts::UI,
            weight: FontWeight::NORMAL,
            color: t.text_primary,
            strike: false,
        }
    }

    fn mono(color: Rgba) -> Self {
        Self {
            family: fonts::mono(),
            weight: FontWeight::NORMAL,
            color,
            strike: false,
        }
    }
}

/// A heading's size, line height (in lines), space above and weight
/// (DOC-041).
pub fn heading_look(level: u8) -> (f32, f32, f32, FontWeight) {
    match level {
        1 => (26.0, 1.3, 0.0, HEAVY),
        2 => (18.0, 1.4, 8.0, FontWeight::SEMIBOLD),
        _ => (16.0, 1.5, 6.0, FontWeight::SEMIBOLD),
    }
}

/// DOC-041: how far in a list item's mark sits, for `indent` spaces.
pub fn item_indent(indent: usize) -> f32 {
    ITEM_IN * (indent / 2) as f32
}

/// DOC-041: a line's words with their inline styles, as text and runs:
/// `**bold**` at 650, italics, `` `code` `` in mono on `bg_sunken`,
/// `~~struck~~`, and a link's words in the accent. With `marks`, the marks
/// show in `text_tertiary` (the caret's line); without, they're left out.
pub fn styled(text: &str, ink: Ink, marks: bool, t: &Tokens) -> (String, Vec<TextRun>) {
    let mut shown = String::with_capacity(text.len());
    let mut runs = Vec::new();
    for run in md_inline(text) {
        if run.mark && !marks {
            continue;
        }
        let part = &text[run.range];
        shown.push_str(part);
        let s = run.style;
        let code = s.code && !run.mark;
        let color = if run.mark {
            t.text_tertiary
        } else if s.link {
            t.accent
        } else {
            ink.color
        };
        let weight = if s.bold && !run.mark {
            FontWeight(ink.weight.0.max(HEAVY.0))
        } else {
            ink.weight
        };
        let family = if code { fonts::mono() } else { ink.family };
        let struck = (s.strike || ink.strike) && !run.mark;
        runs.push(TextRun {
            len: part.len(),
            font: font(family, weight, s.italic && !run.mark),
            color: color.into(),
            background_color: code.then(|| t.bg_sunken.into()),
            underline: None,
            strikethrough: struck.then(|| StrikethroughStyle {
                thickness: px(1.),
                color: Some(color.into()),
            }),
        });
    }
    (shown, runs)
}

/// [`styled`], drawn.
pub fn words(text: &str, ink: Ink, marks: bool, t: &Tokens) -> StyledText {
    let (shown, runs) = styled(text, ink, marks, t);
    StyledText::new(SharedString::from(shown)).with_runs(runs)
}

/// One run of plain text in one ink.
fn plain(text: &str, ink: Ink) -> StyledText {
    // GPUI draws a tab as nothing: a fence's tabs read as four spaces.
    let text = text.replace('\t', "    ");
    let run = TextRun {
        len: text.len(),
        font: font(ink.family, ink.weight, false),
        color: ink.color.into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    StyledText::new(SharedString::from(text)).with_runs(vec![run])
}

/// A line's box: `size`/`line` (in lines) tall at the least, its words
/// wrapping inside.
fn row(size: f32, line: f32) -> gpui::Div {
    div()
        .w_full()
        .min_w_0()
        .min_h(fu(size * line))
        .text_size(fu(size))
        .line_height(fu(size * line))
}

/// DOC-041: one line of `doc` as it reads. `marks`: it's the caret's line,
/// whose marks show (and a blank one is whole, DOC-042).
pub fn line(doc: &str, line: &MdLine, marks: bool, t: &Tokens) -> AnyElement {
    let (lead, rest) = line.split(doc);
    let body = Ink::body(t);
    // The caret's line: its marks before its words, as text.
    let as_written = |ink: Ink| {
        row(TEXT, LINE)
            .when(!lead.is_empty(), |d| {
                d.child(plain(
                    lead,
                    Ink {
                        color: t.text_tertiary,
                        ..ink
                    },
                ))
            })
            .child(words(rest, ink, true, t))
            .into_any_element()
    };
    match line.kind {
        MdKind::Blank => div()
            .w_full()
            .h(fu(TEXT * LINE * if marks { 1.0 } else { BLANK }))
            .into_any_element(),
        MdKind::Heading(level) => {
            let (size, lh, above, weight) = heading_look(level);
            let ink = Ink { weight, ..body };
            let mut el = row(size, lh).mt(fu(above));
            if marks {
                el = el.flex().child(plain(
                    lead,
                    Ink {
                        color: t.text_tertiary,
                        ..ink
                    },
                ));
            }
            el.child(div().flex_1().min_w_0().child(words(rest, ink, marks, t)))
                .into_any_element()
        }
        MdKind::Bullet { .. } | MdKind::Task { .. } | MdKind::Numbered { .. } if marks => as_written(body),
        MdKind::Bullet { indent } => {
            let bullet = div()
                .absolute()
                .left(fu(BULLET_IN))
                .top_0()
                .text_color(t.text_secondary)
                .child("•");
            item(indent, bullet.into_any_element(), words(rest, body, false, t))
        }
        MdKind::Task { indent, done } => {
            let ink = if done {
                Ink {
                    color: t.text_tertiary,
                    strike: true,
                    ..body
                }
            } else {
                body
            };
            item(indent, task_box(done, t), words(rest, ink, false, t))
        }
        MdKind::Numbered { indent } => {
            // DOC-041: the number stays, in `text_secondary`.
            let number = div()
                .absolute()
                .left_0()
                .top_0()
                .text_color(t.text_secondary)
                .child(SharedString::from(lead.trim().to_owned()));
            item(indent, number.into_any_element(), words(rest, body, false, t))
        }
        MdKind::Quote => {
            let ink = Ink {
                color: t.text_secondary,
                ..body
            };
            let text = if marks {
                as_written(ink)
            } else {
                words(rest, ink, false, t).into_any_element()
            };
            row(TEXT, LINE)
                .flex()
                .child(div().flex_none().w(fu(2.)).bg(t.border_strong))
                .child(div().flex_1().min_w_0().pl(fu(QUOTE_IN - 2.)).child(text))
                .into_any_element()
        }
        MdKind::Fence => code_row(line.text(doc), t.text_tertiary, t),
        MdKind::Code => code_row(line.text(doc), t.text_primary, t),
        MdKind::Rule if !marks => row(TEXT, LINE)
            .flex()
            .items_center()
            .child(div().w_full().h(px(1.)).bg(t.separator))
            .into_any_element(),
        MdKind::Comment | MdKind::FrontMatter => row(COMMENT, LINE)
            .child(plain(line.text(doc), Ink::mono(t.text_tertiary)))
            .into_any_element(),
        MdKind::Table => row(CODE, LINE)
            .child(plain(line.text(doc), Ink::mono(t.text_primary)))
            .into_any_element(),
        MdKind::Rule | MdKind::Text => row(TEXT, LINE)
            .child(words(line.text(doc), body, marks, t))
            .into_any_element(),
    }
}

/// DOC-041: a list item, `indent` spaces in: its mark, then its words 22 in.
fn item(indent: usize, mark: AnyElement, words: StyledText) -> AnyElement {
    let left = item_indent(indent);
    row(TEXT, LINE)
        .relative()
        .pl(fu(left + ITEM_IN))
        .child(div().absolute().left(fu(left)).top_0().size_full().child(mark))
        .child(words)
        .into_any_element()
}

/// DOC-041: a task's box, with a white tick on the accent when it's done.
fn task_box(done: bool, t: &Tokens) -> AnyElement {
    div()
        .absolute()
        .left(fu((ITEM_IN - BOX) / 2.0 - 2.0))
        .top(fu((TEXT * LINE - BOX) / 2.0))
        .size(fu(BOX))
        .flex()
        .items_center()
        .justify_center()
        .rounded(fu(3.))
        .map(|d| {
            if done {
                d.bg(t.accent)
                    .child(icon(Icon::Check, 10., 3., t.text_on_accent).size(fu(10.)))
            } else {
                d.border(fu(1.5)).border_color(t.border_strong)
            }
        })
        .into_any_element()
}

/// DOC-041: a fence's line or a line in it, mono 13 on `bg_sunken`.
fn code_row(text: &str, color: Rgba, t: &Tokens) -> AnyElement {
    row(CODE, LINE)
        .px(fu(12.))
        .bg(t.bg_sunken)
        .child(plain(text, Ink::mono(color)))
        .into_any_element()
}

/// DOC-047: a line of the raw markdown: mono 13.5, marks and all, blank
/// lines whole.
pub fn raw_line(text: &str, t: &Tokens) -> AnyElement {
    row(RAW, LINE)
        .child(plain(text, Ink::mono(t.text_primary)))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str, marks: bool) -> String {
        let t = Tokens::LIGHT;
        styled(text, Ink::body(&t), marks, &t).0
    }

    #[test]
    fn doc_040_hides_marks_off_the_carets_line() {
        assert_eq!(shown("a **b** and [c](d)", false), "a b and c");
        assert_eq!(shown("a **b** and [c](d)", true), "a **b** and [c](d)");
    }

    #[test]
    fn doc_041_styles_words_by_their_marks() {
        let t = Tokens::LIGHT;
        let (_, runs) = styled("a **b** `c` [d](e) ~~f~~", Ink::body(&t), false, &t);
        let looks: Vec<(usize, f32, bool, bool, bool)> = runs
            .iter()
            .map(|r| {
                (
                    r.len,
                    r.font.weight.0,
                    r.background_color.is_some(),
                    r.color == t.accent.into(),
                    r.strikethrough.is_some(),
                )
            })
            .collect();
        assert_eq!(
            looks,
            vec![
                (2, 400.0, false, false, false),
                (1, 650.0, false, false, false),
                (1, 400.0, false, false, false),
                (1, 400.0, true, false, false),
                (1, 400.0, false, false, false),
                (1, 400.0, false, true, false),
                (1, 400.0, false, false, false),
                (1, 400.0, false, false, true),
            ]
        );
        assert_eq!(runs[3].font.family.as_ref(), fonts::mono(), "code is mono");
    }

    #[test]
    fn doc_041_headings_and_lists_sit_as_the_spec_says() {
        assert_eq!(heading_look(1), (26.0, 1.3, 0.0, FontWeight(650.0)));
        assert_eq!(heading_look(2), (18.0, 1.4, 8.0, FontWeight::SEMIBOLD));
        assert_eq!(heading_look(4).0, 16.0);
        assert_eq!(item_indent(0), 0.0);
        assert_eq!(item_indent(2), 22.0);
        assert_eq!(item_indent(5), 44.0);
    }
}
