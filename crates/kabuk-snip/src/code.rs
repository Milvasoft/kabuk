//! What a QR code found in a picture holds, and so what can be done with it.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Code {
    /// Opened in the browser; only the web's own schemes, so a code cannot start a
    /// program through another.
    Link(String),
    Email(String),
    Phone(String),
    Text(String),
}

/// `s` without `prefix`, whatever its letters' case.
fn after<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| &s[prefix.len()..])
}

pub fn read(payload: &str) -> Code {
    let s = payload.trim();
    let one_word = !s.is_empty() && !s.chars().any(|c| c.is_whitespace() || c.is_control());
    if one_word
        && ["https://", "http://"]
            .iter()
            .any(|p| after(s, p).is_some_and(|rest| !rest.is_empty()))
    {
        return Code::Link(s.to_string());
    }
    if let Some(mail) = after(s, "mailto:") {
        let mail = mail.split('?').next().unwrap_or_default();
        if crate::words::is_email(mail) {
            return Code::Email(mail.to_string());
        }
    }
    if crate::words::is_email(s) {
        return Code::Email(s.to_string());
    }
    if let Some(phone) = after(s, "tel:").filter(|p| crate::words::is_phone(p)) {
        return Code::Phone(phone.to_string());
    }
    Code::Text(payload.to_string())
}

#[cfg(test)]
mod tests {
    //! Edge cases: capital schemes (codes often are), a scheme that would start a
    //! program, a link with text after it, nothing after the scheme.
    use super::*;

    #[test]
    fn codes_are_told_apart() {
        assert_eq!(
            read("HTTPS://EXAMPLE.COM/A"),
            Code::Link("HTTPS://EXAMPLE.COM/A".into())
        );
        assert_eq!(read("mailto:a@b.co?subject=x"), Code::Email("a@b.co".into()));
        assert_eq!(read("a@b.co"), Code::Email("a@b.co".into()));
        assert_eq!(read("tel:+90 555 123 45 67"), Code::Phone("+90 555 123 45 67".into()));
    }

    #[test]
    fn anything_else_is_only_text() {
        for s in [
            "ms-settings:about",
            "file:///c:/a.exe",
            "javascript:alert(1)",
            "https://",
            "https://a.b rest",
            "tel:evil",
            "WIFI:S:x;;",
            "",
        ] {
            assert_eq!(read(s), Code::Text(s.into()), "{s}");
        }
    }
}
