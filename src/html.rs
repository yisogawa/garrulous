use html_escape::decode_html_entities;
use lol_html::html_content::{ContentType, Element as Tag};
use lol_html::{HandlerResult, HtmlRewriter, Settings, doc_text, element, end_tag};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

const BREAKS: &str = "p, div, li, h1, h2, h3, h4, h5, h6, ul, ol";

pub struct Element {
    attrs: Vec<(String, String)>,
    pub outer: Range<usize>,
    pub inner: Range<usize>,
    pub closed: bool,
}

impl Element {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn classes(&self) -> impl Iterator<Item = &str> {
        self.attr("class").unwrap_or_default().split_whitespace()
    }
}

pub fn attr(tag: &Tag, name: &str) -> Option<String> {
    tag.get_attribute(name).map(|value| decode(&value))
}

pub fn select(html: &str, selector: &str) -> Vec<Element> {
    let found = Rc::new(RefCell::new(vec![]));
    let handler = element!(selector, |el| {
        let start = el.source_location().bytes();
        let open = el.can_have_content();
        let end = if open { html.len() } else { start.end };
        let i = found.borrow().len();
        found.borrow_mut().push(Element {
            attrs: el
                .attributes()
                .iter()
                .map(|a| (a.name(), decode(&a.value())))
                .collect(),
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
    rewrite(
        html,
        Settings::new().append_element_content_handler(handler),
        |_| {},
    );
    found.take()
}

pub fn first(html: &str, selector: &str) -> Option<Element> {
    select(html, selector).into_iter().next()
}

pub fn edit(html: &str, selector: &str, mut f: impl FnMut(&mut Tag) -> HandlerResult) -> String {
    let mut out = vec![];
    rewrite(
        html,
        Settings::new().append_element_content_handler(element!(selector, |el| f(el))),
        |chunk| out.extend_from_slice(chunk),
    );
    String::from_utf8(out).expect("lol_html writes UTF-8 for UTF-8 input")
}

pub fn set_inner_html(html: &str, selector: &str, content: &str) -> String {
    edit(html, selector, |el| {
        el.set_inner_content(content, ContentType::Html);
        Ok(())
    })
}

pub fn text(html: &str) -> String {
    let mut text = String::new();
    rewrite(
        html,
        Settings::new().append_document_content_handler(doc_text!(|t| {
            text.push_str(t.as_str());
            if t.last_in_text_node() {
                text.push(' ');
            }
            Ok(())
        })),
        |_| {},
    );
    decode(&text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn lines(html: &str) -> String {
    let text = Rc::new(RefCell::new(String::new()));
    rewrite(
        html,
        Settings::new()
            .append_element_content_handler(element!("li", |_| {
                text.borrow_mut().push_str("- ");
                Ok(())
            }))
            .append_element_content_handler(element!("br", |_| {
                text.borrow_mut().push('\n');
                Ok(())
            }))
            .append_element_content_handler(element!(BREAKS, |el| {
                let text = text.clone();
                el.on_end_tag(end_tag!(move |_| {
                    text.borrow_mut().push('\n');
                    Ok(())
                }))
            }))
            .append_document_content_handler(doc_text!(|t| {
                text.borrow_mut().push_str(t.as_str());
                Ok(())
            })),
        |_| {},
    );
    decode(&text.take())
}

fn rewrite(html: &str, settings: Settings, sink: impl FnMut(&[u8])) {
    let mut rewriter = HtmlRewriter::new(settings.with_strict(false), sink);
    rewriter
        .write(html.as_bytes())
        .and_then(|()| rewriter.end())
        .expect("lol_html does not fail without strict mode or a memory limit");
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
        assert_eq!(img.attr("alt"), Some("x & y \u{2014} \u{2014}"));
        assert_eq!(img.attr("src"), Some("a%20b.png"));
        let edited = edit(html, "iframe", |el| {
            el.set_attribute("title", "b \"c\"")?;
            Ok(())
        });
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
        assert_eq!(edit(html, "p", |_| Ok(())), html);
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
    }
}
