//! Merchant-owned projects and one-time API token provisioning.

use chrono::{DateTime, Utc};
use deadpool_postgres::GenericClient;
use serde::{Deserialize, Serialize};
use tokio_postgres::Row;
use uuid::Uuid;

use super::{keys, Error, Result, Service};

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
}

#[derive(Serialize)]
pub struct Token {
    id: Uuid,
    name: String,
    prefix: String,
    env: String,
    scopes: Vec<String>,
    created_at: DateTime<Utc>,
    revoked_at: Option<DateTime<Utc>>,
}

#[derive(Serialize)]
pub struct NewToken {
    pub token: Token,
    pub secret: String,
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
        scopes: row.get("scopes"),
        created_at: row.get("created_at"),
        revoked_at: row.get("revoked_at"),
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

async fn require_project(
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
        Ok(client
            .query(
                "SELECT k.id, k.name, k.prefix, k.env, k.scopes, k.created_at, k.revoked_at \
             FROM b2b_api_keys k JOIN b2b_projects p ON p.id = k.project_id \
             WHERE p.id = $1 AND p.merchant_id = $2 AND p.status = 'active' \
             ORDER BY k.created_at DESC, k.id",
                &[&project_id, &merchant_id],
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
        let merchant_id = owner.id;
        require_project(&self.client().await?, merchant_id, project_id).await?;
        let key = tokio::task::spawn_blocking(|| keys::issue(keys::KeyEnv::Test))
            .await
            .map_err(|error| Error::Internal(error.into()))??;
        let token = self.client().await?.query_opt(
            "INSERT INTO b2b_api_keys (project_id, name, env, prefix, secret_hash, scopes, created_by) \
             SELECT id, $3, 'test', $4, $5, $6, $7 FROM b2b_projects \
             WHERE id = $1 AND merchant_id = $2 AND status = 'active' \
             ON CONFLICT (project_id, lower(name)) DO NOTHING \
             RETURNING id, name, prefix, env, scopes, created_at, revoked_at",
            &[&project_id, &merchant_id, &name, &key.prefix, &key.secret_hash, &scopes, &owner.user_id],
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
