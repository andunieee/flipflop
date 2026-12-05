//! Small display helpers shared by the GUI and the CLI.

use chrono::{Local, TimeZone};

/// `1.5 MB`, `300 B`.
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    match unit {
        0 => format!("{bytes} B"),
        _ if value >= 100.0 => format!("{value:.0} {}", UNITS[unit]),
        _ => format!("{value:.1} {}", UNITS[unit]),
    }
}

/// `14:02` for today, `Oct 3, 14:02` otherwise (local time).
pub fn time(millis: i64) -> String {
    let Some(t) = Local.timestamp_millis_opt(millis).single() else {
        return String::new();
    };
    if t.date_naive() == Local::now().date_naive() {
        t.format("%H:%M").to_string()
    } else {
        t.format("%b %-d, %H:%M").to_string()
    }
}

/// A single token that looks like a web link.
pub fn is_link(text: &str) -> bool {
    let t = text.trim();
    (t.starts_with("http://") || t.starts_with("https://")) && !t.contains(char::is_whitespace)
}

/// `text` cut into pieces in order, each flagged when it is a web link: `see https://a.b.` is
/// `see `, `https://a.b` (a link) and `.`. Punctuation closing a sentence is left out of the link,
/// and so is a `)` it did not open.
pub fn links(text: &str) -> Vec<(&str, bool)> {
    let mut pieces = Vec::new();
    let mut rest = text;
    while let Some(start) = ["http://", "https://"]
        .iter()
        .filter_map(|scheme| rest.find(scheme))
        .min()
    {
        let tail = &rest[start..];
        let mut end = tail.find(char::is_whitespace).unwrap_or(tail.len());
        while let Some(last) = tail[..end].chars().last() {
            let unopened =
                last == ')' && tail[..end].matches('(').count() < tail[..end].matches(')').count();
            if !(".,;:!?'\"".contains(last) || unopened) {
                break;
            }
            end -= last.len_utf8();
        }
        let scheme = tail.find("//").unwrap() + 2;
        if end <= scheme {
            // A bare scheme: nothing to open, so it stays text.
            pieces.push((&rest[..start + scheme], false));
            rest = &tail[scheme..];
            continue;
        }
        if start > 0 {
            pieces.push((&rest[..start], false));
        }
        pieces.push((&tail[..end], true));
        rest = &tail[end..];
    }
    if !rest.is_empty() {
        pieces.push((rest, false));
    }
    pieces
}

/// A peer passed on in a text, for whoever reads it to pair with.
#[derive(Debug, Clone, PartialEq)]
pub struct SharedPeer {
    /// Its key (the endpoint id).
    pub key: String,
    /// The name it uses for itself.
    pub name: String,
    /// What the sender calls it, if they renamed it.
    pub alias: Option<String>,
    /// The relay the sender reached it through, a hint for dialing it.
    pub relay: Option<String>,
}

const SHARED_PEER: &str = "FlipFlop peer: ";

/// The text a shared peer is sent as, readable as it is where it is not shown as a peer:
///
/// ```text
/// FlipFlop peer: Anna
/// name: anna-laptop (linux)
/// alias: Anna
/// key: 3b6a27bcceb6a42d62a3a8d02a6f0d73653215771de243a63ac048a18b59da29
/// relay: https://relay.example/
/// ```
pub fn shared_peer(peer: &SharedPeer) -> String {
    let title = peer.alias.as_deref().unwrap_or(&peer.name);
    let alias = peer
        .alias
        .as_ref()
        .map(|a| format!("alias: {a}\n"))
        .unwrap_or_default();
    let relay = peer
        .relay
        .as_ref()
        .map(|r| format!("\nrelay: {r}"))
        .unwrap_or_default();
    format!(
        "{SHARED_PEER}{title}\nname: {}\n{alias}key: {}{relay}",
        peer.name, peer.key
    )
}

/// The peer in a text made by [`shared_peer`], if that is what it is.
pub fn parse_shared_peer(text: &str) -> Option<SharedPeer> {
    let mut lines = text.trim().lines();
    lines.next()?.strip_prefix(SHARED_PEER)?;
    let (mut key, mut name, mut alias, mut relay) = (None, None, None, None);
    for line in lines {
        let (field, value) = line.split_once(": ")?;
        let value = Some(value.trim().to_owned()).filter(|v| !v.is_empty());
        match field {
            "key" => key = value,
            "name" => name = value,
            "alias" => alias = value,
            "relay" => relay = value,
            _ => return None,
        }
    }
    let key = key.filter(|k| !k.contains(char::is_whitespace))?;
    Some(SharedPeer {
        key,
        name: name?,
        alias,
        relay,
    })
}

/// `AB` for "Anna's Box", `P` for "parents".
pub fn initials(name: &str) -> String {
    let mut words = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty());
    let first = words.next().and_then(|w| w.chars().next());
    let second = words.next().and_then(|w| w.chars().next());
    first
        .into_iter()
        .chain(second)
        .flat_map(char::to_uppercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(size(0), "0 B");
        assert_eq!(size(999), "999 B");
        assert_eq!(size(1_500), "1.5 KB");
        assert_eq!(size(250_000_000), "250 MB");
        assert!(is_link("https://example.com/a?b=c"));
        assert!(!is_link("see https://example.com"));
        assert_eq!(links("no links"), [("no links", false)]);
        assert_eq!(
            links("see https://a.b/c?d=e, or (http://x.y/z_(1)).\nhttps://"),
            [
                ("see ", false),
                ("https://a.b/c?d=e", true),
                (", or (", false),
                ("http://x.y/z_(1)", true),
                (").\nhttps://", false),
            ]
        );
        assert_eq!(links("https://a.b"), [("https://a.b", true)]);
    }

    #[test]
    fn shared_peers_read_back() {
        let anna = SharedPeer {
            key: "3b6a27bc".into(),
            name: "anna-laptop (linux)".into(),
            alias: Some("Anna".into()),
            relay: Some("https://relay.example/".into()),
        };
        assert_eq!(parse_shared_peer(&shared_peer(&anna)), Some(anna.clone()));
        let own = SharedPeer {
            alias: None,
            relay: None,
            ..anna
        };
        assert_eq!(
            shared_peer(&own),
            "FlipFlop peer: anna-laptop (linux)\nname: anna-laptop (linux)\nkey: 3b6a27bc"
        );
        assert_eq!(parse_shared_peer(&shared_peer(&own)), Some(own));
        // Anything else typed in is just a text.
        assert_eq!(parse_shared_peer("FlipFlop peer: x\nname: x"), None);
        assert_eq!(
            parse_shared_peer("FlipFlop peer: x\nname: x\nkey: a\nand more"),
            None
        );
        assert_eq!(parse_shared_peer("hello"), None);
        assert_eq!(initials("Anna's Box"), "AS");
        assert_eq!(initials("parents"), "P");
        assert_eq!(initials(""), "");
    }
}
