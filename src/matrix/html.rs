use std::fmt::Write as _;

const SCHEMES: [&str; 2] = ["https://", "http://"];
const USER_LINKS: [&str; 2] = ["matrix.to/#/@", "matrix.to/#/%40"];

pub fn has_url(text: &str) -> bool {
    SCHEMES.iter().any(|scheme| text.contains(scheme))
}

pub fn from_plain(body: &str) -> String {
    let mut escaped = String::with_capacity(body.len());
    for c in body.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            _ => escaped.push(c),
        }
    }
    let mut html = String::with_capacity(escaped.len() + 64);
    link_text(&escaped, &mut html);
    html.replace('\n', "<br>")
}

pub fn link_urls(html: &str) -> String {
    let mut linked = String::with_capacity(html.len() + 64);
    let mut shielded = 0usize;
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        let (text, tail) = rest.split_at(start);
        push_text(text, shielded, &mut linked);
        let end = tail.find('>').map_or(tail.len(), |end| end + 1);
        let tag = &tail[..end];
        let name = tag
            .trim_start_matches(['<', '/'])
            .split(|c: char| !c.is_ascii_alphanumeric())
            .next();
        if matches!(name, Some("a" | "code" | "pre")) {
            if tag.starts_with("</") {
                shielded = shielded.saturating_sub(1);
            } else {
                shielded += 1;
            }
        }
        linked.push_str(tag);
        rest = &tail[end..];
    }
    push_text(rest, shielded, &mut linked);
    linked
}

pub fn is_user_link(url: &str) -> bool {
    USER_LINKS.iter().any(|link| url.contains(link))
}

pub fn mark_mentions(html: &str) -> String {
    let mut marked = String::with_capacity(html.len() + 64);
    let mut rest = html;
    while let Some(start) = rest.find("<a ") {
        let (before, anchor) = rest.split_at(start);
        marked.push_str(before);
        rest = anchor;
        let Some((tag, tail)) = anchor.split_once('>') else {
            break;
        };
        let Some((name, after)) = tail.split_once("</a>") else {
            break;
        };
        if is_user_link(tag) && !name.is_empty() && !name.contains('<') {
            let at = if name.starts_with('@') { "" } else { "@" };
            let _ = write!(marked, "{tag}><b>{at}{name}</b></a>");
        } else {
            let _ = write!(marked, "{tag}>{name}</a>");
        }
        rest = after;
    }
    marked.push_str(rest);
    marked
}

fn push_text(text: &str, shielded: usize, html: &mut String) {
    if shielded == 0 {
        link_text(text, html);
    } else {
        html.push_str(text);
    }
}

fn link_text(text: &str, html: &mut String) {
    let mut rest = text;
    while let Some((start, end)) = find_url(rest) {
        let url = &rest[start..end];
        html.push_str(&rest[..start]);
        let _ = write!(html, r#"<a href="{url}">{url}</a>"#);
        rest = &rest[end..];
    }
    html.push_str(rest);
}

fn find_url(text: &str) -> Option<(usize, usize)> {
    let mut from = 0;
    while let Some(found) = text[from..].find("http") {
        let start = from + found;
        let tail = &text[start..];
        let scheme = SCHEMES.iter().find(|scheme| tail.starts_with(**scheme));
        let glued = text[..start]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric);
        if let Some(scheme) = scheme
            && !glued
        {
            let len = url_len(tail);
            if len > scheme.len() {
                return Some((start, start + len));
            }
        }
        from = start + 4;
    }
    None
}

fn url_len(text: &str) -> usize {
    let mut end = text
        .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"'))
        .unwrap_or(text.len());
    for entity in ["&lt;", "&gt;", "&quot;"] {
        if let Some(at) = text[..end].find(entity) {
            end = at;
        }
    }
    while let Some(last) = text[..end].chars().next_back() {
        let url = &text[..end];
        let trailing = match last {
            '.' | ',' | ':' | '!' | '?' | '\'' | '*' | '_' | '~' => true,
            ';' => !url.ends_with("&amp;"),
            ')' => url.matches(')').count() > url.matches('(').count(),
            ']' => url.matches(']').count() > url.matches('[').count(),
            _ => false,
        };
        if !trailing {
            break;
        }
        end -= last.len_utf8();
    }
    end
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_is_escaped_and_linked() {
        assert_eq!(
            from_plain("a <b> https://example.org/x?a=1&b=2.\nnext"),
            "a &lt;b&gt; <a href=\"https://example.org/x?a=1&amp;b=2\">\
             https://example.org/x?a=1&amp;b=2</a>.<br>next"
        );
    }

    #[test]
    fn trailing_punctuation_stays_outside() {
        assert_eq!(
            from_plain("(see https://example.org/a_(b))"),
            "(see <a href=\"https://example.org/a_(b)\">https://example.org/a_(b)</a>)"
        );
        assert_eq!(from_plain("xhttps://example.org"), "xhttps://example.org");
        assert_eq!(from_plain("https://"), "https://");
    }

    #[test]
    fn user_links_become_mentions() {
        let html = "hi <a href=\"https://matrix.to/#/@bob:example.org\">Bob</a>, see \
                    <a href=\"https://matrix.to/#/%40eve%3Aexample.org\">@eve</a> and \
                    <a href=\"https://matrix.to/#/#room:example.org\">the room</a> <a href";
        assert_eq!(
            mark_mentions(html),
            "hi <a href=\"https://matrix.to/#/@bob:example.org\"><b>@Bob</b></a>, see \
             <a href=\"https://matrix.to/#/%40eve%3Aexample.org\"><b>@eve</b></a> and \
             <a href=\"https://matrix.to/#/#room:example.org\">the room</a> <a href"
        );
    }

    #[test]
    fn existing_links_and_code_are_left_alone() {
        let html = "<p><a href=\"https://a.example\">https://a.example</a> \
                    <code>http://b.example</code> http://c.example</p>";
        assert_eq!(
            link_urls(html),
            "<p><a href=\"https://a.example\">https://a.example</a> \
             <code>http://b.example</code> \
             <a href=\"http://c.example\">http://c.example</a></p>"
        );
    }
}
