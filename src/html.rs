use anyhow::Result;
use html_escape::{decode_html_entities, encode_double_quoted_attribute};
use lol_html::errors::RewritingError;
use lol_html::html_content::{ContentType, TextType};
use lol_html::{HtmlRewriter, Settings, doc_text, element, end_tag};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

pub struct Attrs(Vec<(String, String)>);

impl Attrs {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn classes(&self) -> impl Iterator<Item = &str> {
        self.get("class").unwrap_or_default().split_whitespace()
    }
}

pub struct Element {
    pub attrs: Attrs,
    pub outer: Range<usize>,
    pub inner: Range<usize>,
    pub closed: bool,
}

pub enum Event {
    Open(String),
    Close(String),
    Text(String),
}

pub fn select(html: &str, selector: &str) -> Vec<Element> {
    let found = Rc::new(RefCell::new(vec![]));
    let handler = element!(selector, |el| {
        let start = el.source_location().bytes();
        let open = el.can_have_content();
        let end = if open { html.len() } else { start.end };
        let i = found.borrow().len();
        found.borrow_mut().push(Element {
            attrs: attrs(el),
            outer: start.start..end,
            inner: start.end..end,
            closed: !open,
        });
        if open {
            let name = el.tag_name();
            let found = found.clone();
            el.on_end_tag(end_tag!(move |tag| {
                let at = tag.source_location().bytes();
                let element = &mut found.borrow_mut()[i];
                element.inner.end = at.start;
                element.closed = tag.name() == name;
                element.outer.end = if element.closed { at.end } else { at.start };
                Ok(())
            }))?;
        }
        Ok(())
    });
    infallible(rewrite(
        html,
        Settings::new().append_element_content_handler(handler),
        |_| {},
    ));
    found.take()
}

pub fn first(html: &str, selector: &str) -> Option<Element> {
    select(html, selector).into_iter().next()
}

pub fn set_attributes(
    html: &str,
    selector: &str,
    mut f: impl FnMut(&Attrs) -> Vec<(&'static str, String)>,
) -> Result<String> {
    let mut out = vec![];
    rewrite(
        html,
        Settings::new().append_element_content_handler(element!(selector, |el| {
            for (name, value) in f(&attrs(el)) {
                el.set_attribute(name, &value)?;
            }
            Ok(())
        })),
        |chunk| out.extend_from_slice(chunk),
    )?;
    Ok(utf8(out))
}

pub fn set_inner_html(html: &str, selector: &str, content: &str) -> String {
    let mut out = vec![];
    infallible(rewrite(
        html,
        Settings::new().append_element_content_handler(element!(selector, |el| {
            el.set_inner_content(content, ContentType::Html);
            Ok(())
        })),
        |chunk| out.extend_from_slice(chunk),
    ));
    utf8(out)
}

pub fn events(html: &str) -> Vec<Event> {
    let events = Rc::new(RefCell::new(vec![]));
    let mut text = String::new();
    infallible(rewrite(
        html,
        Settings::new()
            .append_element_content_handler(element!("*", |el| {
                let name = el.tag_name();
                events.borrow_mut().push(Event::Open(name.clone()));
                if el.can_have_content() {
                    let events = events.clone();
                    el.on_end_tag(end_tag!(move |_| {
                        events.borrow_mut().push(Event::Close(name.clone()));
                        Ok(())
                    }))?;
                }
                Ok(())
            }))
            .append_document_content_handler(doc_text!(|t| {
                if matches!(t.text_type(), TextType::Data | TextType::RCData) {
                    text.push_str(t.as_str());
                }
                if t.last_in_text_node() && !text.is_empty() {
                    events
                        .borrow_mut()
                        .push(Event::Text(decode(&std::mem::take(&mut text))));
                }
                Ok(())
            })),
        |_| {},
    ));
    events.take()
}

pub fn text(html: &str) -> String {
    let texts: Vec<String> = events(html)
        .into_iter()
        .filter_map(|event| match event {
            Event::Text(text) => Some(text),
            _ => None,
        })
        .collect();
    texts
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn escape(text: &str) -> String {
    encode_double_quoted_attribute(text).into_owned()
}

fn attrs(el: &lol_html::html_content::Element) -> Attrs {
    Attrs(
        el.attributes()
            .iter()
            .map(|a| (a.name(), decode(&a.value())))
            .collect(),
    )
}

fn rewrite(html: &str, settings: Settings, sink: impl FnMut(&[u8])) -> Result<(), RewritingError> {
    let mut rewriter = HtmlRewriter::new(settings.with_strict(false), sink);
    rewriter.write(html.as_bytes())?;
    rewriter.end()
}

fn infallible(result: Result<(), RewritingError>) {
    result.expect("handlers that cannot fail run without strict mode or a memory limit");
}

fn utf8(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).expect("lol_html writes UTF-8 for UTF-8 input")
}

fn decode(text: &str) -> String {
    decode_html_entities(text).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_and_raw_text_hide_tags() {
        let html = "<!-- <main id=\"slides\"></main> --><script>x = '</main><!--'</script><main id=\"slides\"><p>a</p></main>";
        let main = first(html, "main#slides").unwrap();
        assert!(main.closed);
        assert_eq!(&html[main.inner], "<p>a</p>");
        assert_eq!(select(html, "main").len(), 1);
    }

    #[test]
    fn end_tags_close_the_matching_element() {
        let html = "<aside class=\"notes\"><p>a<aside>b</aside></p></aside><p>c";
        let aside = first(html, "aside.notes").unwrap();
        assert_eq!(&html[aside.inner], "<p>a<aside>b</aside></p>");
        let last = select(html, "p").pop().unwrap();
        assert!(!last.closed);
        assert_eq!(&html[last.inner], "c");
    }

    #[test]
    fn parent_end_tags_close_implicitly() {
        let html = "<section><aside>\n<p>n</p>\n</section>";
        let aside = first(html, "aside").unwrap();
        assert!(!aside.closed);
        assert_eq!(&html[aside.outer], "<aside>\n<p>n</p>\n");
    }

    #[test]
    fn attributes_are_decoded_and_rewritten_in_place() {
        let html = "<img src=a%20b.png alt='x &amp; y &mdash; &#8212;'>\r\n<iframe src='a.html' title=a data-x = 1 ></iframe>";
        let img = first(html, "img").unwrap();
        assert_eq!(img.attrs.get("alt"), Some("x & y \u{2014} \u{2014}"));
        assert_eq!(img.attrs.get("src"), Some("a%20b.png"));
        let edited =
            set_attributes(html, "iframe", |_| vec![("title", "b \"c\"".to_string())]).unwrap();
        assert_eq!(
            edited,
            html.replace(
                "title=a data-x = 1 >",
                "title=\"b &quot;c&quot;\" data-x = 1>"
            )
        );
    }

    #[test]
    fn esi_tags_are_plain_markup() {
        let html = "<esi:include src=\"x\"/><p>a</p>";
        assert_eq!(set_attributes(html, "p", |_| vec![]).unwrap(), html);
    }

    #[test]
    fn text_skips_markup() {
        assert_eq!(text("A &amp; <!-- x --><b>B</b>"), "A & B");
        assert_eq!(text("Hello<br>World"), "Hello World");
        assert_eq!(text("A<span>B</span>\n C"), "A B C");
        assert_eq!(
            text("X&nbsp; Y &mdash; &#8212; &#38;"),
            "X Y \u{2014} \u{2014} &"
        );
        assert_eq!(text("<style>.a{}</style>A<script>b</script> C"), "A C");
    }

    #[test]
    fn events_follow_the_document() {
        let found: Vec<String> = events("<ul><li>a &amp; b<br></ul>")
            .into_iter()
            .map(|event| match event {
                Event::Open(name) => format!("+{name}"),
                Event::Close(name) => format!("-{name}"),
                Event::Text(text) => text,
            })
            .collect();
        assert_eq!(found, ["+ul", "+li", "a & b", "+br", "-li", "-ul"]);
    }
}
