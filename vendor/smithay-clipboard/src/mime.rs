/// Types offered for text (hyprdesk: `TEXT` and `STRING` added, for X11 clients
/// behind XWayland that know no other; wl-clipboard offers the same five).
pub static ALLOWED_MIME_TYPES: [&str; 5] =
    ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain", "TEXT", "STRING"];

/// Mime type supported by clipboard, from the best to the last resort.
#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Debug)]
pub enum MimeType {
    /// text/plain;charset=utf-8 mime type.
    ///
    /// The primary mime type used by most clients
    TextPlainUtf8 = 0,
    /// UTF8_STRING mime type.
    ///
    /// Some X11 clients are using only this mime type, so we
    /// should have it as a fallback just in case.
    Utf8String = 1,
    /// text/plain mime type.
    ///
    /// Fallback without charset parameter.
    TextPlain = 2,
    /// `TEXT` and `STRING` targets of old X11 clients: UTF-8 or Latin-1.
    X11Text = 3,
    /// Copied files without any text type (Qt): their paths, one per line.
    UriList = 4,
}

impl MimeType {
    /// The kind of an offered type, `None` if it is not text we can read.
    fn of(offered: &str) -> Option<Self> {
        match offered {
            "UTF8_STRING" => return Some(Self::Utf8String),
            "TEXT" | "STRING" => return Some(Self::X11Text),
            "text/uri-list" => return Some(Self::UriList),
            _ => (),
        }
        // `charset=UTF-8`, `; charset="utf-8"`: same type, written otherwise.
        let mut parts = offered.split(';').map(str::trim);
        if !parts.next()?.eq_ignore_ascii_case("text/plain") {
            return None;
        }
        let charset = parts.find_map(|part| {
            let (name, value) = part.split_once('=')?;
            name.trim().eq_ignore_ascii_case("charset").then(|| value.trim().trim_matches('"'))
        });
        match charset {
            None => Some(Self::TextPlain),
            Some(value) if value.eq_ignore_ascii_case("utf-8") => Some(Self::TextPlainUtf8),
            Some(value) if value.eq_ignore_ascii_case("us-ascii") => Some(Self::TextPlain),
            Some(_) => None,
        }
    }

    /// Find the best allowed mime type among the `offered_mime_types`.
    ///
    /// Returns its kind and its name as the source wrote it: this very name
    /// must be requested.
    pub fn find_allowed(offered_mime_types: &[String]) -> Option<(Self, String)> {
        offered_mime_types
            .iter()
            .filter_map(|offered| Some((Self::of(offered)?, offered)))
            .min_by_key(|(kind, _)| *kind)
            .map(|(kind, offered)| (kind, offered.clone()))
    }

    /// Text of the received bytes.
    pub fn decode(self, bytes: Vec<u8>) -> String {
        let text = match String::from_utf8(bytes) {
            Ok(text) => text,
            // ICCCM: `STRING` is Latin-1.
            Err(err) if self == Self::X11Text => {
                err.into_bytes().into_iter().map(char::from).collect()
            },
            Err(err) => String::from_utf8_lossy(err.as_bytes()).into_owned(),
        };
        match self {
            Self::TextPlainUtf8 | Self::TextPlain => normalize_to_lf(text),
            Self::Utf8String | Self::X11Text => text,
            Self::UriList => uris_to_text(&text),
        }
    }
}

/// Local paths of a `text/uri-list`, one per line; other URIs are kept.
fn uris_to_text(list: &str) -> String {
    list.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|uri| local_path(uri).unwrap_or_else(|| uri.to_owned()))
        .collect::<Vec<_>>()
        .join("\n")
}

fn local_path(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let mut bytes = Vec::with_capacity(rest.len());
    let mut left = rest.as_bytes();
    while let Some((&byte, tail)) = left.split_first() {
        left = tail;
        if byte == b'%' {
            let hex = std::str::from_utf8(tail.get(..2)?).ok()?;
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
            left = &tail[2..];
        } else {
            bytes.push(byte);
        }
    }
    // A control character in a name would be a key press in a terminal.
    String::from_utf8(bytes).ok().filter(|path| !path.chars().any(char::is_control))
}

/// Normalize CR and CRLF into LF.
///
/// 'text' mime types require CRLF line ending according to
/// RFC-2046, however the platform line terminator and what applications
/// expect is LF.
pub fn normalize_to_lf(text: String) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(offered: &[&str]) -> Option<(MimeType, String)> {
        MimeType::find_allowed(&offered.iter().map(|t| t.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn best_text_type() {
        assert_eq!(
            find(&["STRING", "text/plain", "text/html", "text/plain;charset=UTF-8"]),
            Some((MimeType::TextPlainUtf8, "text/plain;charset=UTF-8".into()))
        );
        assert_eq!(find(&["TEXT", "UTF8_STRING"]).unwrap().0, MimeType::Utf8String);
        assert_eq!(find(&["STRING"]), Some((MimeType::X11Text, "STRING".into())));
        assert_eq!(find(&["text/uri-list", "TEXT"]).unwrap().0, MimeType::X11Text);
        assert_eq!(find(&["text/uri-list"]).unwrap().0, MimeType::UriList);
        assert_eq!(find(&["text/plain;charset=utf-16", "image/png", "text/html"]), None);
    }

    #[test]
    fn decoding() {
        assert_eq!(MimeType::X11Text.decode(b"\xe9t\xe9".to_vec()), "été");
        assert_eq!(MimeType::X11Text.decode("été".into()), "été");
        assert_eq!(
            MimeType::UriList.decode(
                b"#x\r\nfile:///a%20b/%C3%A9\r\nhttps://x.org/%20\r\nfile:///c%0Ad\r\n".to_vec()
            ),
            "/a b/é\nhttps://x.org/%20\nfile:///c%0Ad"
        );
        assert_eq!(MimeType::TextPlain.decode(b"a\r\nb\rc".to_vec()), "a\nb\nc");
    }
}
