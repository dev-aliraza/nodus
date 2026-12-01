//! What a session's status line reports, as the card shows it: the model and
//! its effort, how full the context window is, the cost and how long the
//! session has run; and the account's usage limits, which rails pause at
//! (spec 23 RAIL-091), as a server's pool reads them (SRV-102, SRV-103).
//!
//! Every Claude process the app starts sends its status line to the session
//! host instead of drawing it (the `--settings` from [`crate::hooks`]), and the
//! host passes it on as a `StatusLine` event. The status machine keeps the
//! latest report per session ([`crate::hooks::StatusMachine::usage`]); this
//! module reads one. Ports the status line half of `src/main/hooks.ts`.

use nodus_domain::SessionUsage;
use nodus_domain::js;
use nodus_domain::json::number_to_string;
use serde_json::Value;

use crate::jsvalue::{finite, get, or, path, string, truthy};

/// A status line report as usage, stamped with when it was reported
/// (HOST-166). Fields that aren't numbers, or are missing, are left out.
pub fn to_usage(payload: &Value, at: f64) -> SessionUsage {
    // HOST-167: `payload.model ?? {}`, so a model that is anything but an
    // object has no name.
    let model = get(payload, "model");
    let name = or(
        model.and_then(|m| get(m, "display_name")),
        model.and_then(|m| get(m, "id")),
    );
    let model = truthy(name).then(|| string(name)).filter(|s| !s.is_empty());
    // MODEL-012: `effort.level`, when the model takes one.
    let effort = path(payload, &["effort", "level"])
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    // HOST-168: what the next request sends, the reply's input cached or not.
    // Absent before the first reply, when Claude reports null.
    let context = get(payload, "context_window");
    let current = context.and_then(|c| get(c, "current_usage"));
    let context_tokens = match current {
        Some(current @ (Value::Object(_) | Value::Array(_))) => Some(
            finite(get(current, "input_tokens")).unwrap_or(0.0)
                + finite(get(current, "cache_creation_input_tokens")).unwrap_or(0.0)
                + finite(get(current, "cache_read_input_tokens")).unwrap_or(0.0),
        ),
        _ => None,
    };
    // HOST-169: the share Claude gives, else worked out from the size.
    let context_size = finite(context.and_then(|c| get(c, "context_window_size")));
    let context_percent =
        finite(context.and_then(|c| get(c, "used_percentage"))).or_else(|| match (context_tokens, context_size) {
            (Some(tokens), Some(size)) if size != 0.0 => Some(tokens / size * 100.0),
            _ => None,
        });

    // HOST-170
    SessionUsage {
        model,
        effort,
        context_percent,
        context_tokens,
        context_size,
        cost_usd: finite(path(payload, &["cost", "total_cost_usd"])),
        duration_ms: finite(path(payload, &["cost", "total_duration_ms"])),
        at,
    }
}

/// How long a limit lasts when its window's reset isn't known (SRV-103).
pub const LIMIT_UNKNOWN_MS: f64 = 60.0 * 60.0 * 1000.0;
/// The furthest ahead a window resets: Claude's longest is a week (SRV-106).
pub const RESET_AHEAD_MS: f64 = 7.0 * 24.0 * 60.0 * 60.0 * 1000.0;

/// One of the account's usage windows, from a status line's `rate_limits`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RateWindow {
    /// 0 to 100.
    pub used_percentage: f64,
    /// When the window starts over, in milliseconds since the epoch.
    pub resets_at: Option<f64>,
}

impl RateWindow {
    /// A window as a status line gives it (`used_percentage`, `resets_at` in
    /// seconds), its reset never more than a week ahead. None without a
    /// usable percentage.
    fn read(value: Option<&Value>, now: f64) -> Option<Self> {
        let used = value?.get("used_percentage").and_then(Value::as_f64)?;
        if !used.is_finite() {
            return None;
        }
        let resets_at = value?
            .get("resets_at")
            .and_then(Value::as_f64)
            .filter(|at| at.is_finite() && *at > 0.0)
            .map(|at| (at * 1000.0).min(now + RESET_AHEAD_MS));
        Some(Self {
            used_percentage: used.clamp(0.0, 100.0),
            resets_at,
        })
    }
}

/// The account's usage limits, as the last status lines reported them
/// (`rate_limits.five_hour` and `seven_day`), the way a server's pool keeps
/// each account's (SRV-102).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RateLimits {
    pub five_hour: Option<RateWindow>,
    pub seven_day: Option<RateWindow>,
}

impl RateLimits {
    /// The windows a status line reports; None when it reports neither.
    pub fn from_status_line(payload: &Value, now: f64) -> Option<Self> {
        let limits = payload.get("rate_limits").filter(|l| l.is_object())?;
        let read = Self {
            five_hour: RateWindow::read(limits.get("five_hour"), now),
            seven_day: RateWindow::read(limits.get("seven_day"), now),
        };
        (read.five_hour.is_some() || read.seven_day.is_some()).then_some(read)
    }

    /// A newer report's windows over these; one it doesn't give stays.
    pub fn merge(&mut self, newer: Self) {
        self.five_hour = newer.five_hour.or(self.five_hour);
        self.seven_day = newer.seven_day.or(self.seven_day);
    }

    /// SRV-103, RAIL-091: until when the limit holds: the week's reset when
    /// the week is used up, else the five hours', else an hour from now,
    /// and never more than a week off.
    pub fn limited_until(&self, now: f64) -> f64 {
        let reset = |window: Option<RateWindow>| window.and_then(|w| w.resets_at).filter(|&at| at > now);
        let week_full = self.seven_day.is_some_and(|w| w.used_percentage >= 100.0);
        let week = week_full.then(|| reset(self.seven_day)).flatten();
        week.or_else(|| reset(self.five_hour))
            .unwrap_or(now + LIMIT_UNKNOWN_MS)
            .min(now + RESET_AHEAD_MS)
    }
}

/// What a report is compared on before it's sent (HOST-171): the model and
/// its effort, the context and the cost to the cent, not the clock. The
/// TypeScript joins the same values with `|`.
pub(crate) fn usage_key(usage: &SessionUsage) -> String {
    let number = |n: Option<f64>| n.map(number_to_string).unwrap_or_default();
    let cents = usage.cost_usd.map(|cost| js::round(cost * 100.0));
    [
        usage.model.clone().unwrap_or_default(),
        usage.effort.clone().unwrap_or_default(),
        number(usage.context_percent),
        number(usage.context_tokens),
        number(usage.context_size),
        number(cents),
    ]
    .join("|")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn report(extra: &Value) -> Value {
        let mut report = json!({
            "model": {"display_name": "Opus 5.5"},
            "context_window": {
                "current_usage": {"input_tokens": 1000, "cache_creation_input_tokens": 500, "cache_read_input_tokens": 1500},
                "context_window_size": 200000
            },
            "cost": {"total_cost_usd": 0.1234, "total_duration_ms": 5000}
        });
        for (key, value) in extra.as_object().unwrap() {
            report[key] = value.clone();
        }
        report
    }

    // hooks.test.ts: status line › turns a report into usage
    #[test]
    fn turns_a_report_into_usage() {
        assert_eq!(
            to_usage(&report(&json!({})), 1000.0),
            SessionUsage {
                model: Some("Opus 5.5".into()),
                effort: None,
                context_percent: Some(1.5),
                context_tokens: Some(3000.0),
                context_size: Some(200_000.0),
                cost_usd: Some(0.1234),
                duration_ms: Some(5000.0),
                at: 1000.0,
            }
        );
    }

    // hooks.test.ts: status line › prefers the percentage Claude gives
    #[test]
    fn prefers_the_percentage_claude_gives() {
        let usage = to_usage(
            &report(&json!({"context_window": {"used_percentage": 42, "context_window_size": 200000}})),
            0.0,
        );
        assert_eq!(usage.context_percent, Some(42.0));
        assert_eq!(usage.context_tokens, None);
    }

    #[test]
    fn keys_on_the_cost_to_the_cent() {
        let key = |cost: f64| {
            usage_key(&SessionUsage {
                model: None,
                effort: None,
                context_percent: None,
                context_tokens: None,
                context_size: None,
                cost_usd: Some(cost),
                duration_ms: Some(1.0),
                at: 0.0,
            })
        };
        assert_eq!(key(0.1234), "|||||12");
        assert_eq!(key(0.1249), key(0.1234));
        // Math.round rounds halves up.
        assert_eq!(key(0.125), "|||||13");
        assert_eq!(key(-0.125), "|||||-12");
    }

    // The pool's cases (nodus-server pool.rs), so the two read alike.
    #[test]
    fn rail_091_reads_the_limits_a_status_line_reports() {
        let now: f64 = 1_000_000_000.0;
        let resets = (now / 1000.0).floor() + 3600.0;
        let limits = RateLimits::from_status_line(
            &json!({ "rate_limits": {
                "five_hour": { "used_percentage": 42.5, "resets_at": resets },
                "seven_day": { "used_percentage": 12 }
            }}),
            now,
        )
        .unwrap();
        assert_eq!(
            limits.five_hour,
            Some(RateWindow {
                used_percentage: 42.5,
                resets_at: Some(resets * 1000.0)
            })
        );
        assert_eq!(limits.seven_day.map(|w| w.used_percentage), Some(12.0));
        // Not a report of limits: nothing.
        assert_eq!(RateLimits::from_status_line(&report(&json!({})), now), None);
        assert_eq!(RateLimits::from_status_line(&json!({ "rate_limits": {} }), now), None);
        // A later report keeps what it doesn't say.
        let mut kept = limits;
        kept.merge(RateLimits {
            five_hour: Some(RateWindow {
                used_percentage: 60.0,
                resets_at: None,
            }),
            seven_day: None,
        });
        assert_eq!(kept.five_hour.map(|w| w.used_percentage), Some(60.0));
        assert_eq!(kept.seven_day, limits.seven_day);
    }

    #[test]
    fn rail_091_a_limit_lasts_until_the_window_resets_or_an_hour() {
        let now = 1_000_000.0;
        let mut a = RateLimits::default();
        assert_eq!(a.limited_until(now), now + LIMIT_UNKNOWN_MS);
        a.five_hour = Some(RateWindow {
            used_percentage: 100.0,
            resets_at: Some(now + 5.0),
        });
        a.seven_day = Some(RateWindow {
            used_percentage: 80.0,
            resets_at: Some(now + 50.0),
        });
        assert_eq!(a.limited_until(now), now + 5.0);
        a.seven_day = Some(RateWindow {
            used_percentage: 100.0,
            resets_at: Some(now + 50.0),
        });
        assert_eq!(a.limited_until(now), now + 50.0);
        // A reset that has passed isn't one.
        a.seven_day = None;
        a.five_hour = Some(RateWindow {
            used_percentage: 100.0,
            resets_at: Some(now - 1.0),
        });
        assert_eq!(a.limited_until(now), now + LIMIT_UNKNOWN_MS);
    }

    #[test]
    fn rail_091_no_window_resets_more_than_a_week_ahead() {
        let now = 1_000_000.0;
        let far =
            json!({ "rate_limits": { "seven_day": { "used_percentage": 100, "resets_at": 9_999_999_999.0_f64 } } });
        let limits = RateLimits::from_status_line(&far, now).unwrap();
        assert_eq!(limits.seven_day.unwrap().resets_at, Some(now + RESET_AHEAD_MS));
        assert!(limits.limited_until(now) <= now + RESET_AHEAD_MS);
    }

    #[test]
    fn model_012_reads_the_effort_level() {
        let usage = to_usage(&report(&json!({"effort": {"level": "xhigh"}})), 0.0);
        assert_eq!(usage.effort.as_deref(), Some("xhigh"));
        assert_eq!(to_usage(&report(&json!({"effort": 3})), 0.0).effort, None);
        // A change of effort alone is a new report.
        assert_ne!(usage_key(&usage), usage_key(&to_usage(&report(&json!({})), 0.0)));
    }
}
