//! The web pages that a server reports (docs/PLAN.md, "Web pages"): a directory for people. Nothing
//! here is ever a problem, and stix opens none of the addresses.
//!
//! The collector's limits are checked again, because any key holder can write any file.

use std::net::{Ipv4Addr, Ipv6Addr};

use crate::clock::Local;
use crate::fetch::Report;
use crate::vitals::{key, value, Vitals};

/// The most entries of one server, as the collector.
const MAX_PAGES: usize = 20;
const MAX_NAME: usize = 32;
const MAX_ADDRESS: usize = 200;
/// What stands in place of an address that the server doesn't know.
pub const NO_ADDRESS: &str = "port unknown";

/// A program with a web page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebPage {
    pub name: String,
    /// `None` when the server couldn't tell.
    pub address: Option<String>,
    /// What else there is to say about it.
    pub note: Option<&'static str>,
}

/// The web pages in a server's file, in its order. An entry that breaks a limit is left out.
pub fn pages(v: &Vitals) -> Vec<WebPage> {
    let get = |n: usize, what: &str| v.get(&format!("{}{n}_{what}", key::WEB_PREFIX));
    let page = |n: usize| {
        let (name, address, note) = (get(n, "name")?, get(n, "addr")?, get(n, "note"));
        let known = is_address(address);
        if !is_name(name) || !(known || address.is_empty() && note == Some(value::UNKNOWN)) {
            return None;
        }
        let note = match note {
            Some(value::LOCAL) => Some("this machine only"),
            Some(value::BY_HAND) => Some("added by hand"),
            _ => None,
        };
        Some(WebPage { name: name.to_string(), address: known.then(|| address.to_string()), note })
    };
    (1..=MAX_PAGES).filter_map(page).collect()
}

/// Plain characters that can't be taken for an address or for the next column.
fn is_name(name: &str) -> bool {
    (1..=MAX_NAME).contains(&name.len())
        && name.bytes().all(|b| (b' '..=b'~').contains(&b) && !b"=|@".contains(&b))
        && name.trim() == name
        && !name.contains("  ")
        && !name.contains("://")
}

/// `http://HOST[:PORT][/PATH]` or the same with https, of plain characters: without a user, a
/// password, a query or a fragment. The collector's `parse_web_list` keeps to the same form.
fn is_address(a: &str) -> bool {
    let Some(rest) = a.strip_prefix("http://").or_else(|| a.strip_prefix("https://")) else { return false };
    let (place, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    // The colons of an IPv6 address are inside its brackets.
    let after = place.find(']').map_or(0, |at| at + 1);
    let (host, port) = match place[after..].find(':') {
        Some(at) => (&place[..after + at], Some(&place[after + at + 1..])),
        None => (place, None),
    };
    let path_ok = path.chars().all(|c| c.is_ascii_alphanumeric() || "/._~-".contains(c));
    a.len() <= MAX_ADDRESS && is_host(host) && port.is_none_or(is_port) && path_ok
}

/// A name, an IPv4 address, or an IPv6 address in brackets.
fn is_host(host: &str) -> bool {
    if let Some(ipv6) = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        return !ipv6.contains('.') && ipv6.parse::<Ipv6Addr>().is_ok();
    }
    if host.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return host.parse::<Ipv4Addr>().is_ok();
    }
    host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
        && host.starts_with(|c: char| c.is_ascii_alphanumeric())
        && !host.ends_with('-')
}

fn is_port(port: &str) -> bool {
    (1..=5).contains(&port.len())
        && port.bytes().all(|b| b.is_ascii_digit())
        && port.parse::<u16>().is_ok_and(|n| n > 0)
}

/// Where the path of an address starts, or its end without one. What stands before it says which
/// machine it is, and is shown whole or not at all.
pub fn path_start(address: &str) -> usize {
    let host = address.find("://").map_or(0, |at| at + 3);
    address[host..].find('/').map_or(address.len(), |at| host + at)
}

/// What `stix web` prints: one line for each web page, with the columns aligned: the server, the
/// name, the address, when the server reported it, and a note where there is one. A desktop is marked
/// as one. With `only`, those of that name.
pub fn report(servers: &[Report], only: Option<&str>, local: Local) -> String {
    let mut rows: Vec<[String; 5]> = Vec::new();
    for s in servers.iter().filter(|s| only.is_none_or(|name| s.name == name)) {
        let reported = format!("reported {}", local.date_time(s.sent));
        for p in pages(&s.vitals) {
            let address = p.address.unwrap_or_else(|| NO_ADDRESS.to_string());
            rows.push([
                s.side.named(&s.name),
                p.name,
                address,
                reported.clone(),
                p.note.unwrap_or_default().to_string(),
            ]);
        }
    }
    if rows.is_empty() {
        return only.map_or("no web pages reported\n".to_string(), |name| format!("no web pages reported by {name}\n"));
    }
    let wide = |i: usize| rows.iter().map(|r| r[i].len()).max().unwrap_or(0);
    let widths = [wide(0), wide(1), wide(2), wide(3), 0];
    let line = |r: &[String; 5]| {
        let cells: Vec<String> = r.iter().zip(widths).map(|(cell, w)| format!("{cell:<w$}")).collect();
        format!("{}\n", cells.join("  ").trim_end())
    };
    rows.iter().map(line).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::side::Side;

    /// A good file with these lines too.
    fn with(lines: &[&str]) -> Vitals {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/healthy-resolute.vitals");
        let text = std::fs::read_to_string(dir).unwrap();
        let more: String = lines.iter().map(|l| format!("{l}\n")).collect();
        Vitals::parse(&text.replace("\nend=1", &format!("\n{more}end=1"))).unwrap()
    }

    fn one(name: &str, address: &str, note: &str) -> Vec<WebPage> {
        let mut lines = vec![format!("web_1_name={name}"), format!("web_1_addr={address}")];
        if !note.is_empty() {
            lines.push(format!("web_1_note={note}"));
        }
        pages(&with(&lines.iter().map(String::as_str).collect::<Vec<_>>()))
    }

    #[test]
    fn good_entries_are_taken_as_they_are() {
        let page = |address: Option<&str>, note| {
            vec![WebPage { name: "Photo box".into(), address: address.map(str::to_string), note }]
        };
        let longest = format!("http://a/{}", "x".repeat(MAX_ADDRESS - 9));
        for a in ["http://10.8.0.12:3000", "https://[fd00::5]:8443/a/b.c_~-", "http://photos.example.org/", &longest] {
            assert_eq!(one("Photo box", a, ""), page(Some(a), None), "{a}");
        }
        let a = "http://10.8.0.12";
        assert_eq!(one("Photo box", a, "local"), page(Some(a), Some("this machine only")));
        assert_eq!(one("Photo box", a, "hand"), page(Some(a), Some("added by hand")));
        assert_eq!(one("Photo box", a, "from-the-future"), page(Some(a), None), "a note nobody knows");
        assert_eq!(one("Photo box", "", "unknown"), page(None, None));
        assert!(pages(&with(&[])).is_empty(), "an older collector");
    }

    /// The collector's test reads the same file.
    #[test]
    fn the_form_is_the_collectors() {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/web_pages.txt");
        let text = std::fs::read_to_string(file).unwrap();
        let mut read = 0;
        for line in text.lines().filter(|l| !l.starts_with('#')) {
            let (what, rest) = line.split_once(' ').unwrap();
            let (kind, text) = rest.split_once(' ').unwrap();
            let taken = match what {
                "address" => !one("x", text, "").is_empty(),
                "name" => !one(text, "http://a", "").is_empty(),
                _ => panic!("{line}"),
            };
            assert_eq!(taken, kind == "good", "{line}");
            read += 1;
        }
        assert!(read >= 70, "{read}");
    }

    #[test]
    fn the_path_starts_after_the_host_and_port() {
        for (host, path) in [("http://a", ""), ("http://a:80", "/"), ("https://[fd00::5]:8443", "/a//b")] {
            assert_eq!(path_start(&format!("{host}{path}")), host.len());
        }
    }

    #[test]
    fn an_entry_that_breaks_a_limit_is_left_out() {
        let long = "x".repeat(MAX_NAME + 1);
        for name in ["", " ", "é", &long] {
            assert!(one(name, "http://a", "").is_empty(), "{name:?}");
        }
        let long = format!("http://a/{}", "x".repeat(MAX_ADDRESS - 8));
        for a in [
            "",
            "ftp://a",
            "javascript:alert(1)",
            "HTTP://a",
            "http://",
            "http:///a",
            "http://ann:x@a",
            "http://a?q",
            "http://a/?q",
            "http://a/#f",
            "http://a b",
            "http://a/%41",
            "http://é",
            &long,
        ] {
            assert!(one("x", a, "").is_empty(), "{a:?}");
        }
        // One bad entry takes no other with it, and there are 20 at most.
        let mut lines: Vec<String> =
            (0..25).flat_map(|n| [format!("web_{n}_name=p{n}"), format!("web_{n}_addr=http://a:{n}")]).collect();
        lines.retain(|l| !l.starts_with("web_3_addr"));
        let names: Vec<_> = pages(&with(&lines.iter().map(String::as_str).collect::<Vec<_>>()));
        let want: Vec<_> = (1..=20).filter(|n| *n != 3).map(|n| format!("p{n}")).collect();
        assert_eq!(names.into_iter().map(|p| p.name).collect::<Vec<_>>(), want);
    }

    /// Sent this many minutes before 2026-12-27 08:41 UTC.
    fn server(name: &str, age: i64, lines: &[&str]) -> Report {
        Report { side: Side::Servers, name: name.into(), vitals: with(lines), sent: 1_798_360_860 - age * 60 }
    }

    #[test]
    fn the_list_has_aligned_columns_and_iso_dates() {
        let web = ["web_1_name=Forgejo", "web_1_addr=http://10.8.0.12:3000", "web_2_name=CUPS"];
        let more = ["web_2_addr=http://localhost:631", "web_2_note=local", "web_3_name=x", "web_3_addr="];
        let servers = [
            server("web01", 1, &[&web[..], &more[..], &["web_3_note=unknown"]].concat()),
            server("gw02", 1501, &["web_1_name=Open WebUI", "web_1_addr=http://a", "web_1_note=hand"]),
            server("nas01", 1, &[]),
        ];
        let local = Local { offset: 7200 };
        let gw = "gw02   Open WebUI  http://a               reported 2026-12-26 09:40  added by hand\n";
        let all = [
            "web01  Forgejo     http://10.8.0.12:3000  reported 2026-12-27 10:40\n",
            "web01  CUPS        http://localhost:631   reported 2026-12-27 10:40  this machine only\n",
            "web01  x           port unknown           reported 2026-12-27 10:40\n",
            gw,
        ];
        assert_eq!(report(&servers, None, local), all.concat());
        assert_eq!(
            report(&servers, Some("gw02"), local),
            "gw02  Open WebUI  http://a  reported 2026-12-26 09:40  added by hand\n"
        );
        assert_eq!(report(&servers, Some("nas01"), local), "no web pages reported by nas01\n");
        assert_eq!(report(&servers[2..], None, local), "no web pages reported\n");
    }
}
