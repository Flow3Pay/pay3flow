use crate::networks::is_zero_or_burn_address;
use serde::{Deserialize, Serialize};

pub const SCORE_VERSION: &str = "flowaml-1";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Finding {
    pub kind: String,
    pub category: String,
    pub label: String,
    pub source: String,
    pub reference: Option<String>,
    pub weight: i64,
    pub description: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Breakdown {
    pub sanctions: i64,
    pub freezes: i64,
    pub labels: i64,
    pub heuristics: i64,
    pub fallback: i64,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub kind: String,
    pub category: String,
    pub label: String,
    pub source: String,
    pub reference: Option<String>,
    pub risk_weight: i64,
    pub metadata: serde_json::Value,
}

impl Entry {
    pub fn finding(&self) -> Finding {
        Finding {
            kind: self.kind.clone(),
            category: self.category.clone(),
            label: self.label.clone(),
            source: self.source.clone(),
            reference: self.reference.clone(),
            weight: self.risk_weight.clamp(0, 100),
            description: finding_description(&self.kind, &self.category, &self.label, &self.source),
        }
    }
}

pub fn default_weight(kind: &str, category: &str) -> i64 {
    match kind {
        "sanction" => 100,
        "freeze" => 95,
        "label" => match category {
            "sanctioned" | "terrorist" | "sanctions" => 100,
            "mixer" | "exploit" | "hack" | "ransom" => 90,
            "scam" | "fraud" | "phishing" | "darknet" => 85,
            "high_risk" | "gambling" | "exchange_risk" => 70,
            "gambling_low" | "adult" => 35,
            "exchange" | "bridge" | "dex" | "service" => 10,
            "verified" | "trusted" | "vetted" | "clean" => 0,
            _ => 40,
        },
        _ => 50,
    }
}

pub fn entry_weight(kind: &str, category: &str, explicit: Option<i64>) -> i64 {
    explicit
        .unwrap_or_else(|| default_weight(kind, category))
        .clamp(0, 100)
}

pub fn score_for_risk(risk_score: i64) -> i64 {
    let risk = risk_score.clamp(0, 100);
    (10 - risk / 10).clamp(1, 10)
}

pub fn rating_for_score(score: i64) -> &'static str {
    match score {
        1..=3 => "danger",
        4..=7 => "mistrust",
        _ => "safe",
    }
}

pub fn level_for_risk(risk_score: i64) -> &'static str {
    match risk_score {
        80..=100 => "critical",
        50..=79 => "high",
        20..=49 => "medium",
        _ => "low",
    }
}

pub fn evaluate(
    network: &str,
    address: &str,
    entries: &[Entry],
) -> (i64, i64, &'static str, Vec<Finding>, Breakdown) {
    let mut findings = Vec::new();
    let mut breakdown = Breakdown::default();
    let mut trusted = false;

    for entry in entries {
        let weight = entry.risk_weight.clamp(0, 100);
        let finding = entry.finding();
        match entry.kind.as_str() {
            "sanction" => breakdown.sanctions = breakdown.sanctions.max(weight),
            "freeze" => breakdown.freezes = breakdown.freezes.max(weight),
            _ => breakdown.labels = breakdown.labels.max(weight),
        }
        if entry.kind == "label"
            && matches!(
                entry.category.as_str(),
                "verified" | "trusted" | "vetted" | "clean"
            )
            && weight == 0
        {
            trusted = true;
        }
        findings.push(finding);
    }

    if is_zero_or_burn_address(network, address) {
        let weight = 55;
        breakdown.heuristics = breakdown.heuristics.max(weight);
        findings.push(Finding {
            kind: "heuristic".into(),
            category: "burn_address".into(),
            label: "Burn or zero address".into(),
            source: "flowaml".into(),
            reference: None,
            weight,
            description: "The address is a known burn or zero sink and is not a normal active wallet."
                .into(),
        });
    }

    // Unknown wallets pass with a small baseline so a clean score is 9/10 rather
    // than absolute certainty. A verified/trusted label lifts the baseline to 10.
    breakdown.fallback = if trusted { 0 } else { 10 };
    let risk_score = breakdown
        .sanctions
        .max(breakdown.freezes)
        .max(breakdown.labels)
        .max(breakdown.heuristics)
        .max(breakdown.fallback)
        .clamp(0, 100);
    let score = score_for_risk(risk_score);
    (
        risk_score,
        score,
        rating_for_score(score),
        findings,
        breakdown,
    )
}

fn finding_description(kind: &str, category: &str, label: &str, source: &str) -> String {
    let prefix = match kind {
        "sanction" => "Sanctions match",
        "freeze" => "Frozen address",
        "label" => "Risk label",
        _ => "Risk indicator",
    };
    if label.trim().is_empty() {
        format!("{prefix} ({category}) from {source}.")
    } else {
        format!("{prefix}: {label} ({category}) from {source}.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(kind: &str, category: &str, weight: Option<i64>) -> Entry {
        Entry {
            kind: kind.into(),
            category: category.into(),
            label: format!("{category} label"),
            source: "test".into(),
            reference: None,
            risk_weight: entry_weight(kind, category, weight),
            metadata: serde_json::json!({}),
        }
    }

    #[test]
    fn score_boundaries_match_the_three_ui_bands() {
        for risk in 70..=100 {
            let score = score_for_risk(risk);
            assert!((1..=3).contains(&score), "risk {risk} -> {score}");
            assert_eq!(rating_for_score(score), "danger");
        }
        for risk in 30..=69 {
            let score = score_for_risk(risk);
            assert!((4..=7).contains(&score), "risk {risk} -> {score}");
            assert_eq!(rating_for_score(score), "mistrust");
        }
        for risk in 0..=29 {
            let score = score_for_risk(risk);
            assert!((8..=10).contains(&score), "risk {risk} -> {score}");
            assert_eq!(rating_for_score(score), "safe");
        }
    }

    #[test]
    fn clean_wallet_scores_nine_and_trusted_scores_ten() {
        let (risk, score, rating, findings, breakdown) =
            evaluate("ethereum", &format!("0x{}", "a".repeat(40)), &[]);
        assert_eq!((risk, score, rating), (10, 9, "safe"));
        assert_eq!(breakdown.fallback, 10);
        assert!(findings.is_empty());

        let (risk, score, _, _, _) = evaluate(
            "ethereum",
            &format!("0x{}", "a".repeat(40)),
            &[entry("label", "verified", None)],
        );
        assert_eq!((risk, score), (0, 10));
    }

    #[test]
    fn sanctions_and_mixers_land_in_danger() {
        let (risk, score, rating, findings, breakdown) = evaluate(
            "ethereum",
            &format!("0x{}", "a".repeat(40)),
            &[
                entry("sanction", "sanctions", None),
                entry("label", "mixer", None),
            ],
        );
        assert_eq!(risk, 100);
        assert_eq!(score, 1);
        assert_eq!(rating, "danger");
        assert_eq!(breakdown.sanctions, 100);
        assert_eq!(breakdown.labels, 90);
        assert_eq!(findings.len(), 2);
    }

    #[test]
    fn burn_address_is_mistrust_not_safe() {
        let (risk, score, rating, findings, _) =
            evaluate("ethereum", &format!("0x{}", "0".repeat(40)), &[]);
        assert_eq!((risk, score, rating), (55, 5, "mistrust"));
        assert_eq!(findings[0].category, "burn_address");
    }

    #[test]
    fn explicit_weight_overrides_category_default() {
        assert_eq!(entry_weight("label", "mixer", Some(20)), 20);
        assert_eq!(entry_weight("sanction", "sanctions", None), 100);
        assert_eq!(entry_weight("freeze", "frozen", None), 95);
    }
}
