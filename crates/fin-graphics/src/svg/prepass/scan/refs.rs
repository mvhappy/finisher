//! Character and predefined entity references, decoded as roxmltree decodes them in text and
//! attribute values (6D Task 14 re-review of fd583fd4, S5): `&#58;` is a `:` to simplecss and
//! `&#97;` the id `a`, so the scan counts what the parser will see, not the raw bytes. Only these
//! references exist: `<!ENTITY` and internal DTD subsets are refused before the scan reads on.

use std::borrow::Cow;

/// `v` with its references decoded (borrowed when it holds no `&`). One pass, as roxmltree's:
/// `&amp;#58;` is the text `&#58;`. A malformed or unknown reference is kept as written (roxmltree
/// refuses the document).
pub(super) fn decode(v: &[u8]) -> Cow<'_, [u8]> {
    let Some(first) = memchr::memchr(b'&', v) else {
        return Cow::Borrowed(v);
    };
    let mut out = Vec::with_capacity(v.len());
    out.extend_from_slice(&v[..first]);
    let mut i = first;
    while i < v.len() {
        if v[i] != b'&' {
            let next = memchr::memchr(b'&', &v[i..]).map_or(v.len(), |k| i + k);
            out.extend_from_slice(&v[i..next]);
            i = next;
            continue;
        }
        match reference(&v[i..]) {
            Some((c, len)) => {
                let mut buf = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                i += len;
            }
            None => {
                out.push(b'&');
                i += 1;
            }
        }
    }
    Cow::Owned(out)
}

/// The reference at the start of `v` (which starts with `&`): its character and length, as
/// roxmltree's `consume_reference` reads it (`&#x` in lower case only, any number of digits, a
/// code point that is no `char` read as U+FFFD).
fn reference(v: &[u8]) -> Option<(char, usize)> {
    let rest = &v[1..];
    if rest.first() == Some(&b'#') {
        let (from, radix) = if rest.get(1) == Some(&b'x') {
            (2, 16)
        } else {
            (1, 10)
        };
        let digits = rest[from..]
            .iter()
            .take_while(|b| (**b as char).is_digit(radix))
            .count();
        if digits == 0 || rest.get(from + digits) != Some(&b';') {
            return None;
        }
        let text = std::str::from_utf8(&rest[from..from + digits]).ok()?;
        let n = u32::from_str_radix(text.trim_start_matches('0'), radix)
            .ok()
            .or_else(|| text.bytes().all(|b| b == b'0').then_some(0))?;
        let c = char::from_u32(n).unwrap_or('\u{FFFD}');
        return Some((c, 1 + from + digits + 1));
    }
    let end = rest.iter().take(5).position(|&b| b == b';')?;
    let c = match &rest[..end] {
        b"lt" => '<',
        b"gt" => '>',
        b"amp" => '&',
        b"apos" => '\'',
        b"quot" => '"',
        _ => return None,
    };
    Some((c, end + 2))
}

#[cfg(test)]
mod tests {
    use super::decode;

    #[test]
    fn references_decode_as_the_parser_reads_them() {
        assert_eq!(
            &*decode(b"a&#58;b&#x7B;&#X3A;&lt;&amp;#58;&x;&#00000000000000000000058;&#58"),
            b"a:b{&#X3A;<&#58;&x;:&#58"
        );
        assert_eq!(&*decode("&#233;".as_bytes()), "é".as_bytes());
        assert!(matches!(decode(b"plain"), std::borrow::Cow::Borrowed(_)));
    }
}
