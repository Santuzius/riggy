//! What is read without the browser: PDF files, and the Markdown that some websites offer of their own pages.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

use riggy_domain::reading::{Content, Loaded};
use ureq::Proxy;
use ureq::tls::TlsConfig;

/// How long the Markdown may take, since the page is there anyway.
const OWN_VERSION: Duration = Duration::from_secs(8);
const PDF: Duration = Duration::from_secs(40);
/// No larger files are read, in bytes.
const LARGEST: u64 = 100_000_000;

/// Who fetches, so that the website sees no one else than the browser.
#[derive(Clone, Debug, Default)]
pub(super) struct Visitor {
    /// What the browser calls itself.
    pub name: String,
    /// The address of the VPN through which it goes.
    pub vpn: Option<String>,
}

fn agent(visitor: &Visitor, patience: Duration) -> Result<ureq::Agent, ureq::Error> {
    let vpn = visitor.vpn.as_deref().map(Proxy::new).transpose()?;
    Ok(ureq::Agent::config_builder()
        .timeout_global(Some(patience))
        .user_agent(&visitor.name)
        .proxy(vpn)
        // As in the browser, and as with it nothing secret is sent.
        .tls_config(TlsConfig::builder().disable_verification(true).build())
        .build()
        .into())
}

/// The page as Markdown, if the website offers that. Documentation often does, cleaner than anything found in the page.
pub(super) fn own_version(address: &str, visitor: &Visitor) -> Option<String> {
    let mut answer = agent(visitor, OWN_VERSION)
        .ok()?
        .get(address)
        .header("Accept", "text/markdown, text/html;q=0.9, */*;q=0.8")
        .call()
        .ok()?;
    let kind = answer.headers().get("content-type")?.to_str().ok()?;
    let kind = kind.to_ascii_lowercase();
    if !kind.starts_with("text/markdown") && !kind.starts_with("text/x-markdown") {
        return None;
    }
    let text = answer.body_mut().read_to_string().ok()?;
    Some(text.trim().to_owned()).filter(|text| !text.is_empty())
}

/// Whether both addresses belong to the same website.
pub(super) fn same_origin(one: &str, other: &str) -> bool {
    let origin = |address: &str| {
        let (scheme, rest) = address.split_once("://")?;
        Some(format!("{scheme}://{}", rest.split(['/', '?', '#']).next()?).to_ascii_lowercase())
    };
    origin(one).is_some() && origin(one) == origin(other)
}

/// The text of a PDF file.
pub(super) fn pdf(address: &str, visitor: &Visitor) -> Result<Loaded, String> {
    let fault = |err: ureq::Error| err.to_string();
    let agent = agent(visitor, PDF).map_err(fault)?;
    let mut answer = agent.get(address).call().map_err(fault)?;
    let bytes = answer.body_mut().with_config().limit(LARGEST).read_to_vec();
    let bytes = bytes.map_err(fault)?;
    // The library gives up on some files with a panic.
    let pages = catch_unwind(AssertUnwindSafe(|| {
        pdf_extract::extract_text_from_mem_by_pages(&bytes)
    }));
    let pages = match pages {
        Ok(Ok(pages)) => pages,
        Ok(Err(err)) => return Err(format!("the PDF file cannot be read: {err}")),
        Err(_) => return Err("the PDF file cannot be read".into()),
    };
    let path = address.split(['?', '#']).next().unwrap_or_default();
    Ok(Loaded {
        address: address.into(),
        title: path.rsplit('/').next().unwrap_or_default().into(),
        status: answer.status().as_u16(),
        content: Content::Pdf(pages),
        notes: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_website_is_told_by_the_beginning_of_its_addresses() {
        assert!(same_origin("https://A.org/b?c", "https://a.org"));
        assert!(!same_origin("https://a.org/b", "http://a.org/b"));
        assert!(!same_origin("https://a.org", "https://b.a.org"));
        assert!(!same_origin("a", "a"));
    }
}
