use crate::scoring::{Breakdown, Finding};
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Clone, Debug)]
pub struct MemEntry {
    pub id: i64,
    pub network: String,
    pub address: String,
    pub kind: String,
    pub category: String,
    pub label: String,
    pub source: String,
    pub reference: Option<String>,
    pub risk_weight: i64,
    pub active: bool,
    pub metadata: Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug)]
pub struct MemCheck {
    pub score: i64,
    pub rating: String,
    pub risk_score: i64,
    pub findings: Vec<Finding>,
    pub breakdown: Breakdown,
    pub checked_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Clone, Debug)]
pub struct MemRequest {
    pub id: Uuid,
    pub network: String,
    pub address: String,
    pub score: Option<i64>,
    pub risk_score: Option<i64>,
    pub rating: Option<String>,
    pub cached: bool,
    pub findings_count: i64,
    pub requested_at: DateTime<Utc>,
}

#[derive(Default)]
pub struct MemoryDb {
    pub entries: Vec<MemEntry>,
    pub checks: HashMap<(String, String), MemCheck>,
    pub requests: Vec<MemRequest>,
    pub next_entry_id: i64,
}
