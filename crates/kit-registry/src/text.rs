//! Generic checks of the text a caller sends: control characters and length. Run by the registry on every command
//! input (see [`crate::CommandSet::text_policy`]), so a domain does not repeat them per field.

use serde_json::Value;

/// What a command input may contain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextPolicy {
    /// Refuse control characters (see [`is_forbidden_char`]).
    pub reject_controls: bool,
    /// Longest string, in characters, of any value or key of the input. `0` means no limit.
    pub max_chars: usize,
}

impl Default for TextPolicy {
    /// Controls refused, strings capped at 100 000 characters (a bound, not a business rule: a domain narrows it).
    fn default() -> Self {
        TextPolicy {
            reject_controls: true,
            max_chars: 100_000,
        }
    }
}

/// Why a text was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextProblem {
    /// Where, as a JSON pointer (`/lines/0/description`).
    pub path: String,
    /// What is wrong (no part of the text itself).
    pub reason: String,
}

impl std::fmt::Display for TextProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.path, self.reason)
    }
}

/// Whether `c` may not appear in a text: C0 controls except tab, newline and carriage return, DEL, C1 controls, the
/// bidirectional overrides and isolates (they reorder what a reader sees), line and paragraph separators, the byte
/// order mark and the interlinear annotation characters.
pub const fn is_forbidden_char(c: char) -> bool {
    match c {
        '\t' | '\n' | '\r' => false,
        '\u{0}'..='\u{1f}'
        | '\u{7f}'..='\u{9f}'
        | '\u{202a}'..='\u{202e}'
        | '\u{2066}'..='\u{2069}'
        | '\u{2028}'
        | '\u{2029}'
        | '\u{feff}'
        | '\u{fff9}'..='\u{fffb}' => true,
        _ => false,
    }
}

/// The first forbidden character of `s`, if any.
pub fn first_forbidden(s: &str) -> Option<char> {
    s.chars().find(|c| is_forbidden_char(*c))
}

fn escape_pointer(s: &str) -> String {
    s.replace('~', "~0").replace('/', "~1")
}

fn check_str(s: &str, path: &str, p: &TextPolicy) -> Result<(), TextProblem> {
    if p.reject_controls && first_forbidden(s).is_some() {
        return Err(TextProblem {
            path: path.to_owned(),
            reason: "contains a control character".into(),
        });
    }
    if p.max_chars > 0 && s.chars().count() > p.max_chars {
        return Err(TextProblem {
            path: path.to_owned(),
            reason: format!("longer than {} characters", p.max_chars),
        });
    }
    Ok(())
}

/// Check every string (and object key) of `v` against `p`.
///
/// # Errors
/// The first offending path.
pub fn check_value(v: &Value, p: &TextPolicy) -> Result<(), TextProblem> {
    fn go(v: &Value, path: &str, p: &TextPolicy) -> Result<(), TextProblem> {
        match v {
            Value::String(s) => check_str(s, path, p),
            Value::Array(a) => a
                .iter()
                .enumerate()
                .try_for_each(|(i, x)| go(x, &format!("{path}/{i}"), p)),
            Value::Object(m) => m.iter().try_for_each(|(k, x)| {
                let here = format!("{path}/{}", escape_pointer(k));
                check_str(k, &here, p)?;
                go(x, &here, p)
            }),
            _ => Ok(()),
        }
    }
    go(v, "", p)
}

/// Pointers of the string values of `v` whose object key is one of `keys` (outside text a model must treat as data).
pub fn paths_of_keys(v: &Value, keys: &[&str]) -> Vec<String> {
    fn go(v: &Value, path: &str, keys: &[&str], key: Option<&str>, out: &mut Vec<String>) {
        match v {
            Value::String(_) => {
                if key.is_some_and(|k| keys.contains(&k)) {
                    out.push(path.to_owned());
                }
            }
            Value::Array(a) => {
                for (i, x) in a.iter().enumerate() {
                    go(x, &format!("{path}/{i}"), keys, key, out);
                }
            }
            Value::Object(m) => {
                for (k, x) in m {
                    go(
                        x,
                        &format!("{path}/{}", escape_pointer(k)),
                        keys,
                        Some(k),
                        out,
                    );
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    go(v, "", keys, None, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn controls_are_refused_and_whitespace_is_kept() {
        let p = TextPolicy::default();
        for bad in [
            "a\u{0}b",
            "\u{1b}[31m",
            "\u{7}",
            "\u{7f}",
            "\u{85}",
            "\u{202e}x",
        ] {
            assert!(check_value(&json!({ "a": [bad] }), &p).is_err(), "{bad:?}");
        }
        for ok in [
            "ligne\nsuivante",
            "a\tb",
            "x\r\ny",
            "Étude (été) #12",
            "日本語",
        ] {
            assert!(check_value(&json!({ "a": ok }), &p).is_ok(), "{ok:?}");
        }
    }

    #[test]
    fn the_path_of_the_problem_is_a_pointer_without_the_text() {
        let e =
            check_value(&json!({"lines": [{"d": "x\u{0}"}]}), &TextPolicy::default()).unwrap_err();
        assert_eq!(e.path, "/lines/0/d");
        assert!(!e.reason.contains('x'));
    }

    #[test]
    fn long_strings_and_keys_are_capped() {
        let p = TextPolicy {
            reject_controls: true,
            max_chars: 5,
        };
        assert!(check_value(&json!("abcde"), &p).is_ok());
        assert!(check_value(&json!(["abcdef"]), &p).is_err());
        assert!(check_value(&json!({"abcdef": 1}), &p).is_err());
    }

    #[test]
    fn paths_of_keys_lists_the_outside_text() {
        let v = json!({"label": "a", "n": 1, "rows": [{"memo": "b", "x": "c"}]});
        assert_eq!(
            paths_of_keys(&v, &["label", "memo"]),
            vec!["/label", "/rows/0/memo"]
        );
    }
}
