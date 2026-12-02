use crate::{stamp, Catalog};
use cusage_core::{Account, ExtraUsage};
use serde_json::Value;

const PREFERENCES: &[&str] = &[
    "model",
    "effortLevel",
    "language",
    "outputStyle",
    "permissions.defaultMode",
    "autoUpdatesChannel",
    "alwaysThinkingEnabled",
    "autoMemoryEnabled",
    "fastMode",
    "cleanupPeriodDays",
];

fn enabled(value: bool, l: &Catalog) -> String {
    l.text(if value { "on" } else { "off" }).into()
}

fn section<K: AsRef<str>>(
    lines: &mut Vec<String>,
    title: &str,
    rows: Vec<(K, Option<String>)>,
    l: &Catalog,
) {
    let rows: Vec<_> = rows
        .into_iter()
        .filter_map(|(key, value)| {
            value
                .filter(|v| !v.is_empty())
                .map(|v| (l.text(key.as_ref()), v))
        })
        .collect();
    let Some(width) = rows.iter().map(|(k, _)| k.chars().count()).max() else {
        return;
    };
    lines.push(String::new());
    lines.push(l.text(title).into());
    for (key, value) in rows {
        // Keep paths and user-defined settings on a single terminal line.
        let safe = value.replace(char::is_control, " ");
        lines.push(format!("  {key:<width$}  {safe}"));
    }
}

fn amount(value: f64, currency: Option<&str>, l: &Catalog) -> String {
    // Preserve fractional minor units. If the currency is missing or its scale
    // isn't recognized, label the units Claude reported without guessing.
    let currency = currency.unwrap_or_default().to_ascii_uppercase();
    let decimals = match currency.as_str() {
        "JPY" | "KRW" | "VND" | "CLP" | "PYG" | "XAF" | "XOF" | "XPF" => 0,
        "USD" | "EUR" | "GBP" | "CAD" | "AUD" | "NZD" | "CHF" | "CNY" | "HKD" | "SGD" | "INR"
        | "BRL" | "MXN" | "PLN" | "UAH" | "SEK" | "NOK" | "DKK" | "CZK" => 2,
        "BHD" | "IQD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => 3,
        "CLF" | "UYW" => 4,
        _ => {
            return [value.to_string(), currency, l.text("minor_units").into()]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        }
    };
    let digits = value.abs().to_string();
    let (whole, fraction) = digits.split_once('.').unwrap_or((&digits, ""));
    let padded = format!("{whole:0>width$}", width = decimals + 1);
    let (major, minor) = padded.split_at(padded.len() - decimals);
    let sign = if value < 0.0 { "-" } else { "" };
    let separator = if minor.is_empty() && fraction.is_empty() {
        ""
    } else {
        "."
    };
    format!("{currency} {sign}{major}{separator}{minor}{fraction}")
}

fn extra_usage(lines: &mut Vec<String>, extra: &ExtraUsage, l: &Catalog) {
    let currency = extra.currency.as_deref();
    let mut rows = vec![
        ("extra_state", Some(enabled(extra.is_enabled, l))),
        (
            "monthly_limit",
            extra.monthly_limit.map(|v| amount(v, currency, l)),
        ),
        (
            "extra_used",
            extra.used_credits.map(|v| amount(v, currency, l)),
        ),
        ("utilization", extra.utilization.map(|v| format!("{v}%"))),
    ];
    if extra.monthly_limit.is_none() && extra.used_credits.is_none() {
        rows.push(("currency", extra.currency.clone()));
    }
    rows.push((
        "observed",
        (extra.observed_at > 0).then(|| stamp(extra.observed_at)),
    ));
    section(lines, "extra", rows, l);
}

pub fn append(lines: &mut Vec<String>, a: &Account, l: &Catalog) {
    let info = a.details.as_ref();
    let mut rows = vec![
        (
            "email",
            a.verified_email.clone().or_else(|| info?.email.clone()),
        ),
        ("workspace", a.workspace_dir.clone()),
    ];
    if let Some(d) = info {
        // Browser billing already contains the plan in its summary.
        if let Some(plan) = d.subscription_type.as_ref() {
            let in_billing = a.billing.as_ref().is_some_and(|bill| {
                bill.plan.is_some()
                    || bill
                        .detail
                        .split('·')
                        .any(|part| part.trim().eq_ignore_ascii_case(plan))
            });
            if !in_billing {
                rows.push(("plan", Some(plan.clone())));
            }
        }
        rows.extend([
            ("organization", d.organization_name.clone()),
            ("organization_id", d.organization_id.clone()),
            ("login_method", d.auth_method.clone()),
            ("api_provider", d.api_provider.clone()),
            (
                "login_expires",
                d.login_expires_at.as_ref().map(|s| {
                    chrono::DateTime::parse_from_rfc3339(s)
                        .map(|dt| stamp(dt.timestamp()))
                        .unwrap_or_else(|_| s.clone())
                }),
            ),
            (
                "observed",
                (d.observed_at > 0).then(|| stamp(d.observed_at)),
            ),
        ]);
    }
    section(lines, "account", rows, l);
    let Some(d) = info else { return };
    if let Some(extra) = &d.extra_usage {
        extra_usage(lines, extra, l);
    }
    let mut rows = vec![
        ("client_version".to_owned(), d.client_version.clone()),
        ("config_folder".to_owned(), d.config_directory.clone()),
        ("projects_folder".to_owned(), d.projects_directory.clone()),
        (
            "analytics".to_owned(),
            d.analytics_disabled.map(|v| enabled(!v, l)),
        ),
    ];
    for key in PREFERENCES {
        let value = match d.preferences.get(*key) {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Bool(b)) => enabled(*b, l),
            Some(Value::Number(n)) => n.to_string(),
            _ => continue,
        };
        rows.push((format!("pref.{key}"), Some(value)));
    }
    section(lines, "settings", rows, l);
}

#[cfg(test)]
mod tests {
    use super::*;
    use cusage_core::{AccountDetails, Billing};
    use serde_json::json;

    #[test]
    fn amounts_use_reported_currency_and_keep_fractional_minor_units() {
        let l = Catalog::new("en");
        assert_eq!(amount(0.0, Some("USD"), &l), "USD 0.00");
        assert_eq!(amount(123.45, Some("eur"), &l), "EUR 1.2345");
        assert_eq!(amount(125.0, Some("JPY"), &l), "JPY 125");
        assert_eq!(amount(15.0, Some("KWD"), &l), "KWD 0.015");
        assert_eq!(amount(520.0, None, &l), "520 minor units");
        assert_eq!(amount(520.0, Some("XYZ"), &l), "520 XYZ minor units");
    }

    #[test]
    fn output_shows_verified_fields_and_preferences_in_each_language() {
        let data = AccountDetails {
            observed_at: 123,
            email: Some("user@example.test".into()),
            subscription_type: Some("Pro".into()),
            organization_name: Some("QA team".into()),
            analytics_disabled: Some(true),
            preferences: [
                ("model".into(), json!("custom-model")),
                ("fastMode".into(), json!(false)),
            ]
            .into(),
            extra_usage: Some(ExtraUsage {
                is_enabled: false,
                used_credits: Some(0.0),
                ..Default::default()
            }),
            ..Default::default()
        };
        let mut a = Account {
            verified_email: data.email.clone(),
            details: Some(data),
            ..Default::default()
        };
        for lang in crate::LANGUAGES {
            let l = Catalog::new(lang);
            let info = crate::details(&a, &l);
            for label in [
                "email",
                "organization",
                "plan",
                "settings",
                "pref.model",
                "pref.fastMode",
                "analytics",
                "extra",
                "off",
            ] {
                assert!(info.contains(l.text(label)), "{lang}: {label}");
            }
            for key in super::PREFERENCES {
                assert!(!l.text(&format!("pref.{key}")).is_empty());
            }
            assert!(info.contains("custom-model"));
            assert_eq!(info.matches("user@example.test").count(), 1);
            assert!(info.contains(&format!("0 {}", l.text("minor_units"))));
            assert!(!info.contains(l.text("monthly_limit")));
        }
        a.billing = Some(Billing {
            detail: "Pro · USD 20/month".into(),
            plan: Some("Pro".into()),
            price: None,
            renewal_text: None,
            renewal_at: None,
            observed_at: 0,
            source: "browser".into(),
        });
        assert_eq!(
            crate::details(&a, &Catalog::new("en"))
                .matches("Pro")
                .count(),
            1
        );
    }
}
