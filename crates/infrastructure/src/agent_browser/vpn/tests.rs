use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process_group};
use serde_json::json;

use super::*;
use crate::agent_browser::ending::has_arguments;
use crate::processes::tools::installed;
use crate::vpn::tests::{WHOLE, vpns};
use crate::web_pages::devtools::DevTools;

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let temp = std::env::temp_dir();
        // The Nix shell's extra component can exceed Chromium's Unix socket path limit.
        let root = temp
            .parent()
            .filter(|_| {
                temp.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("nix-shell."))
            })
            .unwrap_or(&temp);
        let folder = root.join(format!("{name}-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        Self(folder)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_running_browser_uses_the_same_entry_but_takes_a_new_vpn() {
    let sites = BTreeSet::from(["example.test".into()]);
    let mut settings = VpnSettings {
        files: vec!["a".into(), "b".into()],
        signed_in: [("example.test".into(), "a".into())].into(),
        ..VpnSettings::default()
    };
    assert_eq!(
        chosen_file(&settings, &sites, "www.example.test"),
        Some("a".into())
    );
    settings.signed_in.insert("example.test".into(), "b".into());
    assert_eq!(
        chosen_file(&settings, &sites, "example.test."),
        Some("b".into())
    );
    settings
        .signed_in
        .insert("www.example.test".into(), "a".into());
    assert_eq!(chosen_file(&settings, &sites, "www.example.test"), None);
    settings.files.remove(1);
    assert_eq!(chosen_file(&settings, &sites, "example.test"), None);
    settings.signed_in.remove("example.test");
    assert_eq!(chosen_file(&settings, &sites, "example.test"), None);
    assert_eq!(chosen_file(&settings, &sites, "other.test"), None);
}

#[test]
fn a_new_core_reopens_the_remembered_port_and_checks_the_running_browser() {
    let folder = Scratch::new("sg");
    let Some(vpns) = vpns(&folder.0) else {
        return;
    };
    let file = folder.0.join("a.conf");
    std::fs::write(&file, WHOLE).unwrap();
    let file = file.to_str().unwrap();
    let mut settings = VpnSettings {
        files: vec![file.into()],
        signed_in: [("example.test".into(), file.into())].into(),
        ..VpnSettings::default()
    };
    let vpns = Arc::new(vpns);
    let first = Routing::with_vpns(vpns.clone());
    let cache = folder.0.join("cache");
    first.keep(&settings, &cache, || None);
    let (mut launch, _) = first.prepare().unwrap().unwrap();
    launch.browser = "known-browser".into();
    launch.write(&cache).unwrap();
    drop(first);

    // A program that another test starts at this moment holds all ports until it runs.
    let freed = || {
        let until = Instant::now() + Duration::from_secs(3);
        loop {
            match TcpListener::bind((Ipv4Addr::LOCALHOST, launch.port)) {
                Err(_) if Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                bound => return bound.expect("the port is free again"),
            }
        }
    };
    let occupied = freed();
    let next = Routing::with_vpns(vpns);
    next.keep(&settings, &cache, || None);
    let check = |browser, url| next.check(&cache, browser, url);
    assert!(
        check("unknown-browser", "example.test")
            .unwrap_err()
            .contains("close")
    );
    assert!(
        check("known-browser", "example.test")
            .unwrap_err()
            .contains("port is unavailable")
    );
    drop(occupied);
    drop(freed());
    check("known-browser", "example.test").unwrap();

    let ask = |host: &str| {
        let mut socket = TcpStream::connect((Ipv4Addr::LOCALHOST, launch.port)).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(8)))
            .unwrap();
        socket.write_all(&[5, 1, 0]).unwrap();
        let mut reply = [0; 2];
        socket.read_exact(&mut reply).unwrap();
        assert_eq!(reply, [5, 0]);
        let mut request = vec![5, 1, 0, 3, host.len() as u8];
        request.extend(host.bytes());
        request.extend(80_u16.to_be_bytes());
        socket.write_all(&request).unwrap();
        socket.read_exact(&mut reply).unwrap();
        reply
    };
    // The fake VPN replies with connection refused. The local gate uses a different code.
    assert_eq!(ask("sub.example.test"), [5, 5]);
    assert_eq!(ask("other.test"), [5, 2]);
    settings.signed_in.clear();
    next.keep(&settings, &cache, || None);
    assert_eq!(ask("sub.example.test"), [5, 2]);
    assert!(
        check("known-browser", "example.test")
            .unwrap_err()
            .contains("close")
    );
    assert!(check("known-browser", "other.test").is_ok());
    drop(next);
    drop(freed());
}

struct Browser(Child);

impl Drop for Browser {
    fn drop(&mut self) {
        let pid = Pid::from_raw(self.0.id() as i32).unwrap();
        let _ = kill_process_group(pid, Signal::TERM);
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until {
            if self.0.try_wait().ok().flatten().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = kill_process_group(pid, Signal::KILL);
        let _ = self.0.wait();
    }
}

fn browser(
    program: &Path,
    folder: &Path,
    profile: &str,
    arguments: &[String],
) -> (Browser, DevTools) {
    let profile = folder.join(profile);
    let mut command = Command::new(program);
    for key in [
        "HOME",
        "XDG_CONFIG_HOME",
        "XDG_CACHE_HOME",
        "XDG_DATA_HOME",
        "XDG_RUNTIME_DIR",
    ] {
        let path = folder.join(key);
        std::fs::create_dir_all(&path).unwrap();
        command.env(key, path);
    }
    let log = profile.with_extension("log");
    let stderr = std::fs::File::create(&log).unwrap();
    let mut browser = Browser(
        command
            .env("TMPDIR", folder)
            .arg(format!("--user-data-dir={}", profile.display()))
            .args(arguments)
            .args([
                "--headless=new",
                "--no-sandbox",
                "--remote-debugging-port=0",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-background-networking",
                "--disable-component-update",
                "--disable-extensions",
                "about:blank",
            ])
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(stderr)
            .spawn()
            .unwrap(),
    );
    // Busy computers, such as those of GitHub, need long for it.
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(port) = std::fs::read_to_string(profile.join("DevToolsActivePort"))
            .ok()
            .and_then(|text| text.lines().next()?.parse().ok())
            && let Some(address) = Port(port).address()
        {
            return (browser, DevTools::over_socket(&address).unwrap());
        }
        let ended = browser.0.try_wait().unwrap();
        assert!(
            Instant::now() < until && ended.is_none(),
            "the test browser never opened DevTools (ended: {ended:?}): {}",
            std::fs::read_to_string(&log).unwrap_or_default()
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn navigation(browser: &DevTools, host: &str, port: u16) -> String {
    let patience = Duration::from_secs(20);
    let target = browser
        .call(
            None,
            "Target.createTarget",
            json!({"url": "about:blank"}),
            patience,
        )
        .unwrap();
    let tab = browser
        .call(
            None,
            "Target.attachToTarget",
            json!({
                "targetId": target["targetId"], "flatten": true,
            }),
            patience,
        )
        .unwrap();
    let result = browser
        .call(
            tab["sessionId"].as_str(),
            "Page.navigate",
            json!({
                "url": format!("http://{host}:{port}/page"),
            }),
            patience,
        )
        .unwrap();
    browser
        .call(
            None,
            "Target.closeTarget",
            json!({"targetId": target["targetId"]}),
            patience,
        )
        .unwrap();
    result["errorText"].as_str().unwrap_or_default().into()
}

/// Answers with a page and returns the host that the request names.
fn host_served(mut stream: TcpStream) -> Option<String> {
    let patience = Some(Duration::from_secs(10));
    stream.set_read_timeout(patience).ok()?;
    let lines = BufReader::new(&stream).lines().map_while(Result::ok);
    let head: Vec<_> = lines.take_while(|line| !line.is_empty()).collect();
    let host = head.iter().find_map(|line| line.strip_prefix("Host: "))?;
    let answer = b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK";
    stream.write_all(answer).ok()?;
    Some(host.to_owned())
}

/// The name that a browser wants to reach through this proxy, which then shows a page itself.
fn host_proxied(mut client: TcpStream) -> Option<String> {
    let patience = Some(Duration::from_secs(10));
    client.set_read_timeout(patience).ok()?;
    client.read_exact(&mut [0; 3]).ok()?;
    client.write_all(&[5, 0]).ok()?;
    let mut request = [0; 5];
    client.read_exact(&mut request).ok()?;
    let mut host = vec![0; usize::from(request[4])];
    client.read_exact(&mut host).ok()?;
    client.read_exact(&mut [0; 2]).ok()?;
    client.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).ok()?;
    host_served(client)?;
    String::from_utf8(host).ok()
}

/// A server that notes down the hosts it was asked for, until it is dropped. Browsers open several connections at once.
struct Server {
    port: u16,
    hosts: Arc<Mutex<Vec<String>>>,
    ended: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    fn new(host: fn(TcpStream) -> Option<String>) -> Self {
        let listener = free_listener().unwrap();
        let port = listener.local_addr().unwrap().port();
        let (hosts, ended) = (
            Arc::<Mutex<Vec<_>>>::default(),
            Arc::<AtomicBool>::default(),
        );
        let (heard, stop) = (hosts.clone(), ended.clone());
        let thread = std::thread::spawn(move || {
            for client in listener.incoming().flatten() {
                if stop.load(Ordering::Acquire) {
                    break;
                }
                let heard = heard.clone();
                std::thread::spawn(move || heard.lock().unwrap().extend(host(client)));
            }
        });
        Self {
            port,
            hosts,
            ended,
            thread: Some(thread),
        }
    }

    /// A host is noted down a moment after the browser has got its page.
    fn was_asked_for(&self, name: &str) -> bool {
        let is_there = || {
            let hosts = self.hosts.lock().unwrap();
            hosts.iter().any(|host| host.contains(name))
        };
        let until = Instant::now() + Duration::from_secs(1);
        while !is_there() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        is_there()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.ended.store(true, Ordering::Release);
        let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
        let _ = self.thread.take().unwrap().join();
    }
}

#[test]
fn chromium_routes_named_sites_without_a_direct_fallback() {
    let Some(program) = [
        "chromium",
        "chromium-browser",
        "vivaldi",
        "vivaldi-stable",
        "google-chrome",
    ]
    .iter()
    .find_map(|name| installed(Path::new(name))) else {
        eprintln!("Without a full Chromium browser this is not tested.");
        return;
    };
    let folder = Scratch::new("ab");
    let (direct, proxy) = (Server::new(host_served), Server::new(host_proxied));
    let launch = Launch {
        browser: String::new(),
        port: proxy.port,
        sites: ["named.test".into()].into(),
    };
    let mut args = launch.arguments();
    // Give these synthetic names a working direct address if the specific blocks are missing.
    args[1].push_str(
        ",MAP other.test 127.0.0.1,MAP *named.test* 127.0.0.1,EXCLUDE 127.0.0.1,MAP * ~NOTFOUND",
    );
    let (opened, tools) = browser(&program, &folder.0, "running", &args);
    let profile = folder.0.join("running");
    assert!(has_arguments(&profile, &args));
    assert!(!has_arguments(&profile, &["--proxy-pac-url=other".into()]));
    assert_eq!(navigation(&tools, "sub.named.test", direct.port), "");
    assert_eq!(navigation(&tools, "other.test", direct.port), "");
    assert!(proxy.was_asked_for("sub.named.test") && !proxy.was_asked_for("other"));
    assert!(direct.was_asked_for("other.test"));
    drop(proxy);
    let dead = navigation(&tools, "named.test", direct.port);
    assert!(dead.contains("PROXY") || dead.contains("SOCKS"), "{dead}");
    drop(tools);
    drop(opened);

    let broken = BASE64_STANDARD.encode("function FindProxyForURL(url, host) { throw 1; }");
    args[0] = format!("--proxy-pac-url=data:application/x-ns-proxy-autoconfig;base64,{broken}");
    let (_opened, tools) = browser(&program, &folder.0, "broken", &args);
    for host in [
        "named.test",
        "sub.named.test",
        "named.test.",
        "sub.named.test.",
    ] {
        assert_eq!(
            navigation(&tools, host, direct.port),
            "net::ERR_NAME_NOT_RESOLVED"
        );
    }
    assert!(!direct.was_asked_for("named"));
}
