use std::cell::RefCell;
use std::collections::HashSet;

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::states::RawKind;
use html5ever::tokenizer::{
    BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts,
};
use matos_core::domain::web::PageLink;
use reqwest::Url;

const LINKS_MAX: usize = 2_000;
const LABEL_MAX_BYTES: usize = 400;

const INLINE: [&str; 24] = [
    "a", "abbr", "b", "bdi", "bdo", "cite", "code", "em", "font", "i", "img", "kbd", "label",
    "mark", "q", "s", "small", "span", "strong", "sub", "sup", "time", "u", "wbr",
];
const CELLS: [&str; 5] = ["td", "th", "button", "option", "input"];

#[derive(Default)]
struct Prose {
    text: String,
    spaced: bool,
}

impl Prose {
    fn push(&mut self, text: &str) {
        for word in text.split_inclusive(char::is_whitespace) {
            let trimmed = word.trim_end();
            if !trimmed.is_empty() {
                if self.spaced && !self.text.is_empty() && !self.text.ends_with('\n') {
                    self.text.push(' ');
                }
                self.text.push_str(trimmed);
                self.spaced = false;
            }
            self.spaced |= trimmed.len() < word.len();
        }
    }

    fn end_line(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push('\n');
        }
        self.spaced = false;
    }
}

struct OpenLink {
    url: Url,
    label: Prose,
}

struct Reading {
    base: Url,
    prose: Prose,
    muted: bool,
    open: Option<OpenLink>,
    seen: HashSet<Url>,
    links: Vec<PageLink>,
}

impl Reading {
    fn write(&mut self, text: &str) {
        if self.muted {
            return;
        }
        self.prose.push(text);
        if let Some(link) = &mut self.open
            && link.label.text.len() < LABEL_MAX_BYTES
        {
            link.label.push(text);
        }
    }

    fn close_link(&mut self) {
        let Some(OpenLink { url, label }) = self.open.take() else {
            return;
        };
        if self.links.len() < LINKS_MAX && self.seen.insert(url.clone()) {
            self.links.push(PageLink {
                label: label.text,
                url,
            });
        }
    }

    fn open_link(&mut self, target: &str) {
        self.close_link();
        let Ok(mut url) = self.base.join(target) else {
            return;
        };
        url.set_fragment(None);
        if matches!(url.scheme(), "https" | "http") && url != self.base {
            self.open = Some(OpenLink {
                url,
                label: Prose::default(),
            });
        }
    }

    fn tag(&mut self, tag: &Tag) -> TokenSinkResult<()> {
        let name = &*tag.name;
        let start = tag.kind == TagKind::StartTag;
        if CELLS.contains(&name) {
            self.write(" ");
        } else if !INLINE.contains(&name) {
            self.prose.end_line();
            self.write(" ");
        }
        match name {
            "a" if start => {
                if let Some(target) = attribute(tag, "href") {
                    self.open_link(target);
                }
            }
            "a" => self.close_link(),
            "img" => {
                if let Some(alternative) = attribute(tag, "alt") {
                    self.write(alternative);
                }
            }
            _ => {}
        }
        let raw = match name {
            "title" => return raw_text(start, RawKind::Rcdata),
            "textarea" => RawKind::Rcdata,
            "script" => RawKind::ScriptData,
            "style" | "iframe" | "noembed" | "noframes" | "xmp" => RawKind::Rawtext,
            _ => return TokenSinkResult::Continue,
        };
        self.muted = start;
        raw_text(start, raw)
    }
}

fn raw_text(start: bool, kind: RawKind) -> TokenSinkResult<()> {
    if start {
        TokenSinkResult::RawData(kind)
    } else {
        TokenSinkResult::Continue
    }
}

fn attribute<'a>(tag: &'a Tag, name: &str) -> Option<&'a str> {
    tag.attrs
        .iter()
        .find(|attribute| &*attribute.name.local == name)
        .map(|attribute| &*attribute.value)
}

struct Sink(RefCell<Reading>);

impl TokenSink for Sink {
    type Handle = ();

    fn process_token(&self, token: Token, _: u64) -> TokenSinkResult<()> {
        let mut reading = self.0.borrow_mut();
        match token {
            Token::TagToken(tag) => return reading.tag(&tag),
            Token::CharacterTokens(text) => reading.write(&text),
            Token::EOFToken => reading.close_link(),
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

pub(super) fn text_and_links(html: &str, base: &Url) -> (String, Vec<PageLink>) {
    let input = BufferQueue::default();
    input.push_back(StrTendril::from_slice(html));
    let tokenizer = Tokenizer::new(
        Sink(RefCell::new(Reading {
            base: base.clone(),
            prose: Prose::default(),
            muted: false,
            open: None,
            seen: HashSet::new(),
            links: Vec::new(),
        })),
        TokenizerOpts::default(),
    );
    while !input.is_empty() {
        let _ = tokenizer.feed(&input);
    }
    tokenizer.end();
    let reading = tokenizer.sink.0.into_inner();
    (reading.prose.text.trim_end().to_owned(), reading.links)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    fn read(html: &str) -> (String, Vec<(String, String)>) {
        let base = Url::parse("https://exemple.fr/a/").unwrap();
        let (text, links) = text_and_links(html, &base);
        let links = links
            .into_iter()
            .map(|link| (link.label, link.url.to_string()))
            .collect();
        (text, links)
    }

    #[test]
    fn blocks_make_lines_and_inline_tags_do_not() {
        let (text, _) = read(
            "<title>Accueil</title><h1>Société  <b>Exem</b>ple</h1>\n<p>SIREN&nbsp;: 123&amp;4<br>Paris</p>\
             <table><tr><td>a</td><td>b</td></tr></table>",
        );
        assert_eq!(text, "Accueil\nSociété Exemple\nSIREN : 123&4\nParis\na b");
    }

    #[test]
    fn scripts_and_styles_are_dropped_with_their_content() {
        let (text, links) = read(
            "a<script>if (1 < 2) document.write('<a href=\"/x\">x</a>')</script>\
             <style>p{}</style><iframe><p>cadre</p></iframe><noscript>sans script</noscript>",
        );
        assert_eq!(text, "a\nsans script");
        assert!(links.is_empty());
    }

    #[test]
    fn links_are_absolute_unique_and_named() {
        let (_, links) = read(
            "<a href='#haut'>Haut</a><a href='mailto:a@b.fr'>Mail</a>\
             <a href='../mentions#siren'>Mentions <b>légales</b></a><a href='/mentions'>encore</a>\
             <a href='https://autre.fr'><img alt='Logo'></a><a href='/ouvert'>Jamais fermé",
        );
        let expected = [
            ("Mentions légales", "https://exemple.fr/mentions"),
            ("Logo", "https://autre.fr/"),
            ("Jamais fermé", "https://exemple.fr/ouvert"),
        ]
        .map(|(label, url)| (label.to_owned(), url.to_owned()));
        assert_eq!(links, expected);
    }

    #[test]
    fn hostile_html_is_read_in_linear_time() {
        let started = Instant::now();
        for html in [
            "<div>".repeat(200_000),
            "<table><tr><td>".repeat(70_000),
            "<a href='/x'>".repeat(80_000),
            "<".repeat(1_000_000),
            "&".repeat(1_000_000),
            format!("<p {}>", "a ".repeat(20_000)),
            "<!--".repeat(250_000),
            "<script>".to_owned() + &"<!--<script>".repeat(80_000),
        ] {
            let _ = read(&html);
        }
        assert!(started.elapsed() < Duration::from_secs(60));
    }
}
