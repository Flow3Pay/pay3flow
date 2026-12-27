//! Funding and publication are distinct. A confirmed attempt remains linked to
//! its funding request even after it is attached to the settlement trade.
use crate::otc::error::{invalid, Result};
use deadpool_postgres::GenericClient;
use serde_json::{json, Value};
use tokio_postgres::Row;
use uuid::Uuid;

pub(crate) async fn by_key(
    db: &(impl GenericClient + Sync),
    actor: &str,
    key: &str,
) -> Result<Option<(Uuid, Value)>> {
    Ok(db
        .query_opt(
            "SELECT id,request FROM otc_offer_funding WHERE actor=$1 AND idempotency_key=$2",
            &[&actor, &key],
        )
        .await?
        .map(|r| (r.get(0), r.get(1))))
}

pub(crate) async fn view(db: &(impl GenericClient + Sync), actor: &str, id: Uuid) -> Result<Value> {
    let row = db.query_opt("SELECT jsonb_build_object(
        'id',f.id,'terms',f.terms,'target_id',f.target_id,'expires_at',f.expires_at,
        'destination_pending',CASE WHEN f.terms->>'direction'='buy' THEN f.owner_ever=''
            ELSE f.terms->>'usdt_address'='' END,
        'state',CASE WHEN s.state='refunded' OR (o.state='cancelled' AND s.ever_state='paid') THEN 'refunded'
                     WHEN o.state='cancelled' THEN 'refunding' WHEN o.id IS NOT NULL THEN o.state
                     WHEN f.expires_at<=now() AND a.state IN ('prepared','failed') THEN 'expired' ELSE a.state END,
        'attempt',jsonb_build_object('id',a.id,'kind',a.kind,'instructions',a.instructions,'state',a.state,'reference',a.reference),
        'trade_id',a.trade_id)
        FROM otc_offer_funding f JOIN otc_p2p_attempts a ON a.funding_id=f.id
        LEFT JOIN otc_public_offers o ON o.id=f.id
        LEFT JOIN otc_temp_settlements s ON s.trade_id=a.trade_id
        WHERE f.actor=$1 AND f.id=$2", &[&actor,&id]).await?
        .ok_or(crate::otc::Error::NotFound)?;
    Ok(row.get(0))
}

pub(crate) struct Funding {
    pub id: Uuid,
    pub actor: String,
    pub ever: String,
    pub terms: Value,
    pub route: Value,
    pub target: Option<Uuid>,
}
impl Funding {
    fn from_row(row: Row) -> Self {
        Self {
            id: row.get("id"),
            actor: row.get("actor"),
            ever: row.get("owner_ever"),
            terms: row.get("terms"),
            route: row.get("route"),
            target: row.get("target_id"),
        }
    }

    pub(crate) async fn insert(
        &self,
        db: &(impl GenericClient + Sync),
        key: &str,
        request: &Value,
    ) -> Result<()> {
        db.execute("INSERT INTO otc_offer_funding(id,actor,owner_ever,idempotency_key,request,terms,route,target_id)
          VALUES($1,$2,$3,$4,$5,$6,$7,$8)", &[&self.id,&self.actor,&self.ever,&key,request,&self.terms,&self.route,&self.target]).await?;
        Ok(())
    }

    /// Callers hold the attempt lock. Keep the private funding record,
    /// eventual public terms and worker refund route in sync.
    pub(crate) async fn save_address(
        &mut self,
        db: &(impl GenericClient + Sync),
        attempt: Uuid,
        instructions: &mut Value,
        network: &str,
        address: &str,
    ) -> Result<()> {
        let ever = network == "everscale";
        let buy = self.terms["direction"] == "buy";
        let sender = ever != buy;
        let previous = if ever {
            self.ever.as_str()
        } else {
            self.terms["usdt_address"].as_str().unwrap_or_default()
        };
        if !previous.is_empty() {
            return if previous == address {
                Ok(())
            } else {
                Err(invalid("order address is immutable"))
            };
        }
        if sender {
            if instructions["leg"]["recipient"] == address {
                return Err(invalid("deposit cannot be its own refund address"));
            }
            instructions["leg"]["sender"] = json!(address);
            instructions["call"][if ever { "sender" } else { "from" }] = json!(address);
        }
        if ever {
            self.ever = address.into();
            self.route[if buy { "ever_payee" } else { "ever_payer" }] = json!(address);
        } else {
            self.terms["usdt_address"] = json!(address);
            self.route["usdt_address"] = json!(address);
            if buy {
                self.route["usdt_payer"] = json!(address);
            }
        }
        db.execute(
            "UPDATE otc_offer_funding SET owner_ever=$2,terms=$3,route=$4 WHERE id=$1",
            &[&self.id, &self.ever, &self.terms, &self.route],
        )
        .await?;
        db.execute(
            "UPDATE otc_p2p_attempts SET instructions=$2,last_polled_at=NULL WHERE id=$1",
            &[&attempt, &*instructions],
        )
        .await?;
        super::aml::scores(db, [(network.to_owned(), address.to_owned())], !sender).await?;
        Ok(())
    }

    /// The caller takes the same lock for both directions before publication.
    /// This also serializes two deposits that finalize in the very same poll.
    pub(crate) async fn lock_pair(&self, db: &(impl GenericClient + Sync)) -> Result<()> {
        let terms = &self.terms;
        super::public_offers::lock_account(
            db,
            &format!(
                "otc-mirror:{}:{}:{}",
                terms["stablecoin"], terms["ever_units"], terms["usdt_units"]
            ),
        )
        .await
    }

    /// An explicitly selected order is a hard constraint. A resting bid has
    /// already paid on one network and cannot authorize a later route surcharge.
    pub(crate) async fn candidate(
        &self,
        db: &(impl GenericClient + Sync),
        quote: bool,
        lock: bool,
    ) -> Result<Option<Self>> {
        let mut sql = "SELECT f.* FROM otc_public_offers o
            JOIN otc_offer_funding f ON f.id=o.id
            JOIN otc_p2p_attempts a ON a.funding_id=o.id AND a.state='verified' AND a.trade_id IS NULL
            WHERE o.state='open' AND o.expires_at>clock_timestamp() AND o.actor<>$1 AND o.seller_ever<>$2
              AND ($3::uuid IS NULL OR o.id=$3)
              AND o.body->>'direction'<>$4::jsonb->>'direction'
              AND o.body->>'ever_units'=$4::jsonb->>'ever_units'
              AND o.body->>'usdt_units'=$4::jsonb->>'usdt_units'
              AND o.body->>'stablecoin'=$4::jsonb->>'stablecoin'
              AND (o.body->>'usdt_address'<>$4::jsonb->>'usdt_address' OR o.body->>'stablecoin_network'<>$4::jsonb->>'stablecoin_network')
              AND ((o.body->>'stablecoin_network'=$4::jsonb->>'stablecoin_network'
                    AND o.body->>'stablecoin_asset_id'=$4::jsonb->>'stablecoin_asset_id')
                OR ($5 AND o.body->>'direction'='sell' AND o.body->>'stablecoin_network'<>$4::jsonb->>'stablecoin_network'))
            ORDER BY o.created_at,o.id LIMIT 1".to_string();
        // A preview can involve slow RPCs. Only final publication needs a row lock.
        if lock {
            sql.push_str(" FOR UPDATE OF o");
        }
        let row = db
            .query_opt(
                &sql,
                &[&self.actor, &self.ever, &self.target, &self.terms, &quote],
            )
            .await?;
        Ok(row.map(Self::from_row))
    }
}

pub(crate) async fn lock_order(
    db: &(impl GenericClient + Sync),
    actor: &str,
    id: Uuid,
) -> Result<(Funding, Uuid, Value)> {
    let row = db
        .query_opt(
            "SELECT f.*,a.id AS attempt,a.instructions
        FROM otc_offer_funding f JOIN otc_p2p_attempts a ON a.funding_id=f.id
        WHERE f.actor=$1 AND f.id=$2 AND f.request ? 'qr' AND a.trade_id IS NULL
          AND a.state IN ('prepared','submitted','confirming')
        FOR UPDATE OF a,f",
            &[&actor, &id],
        )
        .await?
        .ok_or(crate::otc::Error::NotFound)?;
    let attempt = row.get("attempt");
    let instructions = row.get("instructions");
    Ok((Funding::from_row(row), attempt, instructions))
}

pub(crate) async fn lock_deposit(
    db: &(impl GenericClient + Sync),
    id: Uuid,
    attempt: Uuid,
) -> Result<Option<(Funding, Value, bool)>> {
    let row=db.query_opt("SELECT f.*,a.instructions,f.expires_at<=clock_timestamp() AS expired
        FROM otc_offer_funding f JOIN otc_p2p_attempts a ON a.funding_id=f.id
        WHERE f.id=$1 AND a.id=$2 AND a.trade_id IS NULL AND a.state IN ('prepared','submitted','confirming')
        FOR UPDATE OF a,f", &[&id,&attempt]).await?;
    Ok(row.map(|r| {
        let instructions = r.get("instructions");
        let expired = r.get("expired");
        (Funding::from_row(r), instructions, expired)
    }))
}

pub(crate) async fn attach(
    db: &(impl GenericClient + Sync),
    funding: Uuid,
    trade: Uuid,
) -> Result<Uuid> {
    // The verified attempt identifies the *input* wallet, including when a
    // separate output wallet was reserved for a custodial route.
    let row = db
        .query_one(
            "UPDATE otc_p2p_attempts SET trade_id=$2,
        instructions=instructions||jsonb_build_object('trade_id',$2::uuid)
        WHERE funding_id=$1 AND trade_id IS NULL AND state='verified' RETURNING temp_wallet_id",
            &[&funding, &trade],
        )
        .await?;
    let input: Uuid = row.get(0);
    let wallets = db
        .query(
            "UPDATE otc_temp_wallets SET trade_id=$2 WHERE funding_id=$1
        AND trade_id IS NULL AND status='active' RETURNING id",
            &[&funding, &trade],
        )
        .await?;
    if !wallets.iter().any(|row| row.get::<_, Uuid>(0) == input) {
        return Err(invalid("funding wallet is missing"));
    }
    Ok(input)
}

pub(crate) async fn refund(db: &(impl GenericClient + Sync), id: Uuid) -> Result<()> {
    let row = db
        .query_one("SELECT * FROM otc_offer_funding WHERE id=$1", &[&id])
        .await?;
    let f = Funding::from_row(row);
    let mut body = f.route;
    let ever = f.terms["direction"] == "sell";
    body["offer_refund"] = json!(if ever { "ever" } else { "usd" });
    body["ever_payee"] = json!(f.ever);
    let trade = Uuid::new_v4();
    db.execute("INSERT INTO otc_p2p_trades(id,offer_id,owner_actor,taker_actor,body,state,idempotency_key,pay_by)
        VALUES($1,$2,$3,$3,$4,'cancelled',$5,now())", &[&trade,&id,&f.actor,&body,&trade.to_string()]).await?;
    let wallet = attach(db, id, trade).await?;
    super::temp_wallets::insert_settlement(db, &trade, &wallet).await?;
    tracing::info!(%id,%trade,"otc.offer.refund_queued");
    Ok(())
}

pub(crate) async fn expire(db: &(impl GenericClient + Sync)) -> Result<()> {
    // Retire abandoned addresses only after a post-expiry observation. A
    // submitted reference or even a provisional sighting keeps its lease.
    db.execute(
        "WITH due AS (
        SELECT a.id FROM otc_p2p_attempts a JOIN otc_offer_funding f ON a.funding_id=f.id
        JOIN otc_temp_wallets w ON w.id=a.temp_wallet_id AND w.funding_id=f.id
        WHERE a.trade_id IS NULL AND a.state='prepared' AND a.reference IS NULL
          AND a.deposit_seen_at IS NULL AND a.solana_broadcast_reference IS NULL
          AND f.expires_at<=now() AND a.last_checked_at>=f.expires_at AND w.pool_state='leased'
        ORDER BY f.expires_at LIMIT 50 FOR UPDATE OF a SKIP LOCKED
    ), expired AS (
        UPDATE otc_p2p_attempts SET state='failed',updated_at=now()
        WHERE id IN (SELECT id FROM due) RETURNING funding_id
    ) UPDATE otc_temp_wallets SET
          status=CASE WHEN pool_dust>0 THEN 'active' ELSE 'recycled' END,
          pool_state=CASE WHEN pool_dust>0 THEN 'preparing' ELSE 'closing' END,
          funding_id=CASE WHEN pool_dust=0 THEN funding_id END,
          pool_polled_at=NULL,updated_at=now()
        WHERE funding_id IN (SELECT funding_id FROM expired) AND trade_id IS NULL
          AND status='active' AND pool_state='leased'",
        &[],
    )
    .await?;
    for row in db.query("UPDATE otc_public_offers SET state='cancelled' WHERE id IN (
        SELECT o.id FROM otc_public_offers o JOIN otc_offer_funding f ON f.id=o.id
        WHERE o.state='open' AND o.expires_at<=now() ORDER BY o.expires_at LIMIT 50 FOR UPDATE OF o SKIP LOCKED)
        RETURNING id",&[]).await? {
        refund(db,row.get(0)).await?;
    }
    Ok(())
}
