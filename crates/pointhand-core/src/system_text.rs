// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Pure helpers for the native system tools: name patterns, text decoding,
//! secret masking and limits. No Windows calls, so they test anywhere.

/// Largest file `fs_read` returns, and its default.
pub const READ_MAX_BYTES: usize = 256 * 1024;
pub const READ_DEFAULT_BYTES: usize = 64 * 1024;
/// `fs_list` and `fs_search` caps.
pub const LIST_MAX: usize = 500;
pub const SEARCH_MAX_RESULTS: usize = 200;
pub const SEARCH_MAX_DEPTH: usize = 8;
pub const SEARCH_MAX_VISITED: usize = 20_000;
/// Largest text `fs_write` / `fs_append` accept.
pub const WRITE_MAX_BYTES: usize = 1024 * 1024;

/// Case-insensitive `*` / `?` match on a file name.
pub fn glob_match(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let n: Vec<char> = name.to_lowercase().chars().collect();
    let (mut pi, mut ni) = (0usize, 0usize);
    let (mut star, mut mark) = (None::<usize>, 0usize);
    while ni < n.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ni;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Text from file bytes: UTF-8 (with or without BOM) or UTF-16 with a BOM.
/// Returns the encoding name, or an error for binary data.
pub fn decode_text(bytes: &[u8]) -> Result<(String, &'static str), String> {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return Ok((String::from_utf8_lossy(rest).into_owned(), "utf-8-bom"));
    }
    let utf16 = |rest: &[u8], le: bool| {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| {
                if le {
                    u16::from_le_bytes([c[0], c[1]])
                } else {
                    u16::from_be_bytes([c[0], c[1]])
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return Ok((utf16(rest, true), "utf-16le"));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return Ok((utf16(rest, false), "utf-16be"));
    }
    if bytes.iter().take(8192).any(|b| *b == 0) {
        return Err("binary_file: this file is not text".into());
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => Ok((s.to_string(), "utf-8")),
        // A cut in the middle of a character at the size cap is fine.
        Err(e) if e.error_len().is_none() => Ok((
            String::from_utf8_lossy(&bytes[..e.valid_up_to()]).into_owned(),
            "utf-8",
        )),
        Err(_) => Ok((String::from_utf8_lossy(bytes).into_owned(), "windows-1252?")),
    }
}

const SECRET_WORDS: &[&str] = &[
    "password",
    "passwd",
    "pwd",
    "secret",
    "token",
    "apikey",
    "api_key",
    "api-key",
    "credential",
    "private_key",
    "privatekey",
    "auth",
    "cookie",
    "session",
    "connectionstring",
    "sifre",
    "şifre",
    "parola",
];

/// True when a variable or value name looks like it holds a secret.
pub fn is_secret_name(name: &str) -> bool {
    let n = name.to_lowercase();
    SECRET_WORDS.iter().any(|w| n.contains(w)) || n.ends_with("_key") || n.ends_with("key_id")
}

/// True when a value itself looks like a key or token (long, no spaces,
/// mixed letters and digits, or a known prefix).
pub fn looks_like_secret(value: &str) -> bool {
    let v = value.trim();
    const PREFIXES: &[&str] = &[
        "sk-",
        "sk_",
        "ghp_",
        "gho_",
        "github_pat_",
        "xox",
        "AKIA",
        "AIza",
        "eyJ",
    ];
    if PREFIXES.iter().any(|p| v.starts_with(p)) && v.len() >= 16 {
        return true;
    }
    v.len() >= 32
        && !v.contains(char::is_whitespace)
        && !v.contains(['\\', '/', ';'])
        && v.chars().any(|c| c.is_ascii_digit())
        && v.chars().any(|c| c.is_ascii_alphabetic())
}

pub const MASK: &str = "••••••";

/// The value to show for `name`: masked when it looks secret.
pub fn masked(name: &str, value: &str) -> String {
    if is_secret_name(name) || looks_like_secret(value) {
        MASK.into()
    } else {
        value.to_string()
    }
}

/// Only http and https open in the browser.
pub fn is_web_url(url: &str) -> bool {
    let u = url.trim().to_ascii_lowercase();
    (u.starts_with("https://") || u.starts_with("http://"))
        && u.len() > 8
        && !u.contains(char::is_whitespace)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs() {
        assert!(glob_match("*.PDF", "rapor.pdf"));
        assert!(glob_match("fatura-??.txt", "Fatura-12.txt"));
        assert!(glob_match("*", ""));
        assert!(glob_match("a*b*c", "aXXbYc"));
        assert!(!glob_match("*.pdf", "rapor.pdf.exe"));
        assert!(!glob_match("a?c", "ac"));
        assert!(glob_match("şirket*", "Şirket.docx"));
    }

    #[test]
    fn decodes_utf8_utf16_and_refuses_binary() {
        assert_eq!(
            decode_text("merhaba dünya".as_bytes()).unwrap(),
            ("merhaba dünya".into(), "utf-8")
        );
        assert_eq!(
            decode_text(&[0xEF, 0xBB, 0xBF, b'h', b'i']).unwrap().1,
            "utf-8-bom"
        );
        let le = [0xFF, 0xFE, b'h', 0, b'i', 0];
        assert_eq!(decode_text(&le).unwrap(), ("hi".into(), "utf-16le"));
        let be = [0xFE, 0xFF, 0, b'h', 0, b'i'];
        assert_eq!(decode_text(&be).unwrap(), ("hi".into(), "utf-16be"));
        assert!(decode_text(&[b'M', b'Z', 0, 0, 3])
            .unwrap_err()
            .starts_with("binary_file"));
        // A cut in the middle of "ü" at the cap.
        let cut = &"aü".as_bytes()[..2];
        assert_eq!(decode_text(cut).unwrap().0, "a");
    }

    #[test]
    fn masks_secrets_only() {
        assert_eq!(masked("OPENAI_API_KEY", "abc"), MASK);
        assert_eq!(masked("GITHUB_TOKEN", "x"), MASK);
        assert_eq!(masked("Sifre", "1234"), MASK);
        assert_eq!(
            masked("PATH", "C:\\Windows;C:\\Tools"),
            "C:\\Windows;C:\\Tools"
        );
        assert_eq!(masked("USERNAME", "ishak"), "ishak");
        assert_eq!(masked("X", "sk-proj-abcdefghijklmnop"), MASK);
        assert_eq!(masked("X", "a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7"), MASK);
        assert_eq!(
            masked(
                "PROCESSOR_IDENTIFIER",
                "Intel64 Family 6 Model 154 Stepping 4, GenuineIntel"
            ),
            "Intel64 Family 6 Model 154 Stepping 4, GenuineIntel"
        );
    }

    #[test]
    fn only_web_urls() {
        assert!(is_web_url("https://noniux.com"));
        assert!(is_web_url("http://localhost:3000/x"));
        assert!(!is_web_url("file:///C:/Windows/system32/calc.exe"));
        assert!(!is_web_url("javascript:alert(1)"));
        assert!(!is_web_url("https://"));
        assert!(!is_web_url("https://a b"));
    }
}
