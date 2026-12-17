//! Merchant-owned projects and one-time API token provisioning.

use chrono::{DateTime, Utc};
use deadpool_postgres::GenericClient;
use serde::{Deserialize, Serialize};
use tokio_postgres::Row;
use uuid::Uuid;

use super::{keys, Error, Result, Service};

/// Upper bound of the per-key daily request limit. `0` means unlimited.
const MAX_DAILY_REQUEST_LIMIT: i64 = 10_000_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateProject {
    pub name: String,
}

#[derive(Serialize)]
pub struct Project {
    id: Uuid,
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateToken {
    pub name: String,
    pub scopes: Vec<String>,
    #[serde(default)]
    pub env: keys::KeyEnv,
    /// Requests per UTC day; `0` is "no limit" and the portal makes the
    /// merchant pick it explicitly (§5.3.1).
    #[serde(default)]
    pub daily_request_limit: Option<i64>,
}

#[derive(Serialize)]
pub struct Token {
    id: Uuid,
    name: String,
    prefix: String,
    env: String,
    status: String,
    scopes: Vec<String>,
    /// `0` means unlimited; the keys table shows "без лимита".
    daily_request_limit: i32,
    /// Requests already charged to this key in the current UTC day (§5.3.2).
    requests_today: i64,
    last_used_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    revoked_at: Option<DateTime<Utc>>,
}

#[derive(Serialize)]
pub struct NewToken {
    pub token: Token,
    pub secret: String,
}

#[derive(Serialize)]
pub(crate) struct TokenEnvironment {
    pub env: keys::KeyEnv,
    pub can_issue: bool,
}

fn project(row: Row) -> Project {
    Project {
        id: row.get("id"),
        name: row.get("name"),
    }
}

fn token(row: Row) -> Token {
    Token {
        id: row.get("id"),
        name: row.get("name"),
        prefix: row.get("prefix"),
        env: row.get("env"),
        status: row.get("status"),
        scopes: row.get("scopes"),
        daily_request_limit: row.get("daily_request_limit"),
        requests_today: row.get("requests_today"),
        last_used_at: row.get("last_used_at"),
        created_at: row.get("created_at"),
        revoked_at: row.get("revoked_at"),
    }
}

/// A fresh key has no traffic yet, so the insert returns the meter at zero
/// instead of querying the usage table for it.
const NO_USAGE_YET: &str = "0::bigint AS requests_today";

fn daily_limit(requested: Option<i64>) -> Result<i32> {
    match requested.unwrap_or(0) {
        value @ 0..=MAX_DAILY_REQUEST_LIMIT => Ok(value as i32),
        _ => Err(Error::Invalid(format!(
            "Daily request limit must be between 0 and {MAX_DAILY_REQUEST_LIMIT}"
        ))),
    }
}

fn name(input: &str) -> Result<&str> {
    let input = input.trim();
    if !(2..=64).contains(&input.chars().count()) || input.chars().any(char::is_control) {
        return Err(Error::Invalid(
            "Name must contain 2 to 64 characters".into(),
        ));
    }
    Ok(input)
}

fn token_scopes(scopes: &[String]) -> Result<Vec<&'static str>> {
    let mut result = Vec::new();
    for scope in scopes {
        match keys::Scope::parse(scope) {
            Some(scope @ (keys::Scope::OrdersRead | keys::Scope::OrdersWrite))
                if !result.contains(&scope.as_str()) =>
            {
                result.push(scope.as_str())
            }
            _ => {
                return Err(Error::Invalid(
                    "Choose unique checkout or transfer permissions".into(),
                ))
            }
        }
    }
    if result.is_empty() {
        return Err(Error::Invalid(
            "Choose at least one token permission".into(),
        ));
    }
    Ok(result)
}

pub(super) async fn require_project(
    client: &impl GenericClient,
    merchant_id: Uuid,
    project_id: Uuid,
) -> Result<()> {
    client
        .query_opt(
            "SELECT id FROM b2b_projects WHERE id = $1 AND merchant_id = $2 AND status = 'active'",
            &[&project_id, &merchant_id],
        )
        .await?
        .ok_or(Error::NotFound)?;
    Ok(())
}

#[derive(Clone, Copy)]
pub(crate) struct MerchantOwner {
    pub id: Uuid,
    pub user_id: Option<Uuid>,
}

impl Service {
    pub(crate) async fn token_environment(&self, owner: MerchantOwner) -> Result<TokenEnvironment> {
        let env = self.project_key_environment();
        let can_issue = self.client().await?.query_one(
            "SELECT EXISTS(SELECT 1 FROM b2b_merchants WHERE id = $1 AND (status = 'active' OR (status = 'draft' AND $2 = 'test')))",
            &[&owner.id, &env.as_str()],
        ).await?.get(0);
        Ok(TokenEnvironment { env, can_issue })
    }

    pub(crate) async fn projects(&self, owner: MerchantOwner) -> Result<Vec<Project>> {
        let merchant_id = owner.id;
        Ok(self
            .client()
            .await?
            .query(
                "SELECT id, name FROM b2b_projects WHERE merchant_id = $1 AND status = 'active' \
             ORDER BY created_at DESC, id",
                &[&merchant_id],
            )
            .await?
            .into_iter()
            .map(project)
            .collect())
    }

    pub(crate) async fn create_project(
        &self,
        owner: MerchantOwner,
        request: CreateProject,
    ) -> Result<Project> {
        let name = name(&request.name)?;
        let merchant_id = owner.id;
        self.client()
            .await?
            .query_opt(
                "INSERT INTO b2b_projects (merchant_id, name, created_by) VALUES ($1, $2, $3) \
             ON CONFLICT (merchant_id, lower(name)) DO NOTHING RETURNING id, name",
                &[&merchant_id, &name, &owner.user_id],
            )
            .await?
            .map(project)
            .ok_or_else(|| Error::Conflict("A project with that name already exists".into()))
    }

    pub(crate) async fn project_tokens(
        &self,
        owner: MerchantOwner,
        project_id: Uuid,
    ) -> Result<Vec<Token>> {
        let merchant_id = owner.id;
        let client = self.client().await?;
        require_project(&client, merchant_id, project_id).await?;
        let (day_start, day_end) = keys::utc_day_bounds(chrono::Utc::now());
        Ok(client
            .query(
                "SELECT k.id, k.name, k.prefix, k.env, k.status, k.scopes, \
                k.daily_request_limit, k.last_used_at, k.created_at, k.revoked_at, \
                COALESCE((SELECT SUM(u.requests) FROM b2b_api_key_usage u \
                    WHERE u.key_id = k.id AND u.bucket_start >= $3 \
                      AND u.bucket_start < $4), 0)::bigint AS requests_today \
             FROM b2b_api_keys k JOIN b2b_projects p ON p.id = k.project_id \
             WHERE p.id = $1 AND p.merchant_id = $2 AND p.status = 'active' \
             ORDER BY k.created_at DESC, k.id",
                &[&project_id, &merchant_id, &day_start, &day_end],
            )
            .await?
            .into_iter()
            .map(token)
            .collect())
    }

    pub(crate) async fn create_token(
        &self,
        owner: MerchantOwner,
        project_id: Uuid,
        request: CreateToken,
    ) -> Result<NewToken> {
        let name = name(&request.name)?;
        let scopes = token_scopes(&request.scopes)?;
        let limit = daily_limit(request.daily_request_limit)?;
        let merchant_id = owner.id;
        require_project(&self.client().await?, merchant_id, project_id).await?;
        let env = self.token_environment(owner).await?;
        if request.env != env.env {
            return Err(Error::Invalid(
                "This Pay3Flow instance does not issue keys for the requested environment".into(),
            ));
        }
        if !env.can_issue {
            return Err(Error::Invalid(
                "An active merchant account is required to issue production keys".into(),
            ));
        }
        let key = tokio::task::spawn_blocking(move || keys::issue(request.env))
            .await
            .map_err(|error| Error::Internal(error.into()))??;
        let token = self.client().await?.query_opt(
            &format!(
                "INSERT INTO b2b_api_keys \
                 (project_id, name, env, prefix, secret_hash, scopes, daily_request_limit, created_by) \
                 SELECT p.id, $3, $9, $4, $5, $6, $7, $8 FROM b2b_projects p \
                 JOIN b2b_merchants m ON m.id = p.merchant_id \
                 WHERE p.id = $1 AND p.merchant_id = $2 AND p.status = 'active' \
                 AND (m.status = 'active' OR (m.status = 'draft' AND $9 = 'test')) \
                 ON CONFLICT (project_id, lower(name)) DO NOTHING \
                 RETURNING id, name, prefix, env, status, scopes, daily_request_limit, \
                     last_used_at, created_at, revoked_at, {NO_USAGE_YET}"
            ),
            &[&project_id, &merchant_id, &name, &key.prefix, &key.secret_hash, &scopes, &limit, &owner.user_id, &key.env.as_str()],
        ).await?.map(token).ok_or_else(|| Error::Conflict("A token with that name already exists in this project".into()))?;
        Ok(NewToken {
            token,
            secret: key.secret,
        })
    }

    pub(crate) async fn revoke_token(
        &self,
        owner: MerchantOwner,
        project_id: Uuid,
        token_id: Uuid,
    ) -> Result<()> {
        let merchant_id = owner.id;
        self.client().await?.query_opt(
            "UPDATE b2b_api_keys k SET status = 'revoked', revoked_at = COALESCE(k.revoked_at, now()) \
             FROM b2b_projects p WHERE k.id = $1 AND k.project_id = p.id AND p.id = $2 \
             AND p.merchant_id = $3 AND p.status = 'active' RETURNING k.id",
            &[&token_id, &project_id, &merchant_id],
        ).await?.ok_or(Error::NotFound)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daily_limit_defaults_to_unlimited_and_rejects_absurd_values() {
        assert_eq!(daily_limit(None).unwrap(), 0);
        assert_eq!(daily_limit(Some(0)).unwrap(), 0);
        assert_eq!(daily_limit(Some(5_000)).unwrap(), 5_000);
        assert_eq!(
            daily_limit(Some(MAX_DAILY_REQUEST_LIMIT)).unwrap(),
            MAX_DAILY_REQUEST_LIMIT as i32
        );
        assert!(daily_limit(Some(-1)).is_err());
        assert!(daily_limit(Some(MAX_DAILY_REQUEST_LIMIT + 1)).is_err());
    }

    #[test]
    fn token_scopes_keep_the_offered_catalogue_unique() {
        assert_eq!(
            token_scopes(&["orders:write".into(), "orders:read".into()]).unwrap(),
            vec!["orders:write", "orders:read"]
        );
        assert!(token_scopes(&["orders:read".into(), "orders:read".into()]).is_err());
        assert!(token_scopes(&["rates:read".into()]).is_err());
        assert!(token_scopes(&[]).is_err());
    }

    #[test]
    fn name_trims_and_bounds_the_label() {
        assert_eq!(name("  Checkout  ").unwrap(), "Checkout");
        assert!(name("a").is_err());
        assert!(name(&"a".repeat(65)).is_err());
        assert!(name("bad\u{7f}name").is_err());
    }
}
