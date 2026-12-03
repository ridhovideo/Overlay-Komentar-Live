//! Fungsi kecil yang dipakai banyak modul.

/// Ambil `key=value` pertama dari nilai header Set-Cookie ("a=b; Path=/" -> "a=b").
pub fn first_cookie_pair(header: &str) -> Option<String> {
    let pair = header.split(';').next()?.trim();
    let (name, value) = pair.split_once('=')?;
    if name.is_empty() {
        None
    } else {
        Some(format!("{name}={value}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookie_pair() {
        assert_eq!(
            first_cookie_pair("ttwid=abc%3D; Path=/; Secure").as_deref(),
            Some("ttwid=abc%3D")
        );
        assert_eq!(first_cookie_pair("; x"), None);
    }
}
