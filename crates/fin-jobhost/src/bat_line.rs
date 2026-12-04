//! The command line that runs a batch script (`.cmd`, `.bat`) in `cmd.exe`, built as Rust std
//! builds it after CVE-2024-24576 (`make_bat_command_line` with forced quotes):
//!
//! `cmd.exe /e:ON /v:OFF /d /c ""<script>" "<arg>" …"`
//!
//! - The script path is quoted; one holding `"`, `%` or `^`, or ending in `\`, is refused.
//!   `cmd.exe` expands `%VAR%` even inside the quotes (later std refuses `%` and `^` there too),
//!   so `%TEMP%\plugin.cmd` would name a different script in a process with another `TEMP`.
//! - Every argument is quoted. Inside the quotes a `"` is doubled, backslashes are doubled only
//!   before a `"` (the closing one included), and each `%` becomes `%%cd:~,%` so `cmd.exe` expands
//!   no variable (`/e:ON` makes that no-op substring work; `/v:OFF` leaves `!` alone).
//! - An argument holding CR, LF or NUL is refused: `cmd.exe` would cut the line there.
//!
//! Pure over UTF-16, so it is tested on every platform; only Windows spawns with it.

use std::io;

const QUOTE: u16 = b'"' as u16;
const BS: u16 = b'\\' as u16;
const PERCENT: u16 = b'%' as u16;
const CARET: u16 = b'^' as u16;
const CR: u16 = b'\r' as u16;
const LF: u16 = b'\n' as u16;

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, what.to_string())
}

/// The command line (no terminating NUL) for `script` with `args`.
pub(crate) fn bat_command_line(script: &[u16], args: &[Vec<u16>]) -> io::Result<Vec<u16>> {
    let mut cmd: Vec<u16> = "cmd.exe /e:ON /v:OFF /d /c \"".encode_utf16().collect();
    if script.contains(&QUOTE) || script.last() == Some(&BS) {
        return Err(invalid(
            "Windows file names may not contain `\"` or end with `\\`",
        ));
    }
    if script.contains(&0) {
        return Err(invalid("the batch script path holds a NUL"));
    }
    if script.contains(&PERCENT) || script.contains(&CARET) {
        return Err(invalid(
            "a batch script path may not contain `%` or `^`: cmd.exe would expand it",
        ));
    }
    cmd.push(QUOTE);
    cmd.extend_from_slice(script);
    cmd.push(QUOTE);
    for arg in args {
        if arg.iter().any(|&c| c == CR || c == LF) {
            return Err(invalid("batch file arguments are invalid"));
        }
        if arg.contains(&0) {
            return Err(invalid("a batch file argument holds a NUL"));
        }
        cmd.push(u16::from(b' '));
        push_arg(&mut cmd, arg);
    }
    cmd.push(QUOTE);
    Ok(cmd)
}

/// One argument, always quoted (std's `append_bat_arg` with `force_quotes`).
fn push_arg(cmd: &mut Vec<u16>, arg: &[u16]) {
    cmd.push(QUOTE);
    let mut backslashes = 0usize;
    for &x in arg {
        if x == BS {
            backslashes += 1;
        } else {
            if x == QUOTE {
                // n backslashes become 2n before an inner `"`, and the `"` is doubled.
                cmd.extend(std::iter::repeat_n(BS, backslashes));
                cmd.push(QUOTE);
            } else if x == PERCENT || x == CR {
                cmd.extend("%%cd:~,".encode_utf16());
            }
            backslashes = 0;
        }
        cmd.push(x);
    }
    // n backslashes become 2n before the closing `"`.
    cmd.extend(std::iter::repeat_n(BS, backslashes));
    cmd.push(QUOTE);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn line(script: &str, args: &[&str]) -> io::Result<String> {
        let args: Vec<Vec<u16>> = args.iter().map(|a| w(a)).collect();
        bat_command_line(&w(script), &args).map(|l| String::from_utf16(&l).unwrap())
    }

    /// A script path with spaces and parentheses is quoted, not refused; an argument holding
    /// `=` reaches `%~1` whole because it is quoted.
    #[test]
    fn script_paths_and_arguments_are_quoted() {
        assert_eq!(
            line(
                r"C:\QA (local)\plugin.cmd",
                &[r"--allow-fs-read=C:\pkg", "--warm"]
            )
            .unwrap(),
            r#"cmd.exe /e:ON /v:OFF /d /c ""C:\QA (local)\plugin.cmd" "--allow-fs-read=C:\pkg" "--warm"""#
        );
    }

    /// std's escapes: `"` doubled (with 2n backslashes before it), trailing backslashes doubled,
    /// `%` defused, an empty argument kept, and cmd's specials left inside the quotes.
    #[test]
    fn arguments_are_escaped_as_std_escapes_them() {
        let cases = [
            ("", r#""""#),
            ("plain", r#""plain""#),
            (r"C:\pkg\", r#""C:\pkg\\""#),
            (r"a\\", r#""a\\\\""#),
            (r#"a"b"#, r#""a""b""#),
            (r#"a\"b"#, r#""a\\""b""#),
            ("%PATH%", r#""%%cd:~,%PATH%%cd:~,%""#),
            ("a&b|c<d>e^f!g(h)", r#""a&b|c<d>e^f!g(h)""#),
            ("é 日本", r#""é 日本""#),
        ];
        for (arg, want) in cases {
            let got = line(r"C:\s.bat", &[arg]).unwrap();
            let want = format!(r#"cmd.exe /e:ON /v:OFF /d /c ""C:\s.bat" {want}""#);
            assert_eq!(got, want, "{arg:?}");
        }
    }

    /// What std refuses: a script path holding `"`, `%` or `^` or ending in `\`, an argument
    /// holding CR or LF, and NULs.
    #[test]
    fn std_refusals() {
        for script in [
            r#"C:\a"b.cmd"#,
            r"C:\dir\",
            r"%TEMP%\plugin.cmd",
            r"C:\a%b.cmd",
            r"C:\a^b.cmd",
        ] {
            let e = line(script, &[]).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::InvalidInput, "{script:?}");
        }
        for arg in ["a\rb", "a\nb", "\r\n", "a\0b"] {
            let e = line(r"C:\s.cmd", &[arg]).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::InvalidInput, "{arg:?}");
        }
        assert!(line("C:\\s\0.cmd", &[]).is_err());
        // What std accepts is accepted: specials, spaces and parentheses in the path, and `%`
        // or `^` in an argument (quoted and defused there).
        assert!(line(r"C:\a&b (x)\y!.cmd", &["^", "%TEMP%"]).is_ok());
    }
}
