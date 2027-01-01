//! What Riggy asks SearXNG for, over HTTP on a socket file.

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

use riggy_domain::search::{Found, Hit, Period, Query, Silent, Work};
use serde_json::Value;

use super::NOBODY;

/// SearXNG itself gives slow engines a few seconds.
const PATIENCE: Duration = Duration::from_secs(30);

pub(super) fn ask(socket: &Path, query: &Query, engines: &[&str]) -> Result<Found, String> {
    let words = without_bangs(&query.words);
    let engines = [engines, &[NOBODY]].concat().join(",");
    let mut parameters = vec![
        ("format", "json"),
        ("q", &words),
        ("engines", &engines),
        ("language", query.language.as_deref().unwrap_or("all")),
    ];
    if let Some(period) = query.period.map(Period::name) {
        parameters.push(("time_range", period));
    }
    let parameters: Vec<_> = parameters
        .iter()
        .map(|(name, value)| format!("{name}={}", encoded(value)))
        .collect();
    let path = format!("/search?{}", parameters.join("&"));
    let body =
        get(socket, &path).map_err(|err| format!("SearXNG has not answered properly: {err}"))?;
    let answer: Value = serde_json::from_slice(&body)
        .map_err(|err| format!("SearXNG has answered with something else than results: {err}"))?;
    Ok(found(&answer))
}

/// The body of the answer. In version 1.0 of HTTP it comes in one piece and ends with the connection, so nothing more is needed than this.
fn get(socket: &Path, path: &str) -> io::Result<Vec<u8>> {
    let mut stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(PATIENCE))?;
    write!(stream, "GET {path} HTTP/1.0\r\nHost: localhost\r\n\r\n")?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer)?;
    let end = answer.windows(4).position(|bytes| bytes == b"\r\n\r\n");
    let end = end.ok_or_else(|| io::Error::other("the answer is cut off"))?;
    let head = String::from_utf8_lossy(&answer[..end]);
    let status = head.split_whitespace().nth(1).unwrap_or_default();
    if status != "200" {
        return Err(io::Error::other(format!("status {status}")));
    }
    Ok(answer.split_off(end + 4))
}

/// The words without a `!` in front of any, with which SearXNG would let them choose the engine, as in "!google words", whatever the user has switched off.
fn without_bangs(words: &str) -> String {
    let words = words.split_whitespace().map(|word| {
        let bare = word.trim_start_matches('!');
        if bare.starts_with(char::is_alphanumeric) {
            bare
        } else {
            word
        }
    });
    words.collect::<Vec<_>>().join(" ")
}

/// `text` as a value in an address.
fn encoded(text: &str) -> String {
    let bytes = text.bytes().map(|byte| match byte {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
            char::from(byte).to_string()
        }
        _ => format!("%{byte:02X}"),
    });
    bytes.collect()
}

fn found(answer: &Value) -> Found {
    let list = |name: &str| answer[name].as_array().cloned().unwrap_or_default();
    let written = |value: &Value| {
        let words = value.as_str().unwrap_or_default().split_whitespace();
        words.collect::<Vec<_>>().join(" ")
    };
    let hits = list("results").into_iter().map(|hit| Hit {
        title: written(&hit["title"]),
        url: direct(&written(&hit["url"])),
        excerpt: without_marks(&written(&hit["content"])),
        // Only the day of "2026-12-31T08:00:00".
        date: hit["publishedDate"]
            .as_str()
            .and_then(|date| date.get(..10))
            .map(Into::into),
        work: (hit["template"] == "paper.html").then(|| work(&hit)),
    });
    let silent = list("unresponsive_engines")
        .into_iter()
        .map(|engine| Silent {
            engine: written(&engine[0]),
            reason: written(&engine[1]),
        });
    Found {
        hits: hits.filter(|hit| leads_somewhere(&hit.url)).collect(),
        silent: silent.collect(),
    }
}

/// The text without the marks that publishers leave in Crossref's abstracts, such as `<jats:p>`.
fn without_marks(text: &str) -> String {
    let mut parts = text.split("<jats:").flat_map(|part| part.split("</jats:"));
    let start = parts.next().unwrap_or_default().to_owned();
    let rest = parts.map(|part| part.split_once('>').map_or("", |(_, text)| text));
    rest.fold(start, |text, part| text + part).trim().into()
}

/// What SearXNG adds to a paper or a book.
fn work(hit: &Value) -> Work {
    let written = |name: &str| {
        let text = hit[name].as_str().unwrap_or_default().trim();
        (!text.is_empty()).then(|| text.replace("&amp;", "&"))
    };
    let authors = hit["authors"].as_array().into_iter().flatten();
    let authors = authors.filter_map(Value::as_str).map(str::trim);
    // Some only lead to the same page again.
    let is_new = |pdf: &String| hit["url"] != pdf.as_str() && !pdf.contains("://doi.org/");
    Work {
        authors: authors
            .filter(|author| !author.is_empty())
            .map(Into::into)
            .collect(),
        journal: written("journal"),
        doi: written("doi"),
        kind: written("type").map(|kind| match kind.as_str() {
            "posted-content" => "preprint".into(),
            _ => kind.replace('-', " "),
        }),
        pdf: written("pdf_url").filter(is_new),
    }
}

/// The address without what SearXNG makes of some: it sends papers through oaDOI, and doubles a slash of Open Library.
fn direct(address: &str) -> String {
    address
        .replacen("://oadoi.org/", "://doi.org/", 1)
        .replacen("://openlibrary.org//", "://openlibrary.org/", 1)
        .replacen("http://arxiv.org/", "https://arxiv.org/", 1)
}

/// Whether the address names a website. Google hides some from programs; SearXNG then makes `http:///go/v1/…` of them, which nobody can open.
fn leads_somewhere(address: &str) -> bool {
    let rest = address.split_once("://").map(|(_, rest)| rest);
    rest.is_some_and(|rest| !rest.is_empty() && !rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_addresses_are_left_out() {
        let answer = serde_json::json!({ "results": [
            { "title": "Hidden", "url": "http:///go/v1/AZtUHVCQ" },
            { "title": "Riggy", "url": "https://example.org/riggy" },
            { "title": "None" },
        ] });
        let hits = found(&answer).hits;
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Riggy");
    }

    #[test]
    fn a_paper_brings_more_than_a_page() {
        let answer = serde_json::json!({ "results": [{
            "template": "paper.html",
            "title": "MMCTest",
            "url": "https://oadoi.org/10.1111/sjos.12085",
            "authors": ["Axel Gandy", " ", "Georg Hahn"],
            "journal": "Statistics &amp; Computing",
            "doi": "10.1111/sjos.12085",
            "type": "posted-content",
            "pdf_url": "https://doi.org/10.1111/sjos.12085",
            "content": "<jats:title>Abstract</jats:title> <jats:p>For p < 0.05 we</jats:p>",
        }] });
        let hit = found(&answer).hits.remove(0);
        assert_eq!(hit.url, "https://doi.org/10.1111/sjos.12085");
        assert_eq!(hit.excerpt, "Abstract For p < 0.05 we");
        let work = hit.work.unwrap();
        assert_eq!(work.authors, ["Axel Gandy", "Georg Hahn"]);
        assert_eq!(work.journal.as_deref(), Some("Statistics & Computing"));
        assert_eq!(work.kind.as_deref(), Some("preprint"));
        assert_eq!(work.pdf, None);
    }

    #[test]
    fn words_do_not_choose_the_engine() {
        assert_eq!(without_bangs("!go riggy"), "go riggy");
        assert_eq!(without_bangs("riggy !!g"), "riggy g");
        assert_eq!(without_bangs("!= in Rust"), "!= in Rust");
    }
}
