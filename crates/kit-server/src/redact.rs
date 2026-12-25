//! Log redaction: a hook that rewrites every log line before it is written, so secrets and sensitive values
//! never reach a file or a collector.
//!
//! The kit ships [`redact_tokens`] (bearer tokens and the app's own token prefix). Apps add their own rules (card
//! and account numbers, amounts) and combine them with [`compose`]. The hook sees the whole formatted line, JSON or
//! text, so it also covers values that arrive through `tracing` fields.

use std::io::Write;
use std::sync::Arc;

/// A line rewriter.
pub type Redactor = Arc<dyn Fn(&str) -> String + Send + Sync>;

const B32: &[u8] = b"abcdefghijklmnopqrstuvwxyz234567";

/// Replace secrets of the kit's token format: \`Bearer <anything>\` and \`<prefix><52 base32 characters>\`.
pub fn redact_tokens(prefix: &str, line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let rest = &line[i..];
        if let Some(r) = strip_ci(rest, "bearer ") {
            let take = r
                .find(|c: char| c.is_whitespace() || c == '"' || c == '\\' || c == ',')
                .unwrap_or(r.len());
            out.push_str(&line[i..i + (rest.len() - r.len())]);
            out.push_str("[redacted]");
            i += rest.len() - r.len() + take;
        } else if !prefix.is_empty()
            && rest.starts_with(prefix)
            && rest[prefix.len()..]
                .bytes()
                .take_while(|b| B32.contains(b))
                .count()
                >= 20
        {
            let n = rest[prefix.len()..]
                .bytes()
                .take_while(|b| B32.contains(b))
                .count();
            out.push_str(prefix);
            out.push_str("[redacted]");
            i += prefix.len() + n;
        } else {
            let ch = rest.chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn strip_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    s.get(..prefix.len())
        .filter(|head| head.eq_ignore_ascii_case(prefix))
        .map(|_| &s[prefix.len()..])
}

/// Apply several redactors in order.
pub fn compose(list: Vec<Redactor>) -> Redactor {
    Arc::new(move |line| {
        let mut s = line.to_owned();
        for r in &list {
            s = r(&s);
        }
        s
    })
}

/// A `tracing_subscriber` writer factory that redacts each write.
#[derive(Clone)]
pub struct RedactingWriter<W> {
    inner: W,
    redactor: Redactor,
}

impl<W> RedactingWriter<W> {
    /// Wrap a writer factory (for example `std::io::stderr`).
    pub fn new(inner: W, redactor: Redactor) -> Self {
        Self { inner, redactor }
    }
}

/// The per event writer.
pub struct RedactingGuard<W: Write> {
    inner: W,
    redactor: Redactor,
}

impl<W: Write> Write for RedactingGuard<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let text = String::from_utf8_lossy(buf);
        let clean = (self.redactor)(&text);
        self.inner.write_all(clean.as_bytes())?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

impl<'a, W> tracing_subscriber::fmt::MakeWriter<'a> for RedactingWriter<W>
where
    W: tracing_subscriber::fmt::MakeWriter<'a>,
{
    type Writer = RedactingGuard<W::Writer>;
    fn make_writer(&'a self) -> Self::Writer {
        RedactingGuard {
            inner: self.inner.make_writer(),
            redactor: self.redactor.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_and_bearer_headers_disappear() {
        let secret = format!(
            "cnt_{}",
            "abcdefghijklmnopqrstuvwxyz234567abcdefghijklmnopqrst"
        );
        let line = format!(
            "{{\"msg\":\"auth\",\"authorization\":\"Bearer {secret}\",\"t\":\"{secret}\",\"ok\":true}}"
        );
        let out = redact_tokens("cnt_", &line);
        assert!(!out.contains("abcdefghij"), "{out}");
        assert!(out.contains("Bearer [redacted]"), "{out}");
        assert!(out.contains("cnt_[redacted]"), "{out}");
        assert!(out.ends_with("\"ok\":true}"), "{out}");
    }

    #[test]
    fn short_lookalikes_and_other_text_are_left_alone() {
        let line = "cnt_abc is a counter id, café, 12.50 EUR";
        assert_eq!(redact_tokens("cnt_", line), line);
        assert_eq!(redact_tokens("", "Bearer"), "Bearer");
    }

    #[test]
    #[allow(clippy::items_after_statements)]
    fn composed_redactors_run_in_order_and_the_writer_applies_them() {
        let digits: Redactor = Arc::new(|l| l.replace("4242", "####"));
        let red = compose(vec![digits, Arc::new(|l: &str| l.to_uppercase())]);
        assert_eq!(red("card 4242"), "CARD ####");
        let sink = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
        #[derive(Clone)]
        struct Sink(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
        impl Write for Sink {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mk = Sink(sink.clone());
        let w = RedactingWriter::new(move || mk.clone(), red);
        {
            use tracing_subscriber::fmt::MakeWriter;
            let mut g = w.make_writer();
            g.write_all(b"pay 4242 now").unwrap();
        }
        assert_eq!(
            String::from_utf8(sink.lock().unwrap().clone()).unwrap(),
            "PAY #### NOW"
        );
    }
}
