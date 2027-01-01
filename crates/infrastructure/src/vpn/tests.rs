use std::io::{Read, Write};
use std::net::SocketAddr;
use std::os::unix::fs::MetadataExt;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use super::door::Greeting;
use super::sites::owner;
use super::*;

/// Listens where its settings say, like wireproxy, and answers as if everything behind it refused. With "dead" in the WireGuard file nothing answers.
const FAKE: &str = r#"#!/usr/bin/env python3
import pathlib, re, socketserver, sys
text = open(sys.argv[-1]).read()
file = open(re.search(r"WGConfig = (.*)", text)[1]).read()
if "refused" in file:
    sys.exit(1)

class Handler(socketserver.BaseRequestHandler):
    def handle(self):
        if not self.request.recv(3):
            return
        self.request.sendall(b"\5\2")
        self.request.recv(200)
        self.request.sendall(b"\1\0")
        self.request.recv(200)
        if "dead" not in file and not pathlib.Path(sys.argv[0]).with_name("down").exists():
            self.request.sendall(b"\5\5\0\1\0\0\0\0\0\0")

class Server(socketserver.ThreadingTCPServer):
    allow_reuse_address = True

Server(("127.0.0.1", int(re.search(r"127.0.0.1:(\d+)", text)[1])), Handler).serve_forever()
"#;

pub(crate) const WHOLE: &str =
    "[Interface]\nPrivateKey = a\nDNS = 10.2.0.1\n[Peer]\nEndpoint = b\n";

/// VPNs with a program that only looks like wireproxy; none without Python.
pub(crate) fn vpns(folder: &Path) -> Option<Vpns> {
    if Command::new("python3").arg("--version").output().is_err() {
        eprintln!("Without Python this is not tested.");
        return None;
    }
    std::fs::create_dir_all(folder).unwrap();
    let program = folder.join("wireproxy");
    std::fs::write(&program, FAKE).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    Some(Vpns::new(program, folder.join("vpn")))
}

fn folder(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("riggy-{name}-{}", std::process::id()))
}

fn until(holds: impl Fn() -> bool) {
    let limit = Instant::now() + Duration::from_secs(10);
    while !holds() {
        assert!(Instant::now() < limit, "it takes too long");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn each_vpn_runs_only_while_it_is_used() {
    let folder = folder("vpns");
    let Some(mut vpns) = vpns(&folder) else {
        return;
    };
    vpns.idle = Duration::from_millis(200);
    let files = ["a # 1.conf", "b.conf"].map(|name| folder.join(name));
    for file in &files {
        std::fs::write(file, WHOLE).unwrap();
    }
    let files = files.each_ref().map(|file| file.to_str().unwrap());
    assert_eq!(vpns.keep(&files), [None, None]);
    let doors = || -> Vec<Door> {
        let tunnels = vpns.tunnels.lock().unwrap();
        let doors = tunnels.iter().map(|t| t.door.lock().unwrap().clone());
        doors.collect()
    };
    assert!(!doors().iter().any(Door::is_open));
    let both = files.map(|file| vpns.used(file).unwrap());
    assert_eq!(doors().len(), 2);
    assert!(doors().iter().all(Door::is_open));
    std::thread::sleep(Duration::from_millis(400));
    assert!(doors().iter().all(Door::is_open));
    let before = vpns.addresses();
    let [a, b] = both;
    drop(a);
    until(|| !doors()[0].is_open());
    assert!(doors()[1].is_open());
    drop(b);
    // Used again, it is where it was.
    let again = vpns.used(files[0]).unwrap();
    assert_eq!(vpns.addresses(), before);
    // One that the user has taken out ends.
    let door = doors()[1].clone();
    vpns.keep(&files[..1]);
    until(|| !door.is_open());
    drop(again);
    drop(vpns);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_vpn_that_does_not_work_says_why() {
    let folder = folder("broken-vpns");
    let Some(mut vpns) = vpns(&folder) else {
        return;
    };
    vpns.patience = Duration::from_millis(500);
    let file = folder.join("proton.conf");
    let path = file.to_str().unwrap();
    let reason = || vpns.used(path).err().unwrap();
    assert!(reason().contains("does not exist"));
    std::fs::write(&file, "[Interface]\n").unwrap();
    assert!(reason().contains("no WireGuard file"));
    assert!(vpns.keep(&[path])[0].is_some());
    std::fs::write(&file, format!("{WHOLE}# refused")).unwrap();
    assert_eq!(vpns.keep(&[path]), [None]);
    assert!(reason().contains("refused"));
    // A changed file is tried at once.
    std::fs::write(&file, format!("{WHOLE}# dead")).unwrap();
    assert!(reason().contains("expired"));
    assert_eq!(vpns.keep(&[path]), [Some(reason())]);
    std::fs::write(&file, WHOLE).unwrap();
    vpns.used(path).unwrap();
    assert_eq!(vpns.keep(&[path]), [None]);
    drop(vpns);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn edited_files_and_failed_checks_leave_existing_leases_running() {
    let folder = folder("vpn-leases");
    let Some(mut vpns) = vpns(&folder) else {
        return;
    };
    vpns.patience = Duration::from_millis(300);
    let file = folder.join("a.conf");
    let name = file.to_str().unwrap();
    std::fs::write(&file, WHOLE).unwrap();
    let lease = vpns.used(name).unwrap();
    let door = lease.0.door.lock().unwrap().clone();
    let settings = |lease: &VpnInUse| {
        lease
            .0
            .state
            .lock()
            .unwrap()
            .running
            .as_ref()
            .unwrap()
            .files[1]
            .clone()
    };
    let ini = settings(&lease);
    assert_eq!(ini.metadata().unwrap().mode() & 0o777, 0o600);

    std::fs::write(folder.join("down"), "").unwrap();
    lease.0.state.lock().unwrap().answered = None;
    assert!(vpns.used(name).err().unwrap().contains("expired"));
    assert!(door.has_own_listener());
    assert!(ini.is_file());

    std::fs::write(&file, format!("{WHOLE}# changed")).unwrap();
    assert!(vpns.used(name).err().unwrap().contains("still in use"));
    assert!(door.has_own_listener());
    drop(lease);
    assert!(!door.is_open());
    assert!(!ini.exists());

    std::fs::remove_file(folder.join("down")).unwrap();
    let now = vpns.used(name).unwrap();
    assert_eq!(now.address(), door.address());
    assert_ne!(settings(&now), ini);
    assert!(settings(&now).is_file());
    drop(now);
    drop(vpns);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_socks_peer_must_choose_password_auth_and_reply_in_its_version() {
    for method in [[5, 0], [5, 2]] {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let door = Door {
            port: listener.local_addr().unwrap().port(),
            password: "pass".into(),
        };
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let (mut client, _) = listener.accept().unwrap();
                client.set_read_timeout(Some(GREETING)).unwrap();
                let mut offered = [0; 3];
                client.read_exact(&mut offered).unwrap();
                assert_eq!(offered, [5, 1, 2]);
                client.write_all(&method).unwrap();
                if method == [5, 2] {
                    let mut sign_in = [0; 12];
                    client.read_exact(&mut sign_in).unwrap();
                    assert_eq!(&sign_in, b"\x01\x05riggy\x04pass");
                    client.write_all(&[5, 0]).unwrap();
                }
                assert_eq!(client.read(&mut [0]).unwrap(), 0);
            });
            let entered = door.entered(Instant::now() + GREETING);
            assert!(matches!(entered, Err(err) if err.kind() == io::ErrorKind::PermissionDenied));
        });
    }
}

#[test]
fn the_greeting_gets_one_deadline_for_all_its_bytes() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (mut server, _) = listener.accept().unwrap();
    server.write_all(&[5]).unwrap();
    let until = Instant::now() + Duration::from_millis(80);
    let mut greeting = Greeting {
        stream: client,
        until,
    };
    let mut bytes = [0; 2];
    assert!(greeting.read_exact(&mut bytes).is_err());
    assert_eq!(bytes[0], 5);
    server.write_all(&[2]).unwrap();
    assert_eq!(
        greeting.write_all(&[5, 0]).unwrap_err().kind(),
        io::ErrorKind::TimedOut
    );
}

#[test]
fn the_gate_turns_away_connections_when_all_places_are_taken() {
    let folder = folder("busy-vpn-gate");
    let Some(vpns) = vpns(&folder) else {
        return;
    };
    let file = folder.join("a.conf");
    std::fs::write(&file, WHOLE).unwrap();
    let vpn = vpns.used(file.to_str().unwrap()).unwrap();
    let port = gate(&vpn.0, 1).unwrap();
    let connect = || {
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream.set_read_timeout(Some(GREETING)).unwrap();
        stream
    };
    let mut first = connect();
    let mut later = connect();
    assert_eq!(later.read(&mut [0]).unwrap(), 0);
    first.write_all(&[5, 1, 0]).unwrap();
    let mut chosen = [0; 2];
    first.read_exact(&mut chosen).unwrap();
    assert_eq!(chosen, [5, 0]);
    drop(first);
    drop(vpn);
    drop(vpns);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn programs_of_the_user_get_in_without_a_password() {
    let folder = folder("vpn-gate");
    let Some(vpns) = vpns(&folder) else {
        return;
    };
    let file = folder.join("a.conf");
    std::fs::write(&file, WHOLE).unwrap();
    let vpn = vpns.used(file.to_str().unwrap()).unwrap();
    let address = vpn.open_address().unwrap();
    assert_eq!(vpn.open_address().unwrap(), address);
    let port = address.rsplit_once(':').unwrap().1.parse().unwrap();
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    stream.set_read_timeout(Some(GREETING)).unwrap();
    stream.write_all(&[5, 1, 0]).unwrap();
    let mut answer = [0; 2];
    stream.read_exact(&mut answer).unwrap();
    assert_eq!(answer, [5, 0]);
    // What comes now goes to the VPN and back.
    stream.write_all(&[5, 1, 0, 1, 1, 2, 3, 4, 0, 80]).unwrap();
    stream.read_exact(&mut answer).unwrap();
    assert_eq!(answer, [5, 5]);
    drop(vpn);
    vpns.keep(&[]);
    until(|| TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err());
    drop(vpns);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn the_system_tells_whose_connection_it_is() {
    let list = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   0: 0100007F:1F90 0100007F:C350 01 00000000:00000000 00:00000000 00000000     0        0 1\n   1: 0100007F:C350 0100007F:1F90 01 00000000:00000000 00:00000000 00000000  1000        0 2\n";
    let at = |port| SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    if cfg!(target_endian = "little") {
        assert_eq!(owner(list, at(50000), at(8080)), Some(1000));
        assert_eq!(owner(list, at(8080), at(50000)), Some(0));
    }
    assert_eq!(owner(list, at(50001), at(8080)), None);
}

#[test]
fn the_name_server_is_taken_from_the_file() {
    let folder = folder("vpn-names");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("a.conf");
    let server = |text: &str| {
        std::fs::write(&file, text).unwrap();
        name_server(&file).to_string()
    };
    assert_eq!(server("dns = corp.lan, 10.2.0.1, 10.2.0.2"), "10.2.0.1");
    assert_eq!(server("[Peer]"), "9.9.9.9");
    std::fs::remove_dir_all(folder).unwrap();
}
