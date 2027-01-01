use riggy_domain::reading::PART_HEIGHT;

use super::website::website;
use super::*;

const SHOP: &str = r#"<title>Shop</title><nav><a href="/a">First</a> <a href="/b">Second</a></nav>
<main><h1>Things</h1><table><tr><th>Name</th><th>New</th></tr>
<tr><td>Lamp</td><td><svg class="lucide lucide-check" width="18" height="18"><path d="M0 0h9v9z"/></svg></td></tr></table>
<ul id="list"><li>Entry number 1 of a long list of things to buy</li></ul>
<button onclick="more()">Mehr laden</button><div style="height: 2500px"></div>
<iframe src="/frame" width="400" height="200"></iframe></main>
<div style="position: fixed; bottom: 0">A bar that floats over the page</div>
<script>let n = 1; async function more() { if (n < 3) { await fetch('/b'); n++; list.insertAdjacentHTML('beforeend', `<li>Entry number ${n} of a long list of things to buy</li>`); } }</script>"#;

/// A page that asks something first, and marks what is behind the question as hidden.
const ASKING: &str = r#"<title>Asking</title><div aria-hidden="true"><h1>Lamp</h1><i aria-hidden="true">star</i><p id="long"></p></div>
<div role="dialog" aria-modal="true">May we use cookies?</div><script>long.textContent = 'A lamp that gives light. '.repeat(20)</script>"#;

/// A page of which a plugin makes something else. Its own rules against scripts must not stop those of the plugin.
const LIST: &str = r#"<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'">
<title>List</title><p class="advert">Buy this</p><button id="open" onclick="document.body.append('Opened')">Open</button>"#;
const PLUGIN: &str = r#"name = "Lists"
websites = ["127.0.0.1"]
[[pages]]
address = '^/list\?broken'
script = "broken.js"
[[pages]]
address = '^/list'
press = ["button"]
leave_out = [".advert"]
script = "list.js"
"#;
const SCRIPT: &str = "// A comment before it\nasync (page, tools) => ({ text: tools.table([{ Text: tools.text(document.body), More: '' }, { Text: await (await fetch('/b')).text() + page.pages }]), notes: ['made by a plugin'] })\n";

#[test]
fn only_a_literal_intranet_name_is_added_to_the_browser_bypass_list() {
    assert!(near_bypass("http://nas./").ends_with(";nas."));
    for address in ["http://*./", "http://example.org./", "http://a;*.test./"] {
        assert_eq!(near_bypass(address), NEAR_BYPASS);
    }
    assert!(matches!(
        failure("ERR_NAME_NOT_RESOLVED".into()),
        Failure::Other(_)
    ));
}

/// One test for everything, so that only one browser has to start. Computers without one have nothing to test.
#[test]
fn a_page_shows_everything_that_it_has() {
    if program().is_none() {
        return;
    }
    let folder = std::env::temp_dir().join(format!("riggy-pages-{}", std::process::id()));
    let plugins = folder.join("plugins");
    let reader = PageReader::new(
        folder.clone(),
        Arc::new(browser_pack(folder.join("browser"), folder.join("trial"))),
        Box::new(move || vec![plugins.clone()]),
        Arc::new(Vpns::new("none".into(), folder.join("vpn"))),
        Box::new(|_, _| Err("there is none".into())),
        Backstage::new(&folder, "none"),
    );
    let website = website(&[
        ("/", "text/html", SHOP),
        ("/frame", "text/html", "<p>Inside of the frame</p>"),
        ("/b", "text/plain", "b"),
        ("/list", "text/html", LIST),
        ("/file", "application/zip", "PK"),
        ("/asking", "text/html", ASKING),
        (
            "/protected",
            "text/html",
            "<title>Near</title><p>Local page</p>",
        ),
        (
            "/public-parts",
            "text/html",
            r#"<script src="http://script.test/code.js"></script><iframe src="http://frame.test/"></iframe>"#,
        ),
        (
            "/redirect",
            "text/html",
            r#"<meta http-equiv="refresh" content="0;url=http://redirect.test/">"#,
        ),
    ]);
    let visit = |address| Visit {
        address,
        pages: 1,
        language: "de-DE",
        agent_browser: None,
        way: Way::Direct,
        local_vpns: None,
        is_check: |_| false,
    };
    let loaded = reader.load(&visit(&website)).unwrap();
    assert_eq!((&*loaded.title, loaded.status), ("Shop", 200));
    assert_eq!(loaded.notes, ["loaded more of the list 2 times"]);
    let Content::Sections { sections, .. } = loaded.content else {
        panic!("it is no PDF file");
    };
    let [page, frame] = sections.as_slice() else {
        panic!("there is one frame");
    };
    let text = &page.found.whole.content;
    assert!(text.contains("Entry number 3"), "{text}");
    assert!(
        text.contains("| Lamp | ![picture](riggy-picture:0) |"),
        "{text}"
    );
    assert_eq!(page.counts.pictures[0].text, "check");
    assert_eq!(page.menus.top.len(), 2);
    assert!(frame.found.whole.content.contains("Inside of the frame"));

    let pictures = reader.pictures(&visit(&website)).unwrap();
    assert_eq!(pictures.all, 2);
    assert!(
        pictures
            .parts
            .iter()
            .all(|part| part.starts_with(b"\xff\xd8"))
    );
    const { assert!(PART_HEIGHT < 2500) };

    let asking = format!("{website}/asking");
    let Content::Sections { sections, .. } = reader.load(&visit(&asking)).unwrap().content else {
        panic!("it is no PDF file");
    };
    let text = &sections[0].found.whole.content;
    assert!(text.contains("A lamp that"), "{text}");
    assert!(
        !text.contains("cookies") && !text.contains("star"),
        "{text}"
    );

    let [nothing, file] = ["c", "file"].map(|path| format!("{website}/{path}"));
    let missing = reader.load(&visit(&nothing)).unwrap();
    assert_eq!(missing.status, 404);
    let file = reader.load(&visit(&file));
    let Err(Failure::Other(reason)) = file else {
        panic!("a file is no page");
    };
    assert!(reason.contains("application/zip"));
    let nobody = reader.load(&visit("http://127.0.0.1:2/"));
    assert!(matches!(nobody, Err(Failure::Silent(_))), "{nobody:?}");
    let no_vpn = reader.load(&Visit {
        way: Way::Vpn("/none.conf"),
        ..visit(&website)
    });
    assert!(matches!(no_vpn, Err(Failure::Vpn(_))), "{no_vpn:?}");
    let protected = format!("{website}/protected");
    let guarded = reader
        .load(&Visit {
            local_vpns: Some(&[]),
            ..visit(&protected)
        })
        .unwrap();
    assert_eq!(guarded.title, "Near");
    // Without a VPN its public parts are refused at once instead of being waited for.
    let since = Instant::now();
    let parts = format!("{website}/public-parts");
    let alone = Visit {
        local_vpns: Some(&[]),
        ..visit(&parts)
    };
    assert!(reader.load(&alone).is_ok());
    assert!(since.elapsed() < Duration::from_secs(8), "{since:?}");
    public_requests_use_the_proxy(&reader, &website);

    let own = folder.join("plugins/lists");
    std::fs::create_dir_all(&own).unwrap();
    for (name, text) in [
        ("plugin.toml", PLUGIN),
        ("list.js", SCRIPT),
        ("broken.js", "() => { throw new Error('no list') }"),
    ] {
        std::fs::write(own.join(name), text).unwrap();
    }
    let [list, broken] = ["list", "list?broken"].map(|path| format!("{website}/{path}"));
    let list = reader.load(&visit(&list)).unwrap();
    assert_eq!(list.notes, ["made by a plugin"]);
    let Content::Sections { sections, .. } = list.content else {
        panic!("it is no PDF file");
    };
    assert!(sections[0].is_from_plugin);
    let text = &sections[0].found.whole.content;
    assert_eq!(text, "| Text |\n|---|\n| OpenOpened |\n| b1 |");
    let broken = reader.load(&visit(&broken)).unwrap();
    assert!(broken.notes[0].ends_with("Error: no list"), "{broken:?}");
    drop(reader);
    let _ = std::fs::remove_dir_all(folder);
}
/// A SOCKS listener on loopback stands in for a VPN. The public names are never looked up or contacted by the test.
fn public_requests_use_the_proxy(reader: &PageReader, website: &str) {
    use std::collections::HashSet;
    use std::io::{Read, Write};
    use std::net::{Ipv4Addr, TcpListener};

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let proxy = format!("socks5://{}", listener.local_addr().unwrap());
    std::thread::scope(|scope| {
        let (send, received) = std::sync::mpsc::channel();
        let (ended, ending) = std::sync::mpsc::channel::<()>();
        scope.spawn(move || {
            while ending.try_recv() == Err(std::sync::mpsc::TryRecvError::Empty) {
                let Ok((mut stream, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let mut asked = || -> std::io::Result<String> {
                    stream.set_read_timeout(Some(Duration::from_millis(500)))?;
                    stream.read_exact(&mut [0; 3])?;
                    stream.write_all(&[5, 0])?;
                    let mut header = [0; 5];
                    stream.read_exact(&mut header)?;
                    assert_eq!(&header[..4], &[5, 1, 0, 3]);
                    let mut host = vec![0; usize::from(header[4])];
                    stream.read_exact(&mut host)?;
                    stream.read_exact(&mut [0; 2])?;
                    stream.write_all(&[5, 4, 0, 1, 0, 0, 0, 0, 0, 0])?;
                    Ok(String::from_utf8_lossy(&host).into_owned())
                };
                if let Ok(host) = asked() {
                    let _ = send.send(host);
                }
            }
        });
        reader
            .with_browser(|browser| {
                let mut tab = Tab::opened(browser, "en", Some(&proxy), Some(NEAR_BYPASS))?;
                tab.go(&format!("{website}/public-parts"), Duration::from_secs(5))?;
                let mut seen = HashSet::new();
                let until = Instant::now() + Duration::from_secs(5);
                while seen.len() < 2 {
                    let host = received
                        .recv_timeout(until.saturating_duration_since(Instant::now()))
                        .map_err(|err| err.to_string())?;
                    if ["script.test", "frame.test"].contains(&host.as_str()) {
                        seen.insert(host);
                    }
                }
                tab.go(&format!("{website}/redirect"), Duration::from_secs(5))?;
                let until = Instant::now() + Duration::from_secs(5);
                loop {
                    let host = received
                        .recv_timeout(until.saturating_duration_since(Instant::now()))
                        .map_err(|err| err.to_string())?;
                    if host == "redirect.test" {
                        break;
                    }
                }
                Ok(())
            })
            .unwrap();
        drop(ended);
    });
}
