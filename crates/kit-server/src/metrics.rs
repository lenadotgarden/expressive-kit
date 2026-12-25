//! A tiny Prometheus text registry: counters and gauges with labels, no dependency.
//!
//! The kit counts what an operator needs to see from outside (commands by tier and outcome, HTTP responses by
//! class, ops appended, outbox state, job runs) and renders it at `GET /metrics`. Apps add their own with
//! [`Metrics::inc`] and [`Metrics::set`].

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Counter,
    Gauge,
}

#[derive(Debug, Default)]
struct Inner {
    kinds: BTreeMap<String, (Kind, &'static str)>,
    values: BTreeMap<(String, String), f64>,
}

/// Metric store. Cheap to share; every call takes a short lock.
#[derive(Debug, Default)]
pub struct Metrics {
    inner: Mutex<Inner>,
}

fn label_string(labels: &[(&str, &str)]) -> String {
    if labels.is_empty() {
        return String::new();
    }
    let mut parts: Vec<String> = labels
        .iter()
        .map(|(k, v)| {
            let v = v
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\n', "\\n");
            format!("{k}=\"{v}\"")
        })
        .collect();
    parts.sort();
    format!("{{{}}}", parts.join(","))
}

impl Metrics {
    /// Add 1 to a counter.
    pub fn inc(&self, name: &str, help: &'static str, labels: &[(&str, &str)]) {
        self.add(name, help, labels, 1.0);
    }

    /// Add `by` to a counter.
    pub fn add(&self, name: &str, help: &'static str, labels: &[(&str, &str)], by: f64) {
        let mut g = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        g.kinds
            .entry(name.to_owned())
            .or_insert((Kind::Counter, help));
        *g.values
            .entry((name.to_owned(), label_string(labels)))
            .or_insert(0.0) += by;
    }

    /// Set a gauge.
    pub fn set(&self, name: &str, help: &'static str, labels: &[(&str, &str)], value: f64) {
        let mut g = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        g.kinds
            .entry(name.to_owned())
            .or_insert((Kind::Gauge, help));
        g.values
            .insert((name.to_owned(), label_string(labels)), value);
    }

    /// Current value (tests).
    pub fn get(&self, name: &str, labels: &[(&str, &str)]) -> Option<f64> {
        let g = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        g.values
            .get(&(name.to_owned(), label_string(labels)))
            .copied()
    }

    /// Prometheus text exposition format 0.0.4.
    pub fn render(&self) -> String {
        let g = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let mut out = String::new();
        for (name, (kind, help)) in &g.kinds {
            out.push_str(&format!("# HELP {name} {help}\n"));
            out.push_str(&format!(
                "# TYPE {name} {}\n",
                if *kind == Kind::Counter {
                    "counter"
                } else {
                    "gauge"
                }
            ));
            for ((n, labels), v) in &g.values {
                if n == name {
                    if v.fract() == 0.0 && v.abs() < 1e15 {
                        out.push_str(&format!("{name}{labels} {}\n", *v as i64));
                    } else {
                        out.push_str(&format!("{name}{labels} {v}\n"));
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counters_gauges_and_labels_render_as_prometheus_text() {
        let m = Metrics::default();
        m.inc(
            "kit_commands_total",
            "Commands run.",
            &[("tier", "draft"), ("outcome", "ok")],
        );
        m.inc(
            "kit_commands_total",
            "Commands run.",
            &[("outcome", "ok"), ("tier", "draft")],
        );
        m.inc(
            "kit_commands_total",
            "Commands run.",
            &[("tier", "read"), ("outcome", "err")],
        );
        m.set("kit_ops", "Ops in memory.", &[], 12.0);
        m.set("kit_ops", "Ops in memory.", &[], 13.0);
        m.set("kit_ratio", "A ratio.", &[("q", "a\"b")], 0.5);
        assert_eq!(
            m.get(
                "kit_commands_total",
                &[("tier", "draft"), ("outcome", "ok")]
            ),
            Some(2.0)
        );
        let t = m.render();
        assert!(t.contains("# TYPE kit_commands_total counter\n"), "{t}");
        assert!(
            t.contains("kit_commands_total{outcome=\"ok\",tier=\"draft\"} 2\n"),
            "{t}"
        );
        assert!(
            t.contains("kit_commands_total{outcome=\"err\",tier=\"read\"} 1\n"),
            "{t}"
        );
        assert!(t.contains("# TYPE kit_ops gauge\nkit_ops 13\n"), "{t}");
        assert!(t.contains("kit_ratio{q=\"a\\\"b\"} 0.5\n"), "{t}");
    }
}
