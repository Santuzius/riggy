//! What is read without the browser: PDF files, and the Markdown that some websites offer of their own pages.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

use riggy_domain::reading::{Content, Loaded};
use riggy_domain::vpn::is_near;
use ureq::Proxy;
use ureq::tls::TlsConfig;
use url::Url;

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
    /// A near page in Always mode, where each destination needs its own route.
    pub local_policy: bool,
}

fn agent(
    visitor: &Visitor,
    patience: Duration,
    proxy: Option<&str>,
) -> Result<ureq::Agent, ureq::Error> {
    let vpn = proxy.map(Proxy::new).transpose()?;
    let mut config = ureq::Agent::config_builder()
        .timeout_global(Some(patience))
        .user_agent(&visitor.name)
        .proxy(vpn)
        // As in the browser, and as with it nothing secret is sent.
        .tls_config(TlsConfig::builder().disable_verification(true).build());
    if visitor.local_policy {
        config = config.max_redirects(0);
    }
    Ok(config.build().into())
}

fn fetch(
    address: &str,
    visitor: &Visitor,
    patience: Duration,
    accept: &str,
) -> Result<ureq::http::Response<ureq::Body>, String> {
    let fault = |err: ureq::Error| err.to_string();
    let get = |address: &str, patience, proxy: Option<&str>| {
        agent(visitor, patience, proxy)
            .and_then(|agent| agent.get(address).header("Accept", accept).call())
            .map_err(fault)
    };
    if !visitor.local_policy {
        return get(address, patience, visitor.vpn.as_deref());
    }
    let mut address = Url::parse(address).map_err(|err| err.to_string())?;
    let until = Instant::now() + patience;
    for _ in 0..=10 {
        let proxy = match address.host_str() {
            Some(host) if is_near(host) => None,
            Some(_) => Some(
                visitor
                    .vpn
                    .as_deref()
                    .ok_or("no VPN for the public address")?,
            ),
            None => return Err("the address has no host".into()),
        };
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("the file did not answer in time".into());
        }
        let answer = get(address.as_str(), left, proxy)?;
        if !matches!(answer.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
            return Ok(answer);
        }
        let target = answer
            .headers()
            .get("Location")
            .and_then(|value| value.to_str().ok());
        let target = target.ok_or("the redirect has no address")?;
        address = address.join(target).map_err(|err| err.to_string())?;
    }
    Err("too many redirects".into())
}

/// The page as Markdown, if the website offers that. Documentation often does, cleaner than anything found in the page.
pub(super) fn own_version(address: &str, visitor: &Visitor) -> Option<String> {
    let mut answer = fetch(
        address,
        visitor,
        OWN_VERSION,
        "text/markdown, text/html;q=0.9, */*;q=0.8",
    )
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
    let mut answer = fetch(address, visitor, PDF, "*/*")?;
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
    fn a_file_from_a_near_page_can_redirect_locally_but_needs_a_vpn_to_leave() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::{Ipv4Addr, TcpListener};

        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        std::thread::scope(|scope| {
            let server = scope.spawn(|| {
                for (path, response) in [
                    ("/first", "302 Found\r\nLocation: /next\r\nContent-Length: 0\r\n\r\n"),
                    ("/next", "200 OK\r\nContent-Type: text/markdown\r\nContent-Length: 4\r\n\r\nText"),
                    ("/out", "302 Found\r\nLocation: http://public.test/page\r\nContent-Length: 0\r\n\r\n"),
                ] {
                    let until = Instant::now() + Duration::from_secs(3);
                    let mut client = loop {
                        match listener.accept() {
                            Ok((client, _)) => break client,
                            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                                assert!(Instant::now() < until, "no request for {path}");
                                std::thread::sleep(Duration::from_millis(5));
                            }
                            Err(err) => panic!("{err}"),
                        }
                    };
                    client.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                    let mut line = String::new();
                    BufReader::new(&client).read_line(&mut line).unwrap();
                    assert!(line.starts_with(&format!("GET {path} ")));
                    let (status, headers) = response.split_once("\r\n").unwrap();
                    write!(client, "HTTP/1.1 {status}\r\nConnection: close\r\n{headers}").unwrap();
                }
            });
            let visitor = Visitor {
                local_policy: true,
                ..Visitor::default()
            };
            assert_eq!(
                own_version(&format!("{address}/first"), &visitor).as_deref(),
                Some("Text")
            );
            let failed = pdf(&format!("{address}/out"), &visitor).unwrap_err();
            assert_eq!(failed, "no VPN for the public address");
            server.join().unwrap();
        });
    }

    #[test]
    fn a_website_is_told_by_the_beginning_of_its_addresses() {
        assert!(same_origin("https://A.org/b?c", "https://a.org"));
        assert!(!same_origin("https://a.org/b", "http://a.org/b"));
        assert!(!same_origin("https://a.org", "https://b.a.org"));
        assert!(!same_origin("a", "a"));
    }
}
