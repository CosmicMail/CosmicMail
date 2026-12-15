// SPDX-License-Identifier: GPL-3.0-only

use lol_html::{RewriteStrSettings, element, rewrite_str};
use std::{collections::HashMap, fmt::Write as _};

pub(super) fn prepare(html: &str, images: &HashMap<String, String>) -> Result<String, String> {
    let settings = RewriteStrSettings::new()
        .append_element_content_handler(element!(
            "script, iframe, frame, object, embed, link, base, meta[http-equiv]",
            |element| {
                element.remove();
                Ok(())
            }
        ))
        // Links open outside the reader, so a target window means nothing,
        // and the reader's sandbox would block it.
        .append_element_content_handler(element!("a[target], area[target]", |element| {
            element.remove_attribute("target");
            Ok(())
        }))
        .append_element_content_handler(element!("img[src]", |element| {
            if let Some(src) = element.get_attribute("src") {
                let src = src.trim();
                if let Some((scheme, id)) = src.split_once(':')
                    && scheme.eq_ignore_ascii_case("cid")
                {
                    element.remove_attribute("src");
                    if let Ok(id) = urlencoding::decode(id)
                        && let Some(image) =
                            images.get(&format!("cid:{}", id.trim_matches(['<', '>'])))
                    {
                        element.set_attribute("src", image)?;
                    }
                } else if let Some(image) = images.get(src) {
                    element.set_attribute("src", image)?;
                }
            }
            Ok(())
        }));
    rewrite_str(html, settings)
        .map_err(|error| format!("Could not prepare the email body: {error}"))
}

pub(super) fn plain_text_html(text: &str) -> String {
    format!(
        r#"<!doctype html><pre style="white-space:pre-wrap;overflow-wrap:anywhere">{}</pre>"#,
        linkify(text)
    )
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Escapes plain text and turns the web addresses in it into links.
fn linkify(text: &str) -> String {
    let mut html = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = next_url(rest) {
        let (before, from) = rest.split_at(start);
        let end = from
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"'))
            .unwrap_or(from.len());
        let mut url = &from[..end];
        // Punctuation that ends a sentence, or closes brackets the address
        // did not open, is not part of it.
        while let Some(last) = url.chars().last() {
            let unbalanced = match last {
                ')' => url.matches('(').count() < url.matches(')').count(),
                ']' => url.matches('[').count() < url.matches(']').count(),
                '.' | ',' | ';' | ':' | '!' | '?' | '\'' => true,
                _ => false,
            };
            if !unbalanced {
                break;
            }
            url = &url[..url.len() - last.len_utf8()];
        }
        html.push_str(&escape(before));
        if url.ends_with("://") {
            html.push_str(&escape(url));
        } else {
            let url = escape(url);
            let _ = write!(html, r#"<a href="{url}">{url}</a>"#);
        }
        rest = &from[url.len()..];
    }
    html.push_str(&escape(rest));
    html
}

/// The byte offset of the next `http://` or `https://` address that starts a
/// word.
fn next_url(text: &str) -> Option<usize> {
    let mut offset = 0;
    while let Some(found) = text[offset..].find("http") {
        let start = offset + found;
        let tail = &text[start..];
        let starts_word = text[..start]
            .chars()
            .last()
            .is_none_or(|c| !c.is_alphanumeric());
        if starts_word && (tail.starts_with("http://") || tail.starts_with("https://")) {
            return Some(start);
        }
        offset = start + 4;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_addresses_become_links() {
        let html = linkify("See https://example.com/a?b=1&c=2. Or (http://example.org/x_(y)).");
        assert_eq!(
            html,
            "See <a href=\"https://example.com/a?b=1&amp;c=2\">https://example.com/a?b=1&amp;c=2</a>. \
             Or (<a href=\"http://example.org/x_(y)\">http://example.org/x_(y)</a>)."
        );
    }

    #[test]
    fn plain_text_is_escaped_and_words_containing_http_are_left_alone() {
        assert_eq!(linkify("<b> xhttp://a https://"), "&lt;b&gt; xhttp://a https://");
    }

    #[test]
    fn link_targets_are_removed() {
        let html = prepare(r#"<a href="https://example.com" target="_blank">x</a>"#, &HashMap::new())
            .unwrap();
        assert_eq!(html, r#"<a href="https://example.com">x</a>"#);
    }
}
