// Copyright: Anki Software, LLC and contributors
// License: GNU AGPL, version 3 or later; http://www.gnu.org/licenses/agpl.html

use std::borrow::Cow;
use std::collections::HashMap;
use std::collections::HashSet;
use std::fmt::Write;
use std::sync::LazyLock;

use anki_proto::image_occlusion::get_image_occlusion_note_response::ImageOcclusion;
use anki_proto::image_occlusion::get_image_occlusion_note_response::ImageOcclusionShape;
use htmlescape::encode_attribute;
use itertools::Itertools;
use nom::bytes::complete::tag;
use nom::bytes::complete::take_while;
use nom::combinator::map;
use nom::IResult;
use nom::Parser;
use regex::Captures;
use regex::Regex;

use crate::image_occlusion::imageocclusion::get_image_cloze_data;
use crate::image_occlusion::imageocclusion::parse_image_cloze;
use crate::latex::contains_latex;
use crate::template::RenderContext;
use crate::text::strip_html_preserving_entities;

static CLOZE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)\{\{c[\d,]+::(.*?)(::.*?)?\}\}").unwrap());

static MATHJAX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?xsi)
            (\\[(\[])       # 1 = mathjax opening tag
            (.*?)           # 2 = inner content
            (\\[])])        # 3 = mathjax closing tag
           ",
    )
    .unwrap()
});

/// An elided cloze, as written by [reveal_cloze()], in a place where TeX could
/// read its opening bracket as the start of an optional argument.
static ELIDED_CLOZE_AS_ARGUMENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?x)
            (
                (?:\\begin\{[^{}]*\}|\\\\|\\sqrt)
                (?:\s|<[^>]*>)*
                <span\ class="cloze"\ data-cloze="[^"]*"\ data-ordinal="[^"]*">
            )
            \["#,
    )
    .unwrap()
});

mod mathjax_caps {
    pub const OPENING_TAG: usize = 1;
    pub const INNER_TEXT: usize = 2;
    pub const CLOSING_TAG: usize = 3;
}

#[derive(Debug)]
enum Token<'a> {
    // The parameter is the cloze number as is appears in the field content.
    OpenCloze(Vec<u16>),
    Text(&'a str),
    CloseCloze,
}

/// Tokenize string
fn tokenize(mut text: &str) -> impl Iterator<Item = Token<'_>> {
    fn open_cloze(text: &str) -> IResult<&str, Token<'_>> {
        // opening brackets and 'c'
        let (text, _opening_brackets_and_c) = tag("{{c")(text)?;
        // following comma-seperated numbers
        let (text, ordinals) = take_while(|c: char| c.is_ascii_digit() || c == ',')(text)?;
        let ordinals: Vec<u16> = ordinals
            .split(',')
            .filter_map(|s| s.parse().ok())
            .collect::<HashSet<_>>() // deduplicate
            .into_iter()
            .sorted() // set conversion can de-order
            .collect();
        if ordinals.is_empty() {
            return Err(nom::Err::Error(nom::error::make_error(
                text,
                nom::error::ErrorKind::Digit,
            )));
        }
        // ::
        let (text, _colons) = tag("::")(text)?;
        Ok((text, Token::OpenCloze(ordinals)))
    }

    fn close_cloze(text: &str) -> IResult<&str, Token<'_>> {
        map(tag("}}"), |_| Token::CloseCloze).parse(text)
    }

    /// Match a run of text until an open/close marker is encountered.
    fn normal_text<'a>(text: &'a str, state: &mut MathJaxState) -> (&'a str, Token<'a>) {
        let mut i = 0;
        while i < text.len() {
            let rest = &text[i..];
            if open_cloze(rest).is_ok() || (state.can_close_cloze() && close_cloze(rest).is_ok()) {
                break;
            }
            i += state
                .consume_delimiter(rest)
                .unwrap_or_else(|| rest.chars().next().map_or(1, char::len_utf8));
        }
        (&text[i..], Token::Text(&text[..i]))
    }

    let mut state = MathJaxState::default();
    std::iter::from_fn(move || {
        if text.is_empty() {
            return None;
        }
        let (remaining_text, token) = if let Ok((rest, token)) = open_cloze(text) {
            state.cloze_regions.push(state.region());
            (rest, token)
        } else if let (true, Ok((rest, token))) = (state.can_close_cloze(), close_cloze(text)) {
            state.cloze_regions.pop();
            (rest, token)
        } else {
            normal_text(text, &mut state)
        };
        text = remaining_text;
        Some(token)
    })
}

/// Tracks MathJax expressions during tokenizing, so that a `}}` inside an
/// expression doesn't end a cloze that was opened outside of it.
#[derive(Default)]
struct MathJaxState {
    /// The closing delimiter and id of the expression we're in, if any.
    current: Option<(&'static str, u32)>,
    next_id: u32,
    /// For each open cloze, the expression it was opened in.
    cloze_regions: Vec<Option<u32>>,
}

impl MathJaxState {
    fn region(&self) -> Option<u32> {
        self.current.map(|(_, id)| id)
    }

    /// Outside MathJax, `}}` always closes a cloze. Inside MathJax, it only
    /// closes a cloze opened in the same expression.
    fn can_close_cloze(&self) -> bool {
        match self.region() {
            None => true,
            Some(id) => self.cloze_regions.last() == Some(&Some(id)),
        }
    }

    /// If `text` starts with a MathJax delimiter, enter or exit the
    /// expression, and return the delimiter's length.
    fn consume_delimiter(&mut self, text: &str) -> Option<usize> {
        match self.current {
            None => {
                for (open, close) in [(r"\(", r"\)"), (r"\[", r"\]")] {
                    // An unterminated delimiter is treated as plain text, so
                    // that it can't swallow the cloze's closing marker.
                    if text
                        .strip_prefix(open)
                        .is_some_and(|rest| rest.contains(close))
                    {
                        self.current = Some((close, self.next_id));
                        self.next_id += 1;
                        return Some(open.len());
                    }
                }
                None
            }
            Some((close, _)) => text.starts_with(close).then(|| {
                self.current = None;
                close.len()
            }),
        }
    }
}

#[derive(Debug)]
enum TextOrCloze<'a> {
    Text(&'a str),
    Cloze(ExtractedCloze<'a>),
}

#[derive(Debug)]
struct ExtractedCloze<'a> {
    // `ordinal` is the cloze number as is appears in the field content.
    ordinals: Vec<u16>,
    nodes: Vec<TextOrCloze<'a>>,
    hint: Option<&'a str>,
}

/// Generate a string representation of the ordinals for HTML
fn ordinals_str(ordinals: &[u16]) -> String {
    ordinals
        .iter()
        .map(|o| o.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

impl ExtractedCloze<'_> {
    /// Return the cloze's hint, or "..." if none was provided.
    fn hint(&self) -> &str {
        self.hint.unwrap_or("...")
    }

    fn clozed_text(&self) -> Cow<'_, str> {
        // happy efficient path?
        if self.nodes.len() == 1 {
            if let TextOrCloze::Text(text) = self.nodes.last().unwrap() {
                return (*text).into();
            }
        }

        let mut buf = String::new();
        for node in &self.nodes {
            match node {
                TextOrCloze::Text(text) => buf.push_str(text),
                TextOrCloze::Cloze(cloze) => buf.push_str(&cloze.clozed_text()),
            }
        }

        buf.into()
    }

    /// Checks if this cloze is active for a given ordinal
    fn contains_ordinal(&self, ordinal: u16) -> bool {
        self.ordinals.contains(&ordinal)
    }

    /// If cloze starts with image-occlusion:, return the text following that.
    fn image_occlusion(&self) -> Option<&str> {
        let TextOrCloze::Text(text) = self.nodes.first()? else {
            return None;
        };
        text.strip_prefix("image-occlusion:")
    }
}

fn parse_text_with_clozes(text: &str) -> Vec<TextOrCloze<'_>> {
    let mut open_clozes: Vec<ExtractedCloze> = vec![];
    let mut output = vec![];
    for token in tokenize(text) {
        match token {
            Token::OpenCloze(ordinals) => {
                if open_clozes.len() < 10 {
                    open_clozes.push(ExtractedCloze {
                        ordinals,
                        nodes: Vec::with_capacity(1), // common case
                        hint: None,
                    })
                }
            }
            Token::Text(mut text) => {
                if let Some(cloze) = open_clozes.last_mut() {
                    if !text.starts_with("image-occlusion:") {
                        // extract hint if found
                        if let Some((head, tail)) = text.split_once("::") {
                            text = head;
                            cloze.hint = Some(tail);
                        }
                    }
                    cloze.nodes.push(TextOrCloze::Text(text));
                } else {
                    output.push(TextOrCloze::Text(text));
                }
            }
            Token::CloseCloze => {
                // take the currently active cloze
                if let Some(cloze) = open_clozes.pop() {
                    let target = if let Some(outer_cloze) = open_clozes.last_mut() {
                        // and place it into the cloze layer above
                        &mut outer_cloze.nodes
                    } else {
                        // or the top level if no other clozes active
                        &mut output
                    };
                    target.push(TextOrCloze::Cloze(cloze));
                } else {
                    // closing marker outside of any clozes
                    output.push(TextOrCloze::Text("}}"))
                }
            }
        }
    }
    output
}

fn reveal_cloze_text_in_nodes(
    node: &TextOrCloze,
    cloze_ord: u16,
    question: bool,
    output: &mut Vec<String>,
) {
    if let TextOrCloze::Cloze(cloze) = node {
        if cloze.contains_ordinal(cloze_ord) {
            if question {
                output.push(cloze.hint().into())
            } else {
                output.push(cloze.clozed_text().into())
            }
        }
        for node in &cloze.nodes {
            reveal_cloze_text_in_nodes(node, cloze_ord, question, output);
        }
    }
}

fn reveal_cloze(
    cloze: &ExtractedCloze,
    cloze_ord: u16,
    question: bool,
    active_cloze_found_in_text: &mut bool,
    buf: &mut String,
) {
    let active = cloze.contains_ordinal(cloze_ord);
    *active_cloze_found_in_text |= active;

    if let Some(image_occlusion_text) = cloze.image_occlusion() {
        buf.push_str(&render_image_occlusion(
            image_occlusion_text,
            question,
            active,
            &cloze.ordinals,
        ));
        return;
    }
    match (question, active) {
        (true, true) => {
            // question side with active cloze; all inner content is elided
            let mut content_buf = String::new();
            for node in &cloze.nodes {
                match node {
                    TextOrCloze::Text(text) => content_buf.push_str(text),
                    TextOrCloze::Cloze(cloze) => reveal_cloze(
                        cloze,
                        cloze_ord,
                        question,
                        active_cloze_found_in_text,
                        &mut content_buf,
                    ),
                }
            }
            write!(
                buf,
                r#"<span class="cloze" data-cloze="{}" data-ordinal="{}">[{}]</span>"#,
                encode_attribute(&content_buf),
                ordinals_str(&cloze.ordinals),
                cloze.hint()
            )
            .unwrap();
        }
        (false, true) => {
            write!(
                buf,
                r#"<span class="cloze" data-ordinal="{}">"#,
                ordinals_str(&cloze.ordinals)
            )
            .unwrap();
            for node in &cloze.nodes {
                match node {
                    TextOrCloze::Text(text) => buf.push_str(text),
                    TextOrCloze::Cloze(cloze) => {
                        reveal_cloze(cloze, cloze_ord, question, active_cloze_found_in_text, buf)
                    }
                }
            }
            buf.push_str("</span>");
        }
        (_, false) => {
            // question or answer side inactive cloze; text shown, children may be active
            write!(
                buf,
                r#"<span class="cloze-inactive" data-ordinal="{}">"#,
                ordinals_str(&cloze.ordinals)
            )
            .unwrap();
            for node in &cloze.nodes {
                match node {
                    TextOrCloze::Text(text) => buf.push_str(text),
                    TextOrCloze::Cloze(cloze) => {
                        reveal_cloze(cloze, cloze_ord, question, active_cloze_found_in_text, buf)
                    }
                }
            }
            buf.push_str("</span>")
        }
    }
}

fn render_image_occlusion(
    text: &str,
    question_side: bool,
    active: bool,
    ordinals: &[u16],
) -> String {
    if (question_side && active) || ordinals.contains(&0) {
        format!(
            r#"<div class="cloze" data-ordinal="{}" {}></div>"#,
            ordinals_str(ordinals),
            get_image_cloze_data(text)
        )
    } else if !active {
        format!(
            r#"<div class="cloze-inactive" data-ordinal="{}" {}></div>"#,
            ordinals_str(ordinals),
            get_image_cloze_data(text)
        )
    } else if !question_side && active {
        format!(
            r#"<div class="cloze-highlight" data-ordinal="{}" {}></div>"#,
            ordinals_str(ordinals),
            get_image_cloze_data(text)
        )
    } else {
        "".into()
    }
}

pub fn parse_image_occlusions(text: &str) -> Vec<ImageOcclusion> {
    let mut occlusions: HashMap<u16, Vec<ImageOcclusionShape>> = HashMap::new();
    for node in parse_text_with_clozes(text) {
        if let TextOrCloze::Cloze(cloze) = node {
            if cloze.image_occlusion().is_some() {
                if let Some(shape) = parse_image_cloze(cloze.image_occlusion().unwrap()) {
                    // Associate this occlusion with all ordinals in this cloze
                    for &ordinal in &cloze.ordinals {
                        occlusions.entry(ordinal).or_default().push(shape.clone());
                    }
                }
            }
        }
    }

    occlusions
        .iter()
        .map(|(k, v)| ImageOcclusion {
            ordinal: *k as u32,
            shapes: v.to_vec(),
        })
        .collect()
}

pub fn reveal_cloze_text(text: &str, cloze_ord: u16, question: bool) -> Cow<'_, str> {
    let mut buf = String::new();
    let mut active_cloze_found_in_text = false;
    for node in &parse_text_with_clozes(text) {
        match node {
            // top-level text is indiscriminately added
            TextOrCloze::Text(text) => buf.push_str(text),
            TextOrCloze::Cloze(cloze) => reveal_cloze(
                cloze,
                cloze_ord,
                question,
                &mut active_cloze_found_in_text,
                &mut buf,
            ),
        }
    }
    if active_cloze_found_in_text {
        buf.into()
    } else {
        Cow::from("")
    }
}

pub fn reveal_cloze_text_only(text: &str, cloze_ord: u16, question: bool) -> Cow<'_, str> {
    let mut output = Vec::new();
    for node in &parse_text_with_clozes(text) {
        reveal_cloze_text_in_nodes(node, cloze_ord, question, &mut output);
    }
    output.join(", ").into()
}

pub fn extract_cloze_for_typing(text: &str, cloze_ord: u16) -> Cow<'_, str> {
    let mut output = Vec::new();
    for node in &parse_text_with_clozes(text) {
        reveal_cloze_text_in_nodes(node, cloze_ord, false, &mut output);
    }
    if output.is_empty() {
        "".into()
    } else if output.iter().min() == output.iter().max() {
        // If all matches are identical text, they get collapsed into a single entry
        output.pop().unwrap().into()
    } else {
        output.join(", ").into()
    }
}

/// If text contains any LaTeX tags, render the front and back
/// of each cloze deletion so that LaTeX can be generated. If
/// no LaTeX is found, returns an empty string.
pub fn expand_clozes_to_reveal_latex(text: &str) -> String {
    if !contains_latex(text) {
        return "".into();
    }
    let ords = cloze_numbers_in_string(text);
    let mut buf = String::new();
    for ord in ords {
        buf += reveal_cloze_text(text, ord, true).as_ref();
        buf += reveal_cloze_text(text, ord, false).as_ref();
    }

    buf
}

// Whether `text` contains any cloze number above 0
pub(crate) fn contains_cloze(text: &str) -> bool {
    parse_text_with_clozes(text)
        .iter()
        .any(|node| matches!(node, TextOrCloze::Cloze(e) if e.ordinals.iter().any(|&o| o != 0)))
}

/// Returns the set of cloze number as they appear in the fields's content.
pub fn cloze_numbers_in_string(html: &str) -> HashSet<u16> {
    let mut set = HashSet::with_capacity(4);
    add_cloze_numbers_in_string(html, &mut set);
    set
}

fn add_cloze_numbers_in_text_with_clozes(nodes: &[TextOrCloze], set: &mut HashSet<u16>) {
    for node in nodes {
        if let TextOrCloze::Cloze(cloze) = node {
            for &ordinal in &cloze.ordinals {
                if ordinal != 0 {
                    set.insert(ordinal);
                }
            }
            add_cloze_numbers_in_text_with_clozes(&cloze.nodes, set);
        }
    }
}

/// Add to `set` the cloze numbers as they appear in `field`.
#[allow(clippy::implicit_hasher)]
pub fn add_cloze_numbers_in_string(field: &str, set: &mut HashSet<u16>) {
    add_cloze_numbers_in_text_with_clozes(&parse_text_with_clozes(field), set)
}

/// The set of cloze numbers as they appear in any of the fields from `fields`.
pub fn cloze_number_in_fields(fields: impl IntoIterator<Item: AsRef<str>>) -> HashSet<u16> {
    let mut set = HashSet::with_capacity(4);
    for field in fields {
        add_cloze_numbers_in_string(field.as_ref(), &mut set);
    }
    set
}

pub(crate) fn strip_clozes(text: &str) -> Cow<'_, str> {
    CLOZE.replace_all(text, "$1")
}

fn strip_html_inside_mathjax(text: &str) -> Cow<'_, str> {
    MATHJAX.replace_all(text, |caps: &Captures| -> String {
        // The braces are only added where they are needed, as they would be
        // shown inside of \text{}.
        let inner_text = ELIDED_CLOZE_AS_ARGUMENT.replace_all(
            caps.get(mathjax_caps::INNER_TEXT).unwrap().as_str(),
            "$1{[}",
        );
        format!(
            "{}{}{}",
            caps.get(mathjax_caps::OPENING_TAG).unwrap().as_str(),
            strip_html_preserving_entities(&inner_text).as_ref(),
            caps.get(mathjax_caps::CLOSING_TAG).unwrap().as_str()
        )
    })
}

pub(crate) fn cloze_filter<'a>(text: &'a str, context: &RenderContext) -> Cow<'a, str> {
    strip_html_inside_mathjax(
        reveal_cloze_text(text, context.card_ord + 1, context.frontside.is_none()).as_ref(),
    )
    .into_owned()
    .into()
}

pub(crate) fn cloze_only_filter<'a>(text: &'a str, context: &RenderContext) -> Cow<'a, str> {
    reveal_cloze_text_only(text, context.card_ord + 1, context.frontside.is_none())
}

#[cfg(test)]
mod test {
    use std::collections::HashSet;

    use anki_proto::image_occlusion::get_image_occlusion_note_response::ImageOcclusionProperty;

    use super::*;
    use crate::text::strip_html;

    #[test]
    fn cloze() {
        assert_eq!(
            cloze_numbers_in_string("test"),
            vec![].into_iter().collect::<HashSet<u16>>()
        );
        assert_eq!(
            cloze_numbers_in_string("{{c2::te}}{{c1::s}}t{{"),
            vec![1, 2].into_iter().collect::<HashSet<u16>>()
        );
        assert_eq!(
            cloze_numbers_in_string("{{c0::te}}s{{c2::t}}s"),
            vec![2].into_iter().collect::<HashSet<u16>>()
        );

        assert_eq!(
            expand_clozes_to_reveal_latex("{{c1::foo}} {{c2::bar::baz}}"),
            "".to_string()
        );

        let expanded = expand_clozes_to_reveal_latex("[latex]{{c1::foo}} {{c2::bar::baz}}[/latex]");
        let expanded = strip_html(expanded.as_ref());
        assert!(expanded.contains("foo [baz]"));
        assert!(expanded.contains("[...] bar"));
        assert!(expanded.contains("foo bar"));
    }

    #[test]
    fn cloze_only() {
        assert_eq!(reveal_cloze_text_only("foo", 1, true), "");
        assert_eq!(reveal_cloze_text_only("foo {{c1::bar}}", 1, true), "...");
        assert_eq!(
            reveal_cloze_text_only("foo {{c1::bar::baz}}", 1, true),
            "baz"
        );
        assert_eq!(reveal_cloze_text_only("foo {{c1::bar}}", 1, false), "bar");
        assert_eq!(reveal_cloze_text_only("foo {{c1::bar}}", 2, false), "");
        assert_eq!(
            reveal_cloze_text_only("{{c1::foo}} {{c1::bar}}", 1, false),
            "foo, bar"
        );
    }

    #[test]
    fn clozes_for_typing() {
        assert_eq!(extract_cloze_for_typing("{{c2::foo}}", 1), "");
        assert_eq!(
            extract_cloze_for_typing("{{c1::foo}} {{c1::bar}} {{c1::foo}}", 1),
            "foo, bar, foo"
        );
        assert_eq!(
            extract_cloze_for_typing("{{c1::foo}} {{c1::foo}} {{c1::foo}}", 1),
            "foo"
        );
    }

    #[test]
    fn nested_cloze_plain_text() {
        assert_eq!(
            strip_html(reveal_cloze_text("foo {{c1::bar {{c2::baz}}}}", 1, true).as_ref()),
            "foo [...]"
        );
        assert_eq!(
            strip_html(reveal_cloze_text("foo {{c1::bar {{c2::baz}}}}", 1, false).as_ref()),
            "foo bar baz"
        );
        assert_eq!(
            strip_html(reveal_cloze_text("foo {{c1::bar {{c2::baz}}::qux}}", 2, true).as_ref()),
            "foo bar [...]"
        );
        assert_eq!(
            strip_html(reveal_cloze_text("foo {{c1::bar {{c2::baz}}::qux}}", 2, false).as_ref()),
            "foo bar baz"
        );
        assert_eq!(
            strip_html(reveal_cloze_text("foo {{c1::bar {{c2::baz}}::qux}}", 1, true).as_ref()),
            "foo [qux]"
        );
        assert_eq!(
            strip_html(reveal_cloze_text("foo {{c1::bar {{c2::baz}}::qux}}", 1, false).as_ref()),
            "foo bar baz"
        );
    }

    #[test]
    fn nested_cloze_html() {
        assert_eq!(
            cloze_numbers_in_string("{{c2::te{{c1::s}}}}t{{"),
            vec![1, 2].into_iter().collect::<HashSet<u16>>()
        );
        assert_eq!(
            reveal_cloze_text("foo {{c1::bar {{c2::baz}}}}", 1, true),
            format!(
                r#"foo <span class="cloze" data-cloze="{}" data-ordinal="1">[...]</span>"#,
                htmlescape::encode_attribute(
                    r#"bar <span class="cloze-inactive" data-ordinal="2">baz</span>"#
                )
            )
        );
        assert_eq!(
            reveal_cloze_text("foo {{c1::bar {{c2::baz}}}}", 1, false),
            r#"foo <span class="cloze" data-ordinal="1">bar <span class="cloze-inactive" data-ordinal="2">baz</span></span>"#
        );
        assert_eq!(
            reveal_cloze_text("foo {{c1::bar {{c2::baz}}::qux}}", 2, true),
            r#"foo <span class="cloze-inactive" data-ordinal="1">bar <span class="cloze" data-cloze="baz" data-ordinal="2">[...]</span></span>"#
        );
        assert_eq!(
            reveal_cloze_text("foo {{c1::bar {{c2::baz}}::qux}}", 2, false),
            r#"foo <span class="cloze-inactive" data-ordinal="1">bar <span class="cloze" data-ordinal="2">baz</span></span>"#
        );
        assert_eq!(
            reveal_cloze_text("foo {{c1::bar {{c2::baz}}::qux}}", 1, true),
            format!(
                r#"foo <span class="cloze" data-cloze="{}" data-ordinal="1">[qux]</span>"#,
                htmlescape::encode_attribute(
                    r#"bar <span class="cloze-inactive" data-ordinal="2">baz</span>"#
                )
            )
        );
        assert_eq!(
            reveal_cloze_text("foo {{c1::bar {{c2::baz}}::qux}}", 1, false),
            r#"foo <span class="cloze" data-ordinal="1">bar <span class="cloze-inactive" data-ordinal="2">baz</span></span>"#
        );
    }

    #[test]
    fn strip_clozes_regex() {
        assert_eq!(
            strip_clozes(
                r#"The {{c1::moon::🌛}} {{c2::orbits::this hint has "::" in it}} the {{c3::🌏}}."#
            ),
            "The moon orbits the 🌏."
        );
    }

    #[test]
    fn mathjax_html() {
        // escaped angle brackets should be preserved
        assert_eq!(
            strip_html_inside_mathjax(r"\(<foo>&lt;&gt;</foo>\)"),
            r"\(&lt;&gt;\)"
        );
    }

    #[test]
    fn elided_cloze_inside_mathjax_is_not_an_optional_argument() {
        let render = |text, question| {
            strip_html(&strip_html_inside_mathjax(&reveal_cloze_text(
                text, 1, question,
            )))
            .into_owned()
        };

        let text = r"\[\begin{aligned} {{c1::a}} &= b \end{aligned}\]";
        assert_eq!(
            render(text, true),
            r"\[\begin{aligned} {[}...] &= b \end{aligned}\]"
        );
        assert_eq!(
            render(text, false),
            r"\[\begin{aligned} a &= b \end{aligned}\]"
        );

        // hints, and quotes in the hidden text
        assert_eq!(
            render(r#"\(\sqrt {{c1::\text{"a"}::hint}}\)"#, true),
            r"\(\sqrt {[}hint]\)"
        );
        // after a line break, and with HTML in between
        assert_eq!(
            render(
                r"\[\begin{gathered}<br>{{c1::a}} \\ <b>{{c1::b}}</b> \end{gathered}\]",
                true
            ),
            r"\[\begin{gathered}{[}...] \\ {[}...] \end{gathered}\]"
        );
        // the braces would be shown inside of \text{}, and break \left
        assert_eq!(
            render(
                r"\(\frac{\text{ {{c1::mass}} }}{V} \left{{c1::(}} x \right)\)",
                true
            ),
            r"\(\frac{\text{ [...] }}{V} \left[...] x \right)\)"
        );
        // brackets typed by the user, and clozes outside of MathJax, are kept
        assert_eq!(
            render(r"{{c1::a}} \(\sqrt[3]{x} {{c2::[b]}}\)", true),
            r"[...] \(\sqrt[3]{x} [b]\)"
        );
    }

    #[test]
    fn cloze_with_mathjax_braces() {
        let text = r"{{c1:: \( \frac{1}{\sqrt{\pi}} \) }}";
        assert_eq!(
            strip_html(reveal_cloze_text(text, 1, true).as_ref()),
            "[...]"
        );
        assert_eq!(
            strip_html(reveal_cloze_text(text, 1, false).as_ref()),
            r" \( \frac{1}{\sqrt{\pi}} \) "
        );
    }

    #[test]
    fn cloze_with_mathjax_square_brackets() {
        let text = r"{{c1:: \[ \frac{1}{\sqrt{\pi}} \] }}";
        assert_eq!(
            strip_html(reveal_cloze_text(text, 1, true).as_ref()),
            "[...]"
        );
        assert_eq!(
            strip_html(reveal_cloze_text(text, 1, false).as_ref()),
            r" \[ \frac{1}{\sqrt{\pi}} \] "
        );
    }

    #[test]
    fn cloze_with_multiple_mathjax_expressions() {
        let text = r"{{c1:: \(\pi\) and \(\sqrt{2}\) }}";
        assert_eq!(
            strip_html(reveal_cloze_text(text, 1, true).as_ref()),
            "[...]"
        );
        assert_eq!(
            strip_html(reveal_cloze_text(text, 1, false).as_ref()),
            r" \(\pi\) and \(\sqrt{2}\) "
        );
    }

    #[test]
    fn cloze_with_unterminated_mathjax() {
        for (text, answer) in [
            (r"{{c1::foo \( bar}} baz", r"foo \( bar baz"),
            (r"{{c1::foo \[ bar}} baz", r"foo \[ bar baz"),
        ] {
            assert_eq!(
                strip_html(reveal_cloze_text(text, 1, true).as_ref()),
                "[...] baz"
            );
            assert_eq!(
                strip_html(reveal_cloze_text(text, 1, false).as_ref()),
                answer
            );
            assert_eq!(cloze_numbers_in_string(text), HashSet::from([1]));
        }
    }

    #[test]
    fn cloze_with_mismatched_mathjax_delimiters() {
        let text = r"{{c1::\( a \]}} b";
        assert_eq!(
            strip_html(reveal_cloze_text(text, 1, false).as_ref()),
            r"\( a \] b"
        );
    }

    #[test]
    fn nested_cloze_inside_mathjax_does_not_reset_mathjax_state() {
        let text = r"{{c1::\( a {{c2::b}} \frac{1}{\sqrt{2}} \)}} c";
        assert_eq!(
            strip_html(reveal_cloze_text(text, 1, true).as_ref()),
            "[...] c"
        );
        assert_eq!(
            strip_html(reveal_cloze_text(text, 1, false).as_ref()),
            r"\( a b \frac{1}{\sqrt{2}} \) c"
        );
        assert_eq!(
            strip_html(reveal_cloze_text(text, 2, false).as_ref()),
            r"\( a b \frac{1}{\sqrt{2}} \) c"
        );
        assert_eq!(cloze_numbers_in_string(text), HashSet::from([1, 2]));
    }

    #[test]
    fn clozes_opened_inside_mathjax_close_inside_it() {
        let text = r"\(x = {{c1::a}} + {{c2::\frac{1}{2} }}\)";
        assert_eq!(
            strip_html(reveal_cloze_text(text, 1, false).as_ref()),
            r"\(x = a + \frac{1}{2} \)"
        );
        assert_eq!(
            strip_html(reveal_cloze_text(text, 2, false).as_ref()),
            r"\(x = a + \frac{1}{2} \)"
        );
    }

    #[test]
    fn cloze_opened_inside_mathjax_can_close_after_it() {
        let text = r"\(a {{c1::b\) c}} d";
        assert_eq!(
            strip_html(reveal_cloze_text(text, 1, false).as_ref()),
            r"\(a b\) c d"
        );
    }

    #[test]
    fn braces_in_mathjax_outside_clozes_are_text() {
        let text = r"\(\sqrt{\pi}}\) {{c1::a}}";
        assert_eq!(
            strip_html(reveal_cloze_text(text, 1, false).as_ref()),
            r"\(\sqrt{\pi}}\) a"
        );
    }

    #[test]
    fn non_latin() {
        assert!(cloze_numbers_in_string("öaöaöööaö").is_empty());
    }

    #[test]
    fn image_cloze() {
        assert_eq!(
            reveal_cloze_text(
                "{{c1::image-occlusion:rect:left=10.0:top=20:width=30:height=10}}",
                1,
                true
            ),
            r#"<div class="cloze" data-ordinal="1" data-shape="rect" data-left="10.0" data-top="20" data-width="30" data-height="10" ></div>"#.to_string()
        );
    }

    #[test]
    fn multi_card_card_generation() {
        let text = "{{c1,2,3::multi}}";
        assert_eq!(
            cloze_number_in_fields(vec![text]),
            vec![1, 2, 3].into_iter().collect::<HashSet<u16>>()
        );
    }

    #[test]
    fn multi_card_cloze_basic() {
        let text = "{{c1,2::shared}} word and {{c1::first}} vs {{c2::second}}";

        assert_eq!(
            strip_html(&reveal_cloze_text(text, 1, true)).as_ref(),
            "[...] word and [...] vs second"
        );
        assert_eq!(
            strip_html(&reveal_cloze_text(text, 2, true)).as_ref(),
            "[...] word and first vs [...]"
        );
        assert_eq!(
            strip_html(&reveal_cloze_text(text, 1, false)).as_ref(),
            "shared word and first vs second"
        );
        assert_eq!(
            strip_html(&reveal_cloze_text(text, 2, false)).as_ref(),
            "shared word and first vs second"
        );
        assert_eq!(
            cloze_numbers_in_string(text),
            vec![1, 2].into_iter().collect::<HashSet<u16>>()
        );
    }

    #[test]
    fn multi_card_cloze_html_attributes() {
        let text = "{{c1,2,3::multi}}";

        let card1_html = reveal_cloze_text(text, 1, true);
        assert!(card1_html.contains(r#"data-ordinal="1,2,3""#));

        let card2_html = reveal_cloze_text(text, 2, true);
        assert!(card2_html.contains(r#"data-ordinal="1,2,3""#));

        let card3_html = reveal_cloze_text(text, 3, true);
        assert!(card3_html.contains(r#"data-ordinal="1,2,3""#));
    }

    #[test]
    fn multi_card_cloze_with_hints() {
        let text = "{{c1,2::answer::hint}}";

        assert_eq!(
            strip_html(&reveal_cloze_text(text, 1, true)).as_ref(),
            "[hint]"
        );
        assert_eq!(
            strip_html(&reveal_cloze_text(text, 2, true)).as_ref(),
            "[hint]"
        );

        assert_eq!(
            strip_html(&reveal_cloze_text(text, 1, false)).as_ref(),
            "answer"
        );
        assert_eq!(
            strip_html(&reveal_cloze_text(text, 2, false)).as_ref(),
            "answer"
        );
    }

    #[test]
    fn multi_card_cloze_edge_cases() {
        assert_eq!(
            cloze_numbers_in_string("{{c1,1,2::test}}"),
            vec![1, 2].into_iter().collect::<HashSet<u16>>()
        );

        assert_eq!(
            cloze_numbers_in_string("{{c0,1,2::test}}"),
            vec![1, 2].into_iter().collect::<HashSet<u16>>()
        );

        assert_eq!(
            cloze_numbers_in_string("{{c1,,3::test}}"),
            vec![1, 3].into_iter().collect::<HashSet<u16>>()
        );
    }

    #[test]
    fn multi_card_cloze_only_filter() {
        let text = "{{c1,2::shared}} and {{c1::first}} vs {{c2::second}}";

        assert_eq!(reveal_cloze_text_only(text, 1, true), "..., ...");
        assert_eq!(reveal_cloze_text_only(text, 2, true), "..., ...");
        assert_eq!(reveal_cloze_text_only(text, 1, false), "shared, first");
        assert_eq!(reveal_cloze_text_only(text, 2, false), "shared, second");
    }

    #[test]
    fn multi_card_nested_cloze() {
        let text = "{{c1,2::outer {{c3::inner}}}}";

        assert_eq!(
            strip_html(&reveal_cloze_text(text, 1, true)).as_ref(),
            "[...]"
        );

        assert_eq!(
            strip_html(&reveal_cloze_text(text, 2, true)).as_ref(),
            "[...]"
        );

        assert_eq!(
            strip_html(&reveal_cloze_text(text, 3, true)).as_ref(),
            "outer [...]"
        );

        assert_eq!(
            cloze_numbers_in_string(text),
            vec![1, 2, 3].into_iter().collect::<HashSet<u16>>()
        );
    }

    #[test]
    fn nested_parent_child_card_same_cloze() {
        let text = "{{c1::outer {{c1::inner}}}}";

        assert_eq!(
            strip_html(&reveal_cloze_text(text, 1, true)).as_ref(),
            "[...]"
        );

        assert_eq!(
            cloze_numbers_in_string(text),
            vec![1].into_iter().collect::<HashSet<u16>>()
        );
    }

    #[test]
    fn multi_card_image_occlusion() {
        let text = "{{c1,2::image-occlusion:rect:left=10:top=20:width=30:height=40}}";

        let occlusions = parse_image_occlusions(text);
        assert_eq!(occlusions.len(), 2);
        assert!(occlusions.iter().any(|o| o.ordinal == 1));
        assert!(occlusions.iter().any(|o| o.ordinal == 2));

        let card1_html = reveal_cloze_text(text, 1, true);
        assert!(card1_html.contains(r#"data-ordinal="1,2""#));

        let card2_html = reveal_cloze_text(text, 2, true);
        assert!(card2_html.contains(r#"data-ordinal="1,2""#));
    }

    #[test]
    fn image_occlusion_with_funny_text() {
        let text =
            r#"{{c1::image-occlusion:text:left=10:top=20:text=\:l\\ol\::width=30:height=40}}"#;
        let occlusions = parse_image_occlusions(text);
        assert_eq!(occlusions.len(), 1);
        let text = occlusions.first().unwrap().shapes.first().unwrap();
        assert_eq!(text.shape, "text");
        assert_eq!(text.properties.len(), 5);
        assert!(text.properties.contains(&ImageOcclusionProperty {
            name: "text".into(),
            value: r#":l\ol:"#.into()
        }));
        assert!(text.properties.contains(&ImageOcclusionProperty {
            name: "width".into(),
            value: "30".into()
        }));
    }
}
