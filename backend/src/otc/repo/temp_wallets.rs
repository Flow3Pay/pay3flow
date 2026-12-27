//! Durable storage for temporary custodial wallets.
//!
//! Rows carry ciphertext only; decryption and signing stay in
//! `otc::temp_wallet` and the settlement phase.
use crate::otc::error::Result;
use deadpool_postgres::GenericClient;
use tokio_postgres::Row;
use uuid::Uuid;

const COLUMNS: &str = "id,trade_id,role,chain,address,derivation_index,status";
const INSERT: &str = "INSERT INTO otc_temp_wallets(id,trade_id,role,chain,address,derivation_index,salt,key_ciphertext,parent_wallet_id,raw) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) ON CONFLICT DO NOTHING";
const FOR_TRADE: &str = "SELECT id,trade_id,role,chain,address,derivation_index,status FROM otc_temp_wallets WHERE trade_id=$1 ORDER BY created_at";
const BY_ADDRESS: &str = "SELECT id,trade_id,role,chain,address,derivation_index,status FROM otc_temp_wallets WHERE chain=$1 AND address=$2 AND status='active' ORDER BY created_at DESC LIMIT 1";
const SET_STATUS: &str = "UPDATE otc_temp_wallets SET status=$2,updated_at=now() WHERE id=$1";
const RECYCLE: &str =
    "UPDATE otc_temp_wallets SET trade_id=NULL,status='recycled',updated_at=now() WHERE id=$1";
const RETURN_TO_POOL: &str = "WITH wallet AS (
 UPDATE otc_temp_wallets SET trade_id=NULL,funding_id=NULL,role='usd',pool_state='preparing',
 pool_token=CASE WHEN $4::bigint=0 THEN NULL ELSE $3 END,pool_dust=$4,
 pool_polled_at=NULL,updated_at=now()
 WHERE id=$1 AND trade_id=$2 AND status='active' AND EXISTS (
   SELECT 1 FROM otc_temp_settlements WHERE wallet_id=$1 AND trade_id=$2 AND state IN ('payout_confirmed','refund_submitted','refund_claim'))
 RETURNING id)
 UPDATE otc_temp_settlements SET state=CASE WHEN state='payout_confirmed' THEN 'settled' ELSE 'refunded' END,
 last_error=NULL,updated_at=now() WHERE trade_id=$2 AND wallet_id IN (SELECT id FROM wallet)";
const TREASURY: &str = "SELECT id,chain,address,derivation_index,salt,key_ciphertext,raw FROM otc_temp_wallets WHERE role='treasury' AND trade_id IS NULL AND chain=$1 AND status='active' ORDER BY created_at LIMIT 1";
const LOCK_POOL_SLOT: &str =
    "SELECT id,address,derivation_index,salt,key_ciphertext FROM otc_temp_wallets
 WHERE trade_id IS NULL AND funding_id IS NULL AND chain=$1 AND role IN ('usd','usd_in')
   AND status='active' AND pool_state='ready' AND (pool_token IS NULL OR pool_token=$2)
   AND ($3 OR pool_dust=0)
 ORDER BY pool_dust DESC,updated_at,id LIMIT 1 FOR UPDATE SKIP LOCKED";
const ATTACH_POOL_SLOT: &str = "UPDATE otc_temp_wallets SET trade_id=$2,role=$3,updated_at=now()
 WHERE id=$1 AND trade_id IS NULL AND funding_id IS NULL AND status='active' AND role=$3
 AND (pool_state='leased' OR role='ever')";
const DELETE_ROLE: &str = "UPDATE otc_temp_wallets SET status='deleted',updated_at=now() WHERE trade_id=$1 AND role=$2 AND status<>'deleted'";
const INSERT_SETTLEMENT: &str = "INSERT INTO otc_temp_settlements(trade_id,wallet_id) VALUES($1,$2) ON CONFLICT (trade_id) DO NOTHING";
const SETTLEMENT_STATE: &str = "SELECT state FROM otc_temp_settlements WHERE trade_id=$1";
/// The USD payout is released only after the EVER worker has forwarded the
/// buyer's EVER from the temporary wallet (`ever_state='paid'`). A deal with no
/// EVER temporary wallet keeps the legacy direct flow.
const DUE_SETTLEMENTS: &str = "SELECT s.trade_id,s.wallet_id,w.chain,w.role,w.address,w.derivation_index,w.salt,w.key_ciphertext,t.body,s.state,s.reference,s.fee_reference,s.attempts,s.deposit_address,s.deposit_memo,s.quote_id,s.source_units,s.minimum_units,s.reserve_units,s.output_signed_transaction,s.payout_signed_transaction,s.fee_signed_transaction,s.deposit_reference FROM otc_temp_settlements s JOIN otc_temp_wallets w ON w.id=s.wallet_id JOIN otc_p2p_trades t ON t.id=s.trade_id WHERE t.state IN ('delivery_pending','completed') AND ((s.state='awaiting_payment' AND (s.quote_attempts=0 OR s.updated_at<=now()-interval '2 minutes') AND (s.ever_state='paid' OR NOT EXISTS(SELECT 1 FROM otc_temp_wallets ew WHERE ew.trade_id=s.trade_id AND ew.role='ever' AND ew.status='active'))) OR s.state IN ('payout_submitted','intents_submitted','intents_payout_submitted','payout_confirmed','fee_submitted') OR (s.state IN ('payout_claim','intents_payout_claim') AND s.updated_at<now()-interval '2 minutes') OR (s.state IN ('settled','fee_retained') AND t.state='delivery_pending' AND (s.ever_state='paid' OR NOT EXISTS(SELECT 1 FROM otc_temp_wallets ew WHERE ew.trade_id=s.trade_id AND ew.role='ever' AND ew.status='active')))) AND s.attempts<10 ORDER BY s.last_polled_at NULLS FIRST,s.updated_at LIMIT 20";
const CLAIM: &str = "UPDATE otc_temp_settlements SET state='payout_claim',updated_at=now() WHERE trade_id=$1 AND state='awaiting_payment' AND (quote_attempts=0 OR updated_at<=now()-interval '2 minutes')";
const DEFER_INTENTS_QUOTE: &str = "UPDATE otc_temp_settlements SET state='awaiting_payment',quote_attempts=quote_attempts+1,last_error=$2,intents_progress=$3,updated_at=now() WHERE trade_id=$1 AND state='payout_claim' AND reference IS NULL AND deposit_reference IS NULL AND payout_signed_transaction IS NULL";
const RELEASE_PAYOUT_CLAIM: &str = "UPDATE otc_temp_settlements SET state='awaiting_payment',last_error=$2,updated_at=now() WHERE trade_id=$1 AND state='payout_claim'";
const CLAIM_INTENTS_PAYOUT: &str = "UPDATE otc_temp_settlements SET state='intents_payout_claim',updated_at=now() WHERE trade_id=$1 AND state='intents_submitted'";
const SET_INTENTS_PAYOUT_REFERENCE: &str = "UPDATE otc_temp_settlements SET reference=$2,output_signed_transaction=$3,state='intents_payout_submitted',last_error=NULL,updated_at=now() WHERE trade_id=$1 AND state='intents_payout_claim'";
const RESET_INTENTS_PAYOUT: &str = "UPDATE otc_temp_settlements SET reference=deposit_reference,output_signed_transaction=NULL,state='intents_submitted',last_error=$2,updated_at=now() WHERE trade_id=$1 AND state='intents_payout_submitted' AND reference=$3";
/// A deal that ends without a payout returns the payer's deposit, so the
/// temporary wallet never keeps funds nobody is settling. Only a wallet with
/// no signed payout can be refunded: once an envelope is persisted it is
/// `payout_submitted` and is never selected here.
const REFUNDABLE: &str = "SELECT s.trade_id,s.wallet_id,w.chain,w.role,w.address,w.derivation_index,w.salt,w.key_ciphertext,t.body,s.state,s.reference,s.fee_reference,s.attempts,s.deposit_address,s.deposit_memo,s.quote_id,s.source_units,s.minimum_units,s.reserve_units,s.output_signed_transaction,s.payout_signed_transaction,s.fee_signed_transaction,s.deposit_reference FROM otc_temp_settlements s JOIN otc_temp_wallets w ON w.id=s.wallet_id JOIN otc_p2p_trades t ON t.id=s.trade_id WHERE t.state IN ('expired','cancelled') AND w.role<>'ever' AND (s.state='awaiting_payment' OR (s.state='refund_claim' AND s.updated_at<now()-interval '2 minutes') OR s.state='refund_submitted') AND s.ever_state IS DISTINCT FROM 'paid' AND s.attempts<10 ORDER BY s.last_polled_at NULLS FIRST,s.updated_at LIMIT 20";
const CLAIM_REFUND: &str = "UPDATE otc_temp_settlements SET state='refund_claim',updated_at=now() WHERE trade_id=$1 AND state='awaiting_payment'";
const SET_REFUND_REFERENCE: &str = "UPDATE otc_temp_settlements SET reference=$2,payout_signed_transaction=$3,state='refund_submitted',last_error=NULL,updated_at=now() WHERE trade_id=$1 AND state='refund_claim'";
const SET_STATE: &str =
    "UPDATE otc_temp_settlements SET state=$2,last_error=$3,updated_at=now() WHERE trade_id=$1";
const STALL_EXPIRED_INTENTS: &str = "UPDATE otc_temp_settlements SET state='stalled',last_error='NEAR Intents delivery remains unresolved after two hours; operator review required',updated_at=now() WHERE trade_id=$1 AND state='intents_submitted' AND intents_started_at < now()-interval '2 hours'";
const SET_PAYOUT_REFERENCE: &str = "UPDATE otc_temp_settlements SET reference=$2,state='payout_submitted',last_error=NULL,updated_at=now() WHERE trade_id=$1 AND state IN ('awaiting_payment','payout_claim')";
const SET_FEE_REFERENCE: &str = "UPDATE otc_temp_settlements SET fee_reference=$2,fee_signed_transaction=$3,state='fee_submitted',last_error=NULL,updated_at=now() WHERE trade_id=$1 AND state='payout_confirmed'";
/// Non-EVM payouts are signed by the deal wallet itself, so the exact envelope
/// is stored before broadcast and replayed if the first response is lost.
const SET_TEMP_PAYOUT_REFERENCE: &str = "UPDATE otc_temp_settlements SET reference=$2,payout_signed_transaction=$3,state='payout_submitted',last_error=NULL,updated_at=now() WHERE trade_id=$1 AND state IN ('awaiting_payment','payout_claim')";
const SET_TREASURY_PAYMENT: &str = "UPDATE otc_temp_settlements SET reference=$2,reserve_units=$3,payout_signed_transaction=$4,state='payout_submitted',last_error=NULL,updated_at=now() WHERE trade_id=$1 AND state IN ('awaiting_payment','payout_claim')";
const SET_INTENTS_QUOTE: &str = "UPDATE otc_temp_settlements SET reference=$2,deposit_reference=$2,deposit_address=$3,deposit_memo=$4,quote_id=$5,source_units=$6,minimum_units=$7,payout_signed_transaction=$8,intents_started_at=now(),intents_progress=NULL,quote_attempts=0,state='intents_submitted',last_error=NULL,updated_at=now() WHERE trade_id=$1 AND state='payout_claim'";
const WALLET_SECRET_FOR_ROLE: &str = "SELECT chain,address,derivation_index,salt,key_ciphertext FROM otc_temp_wallets WHERE trade_id=$1 AND role=$2 AND status='active' LIMIT 1";
/// A row that keeps failing stops being selected at ten attempts, so the tenth
/// failure moves it to an explicit terminal state instead of freezing in a live
/// one that still looks actionable.
const NOTE_ERROR: &str = "UPDATE otc_temp_settlements SET attempts=attempts+1,last_error=$2,state=CASE WHEN attempts+1>=10 THEN 'stalled' ELSE state END,updated_at=now() WHERE trade_id=$1";
/// Gas funding claims one signer per deal wallet role. A stale claim is
/// retried after the same two-minute window used by payouts, so a crashed
/// worker cannot wedge a deal forever.
const CLAIM_GAS: &str = "INSERT INTO otc_temp_gas(trade_id,role,address,state) VALUES($1,$2,$3,'claim') ON CONFLICT(trade_id,role) DO UPDATE SET state='claim',address=EXCLUDED.address,updated_at=now() WHERE otc_temp_gas.state='pending' OR (otc_temp_gas.state='claim' AND otc_temp_gas.updated_at<now()-interval '2 minutes')";
/// A retry after an ambiguous RPC response replays exactly these bytes.
const SET_GAS_SIGNED: &str = "UPDATE otc_temp_gas SET state='submitted',reference=$3,signed_transaction=$4,chain=$5,sender=$6,submitted_at=now(),last_polled_at=NULL,last_error=NULL,updated_at=now() WHERE trade_id=$1 AND role=$2 AND state='claim'";
const COMPLETE_GAS: &str = "UPDATE otc_temp_gas SET state='pending',reference=NULL,signed_transaction=NULL,submitted_at=NULL,attempts=0,last_error=NULL,updated_at=now() WHERE trade_id=$1 AND role=$2 AND state='submitted' AND reference=$3";
const NOTE_GAS_ERROR: &str = "UPDATE otc_temp_gas SET attempts=attempts+1,state=CASE WHEN attempts+1>=10 THEN 'failed' ELSE 'pending' END,reference=NULL,signed_transaction=NULL,submitted_at=NULL,last_error=$4,updated_at=now() WHERE trade_id=$1 AND role=$2 AND ((state='claim' AND $3::text IS NULL) OR (state='submitted' AND reference=$3))";
const NOTE_GAS_BROADCAST_ERROR: &str = "UPDATE otc_temp_gas SET last_error=$4,updated_at=now() WHERE trade_id=$1 AND role=$2 AND state='submitted' AND reference=$3";
const GAS_FUNDING_STATE: &str = "SELECT state FROM otc_temp_gas WHERE trade_id=$1 AND role=$2";
const PENDING_TREASURY_SEND: &str = "SELECT EXISTS(SELECT 1 FROM otc_temp_gas g WHERE g.state='submitted' AND (g.chain=$1 OR (g.chain IS NULL AND EXISTS(SELECT 1 FROM otc_temp_wallets w WHERE w.address=g.address AND w.chain=$1)))) OR EXISTS(SELECT 1 FROM otc_temp_gas_topups WHERE chain=$1 AND state='submitted') OR EXISTS(SELECT 1 FROM otc_temp_wallets WHERE chain=$1 AND pool_state='funding')";
// Older envelopes can recover their chain from the wallet that received the gas.
const GAS_TO_RECONCILE: &str = "
    WITH due AS (
        SELECT trade_id,role FROM otc_temp_gas WHERE state='submitted'
        ORDER BY last_polled_at NULLS FIRST,submitted_at LIMIT 20
    ), polled AS (
        UPDATE otc_temp_gas g SET last_polled_at=now()
        FROM due WHERE g.trade_id=due.trade_id AND g.role=due.role RETURNING g.*
    )
    SELECT g.trade_id,g.role,g.reference,g.signed_transaction,g.sender,
           COALESCE(g.submitted_at<now()-interval '30 minutes',false),
           COALESCE(g.chain,w.chain),g.address
    FROM polled g
    LEFT JOIN LATERAL (
        SELECT chain FROM otc_temp_wallets WHERE g.chain IS NULL AND address=g.address
        ORDER BY (trade_id IS NOT DISTINCT FROM g.trade_id AND role=g.role) DESC, id LIMIT 1
    ) w ON true";
/// EVER is forwarded to the buyer once both deposits are verified. The USD
/// payout then waits for `ever_state='paid'`; the buyer receives the asset
/// before the seller's withheld stablecoin is released.
const DUE_EVER: &str = "SELECT s.trade_id,s.wallet_id,w.chain,w.address,w.derivation_index,w.salt,w.key_ciphertext,t.body,s.ever_state,s.ever_reference,s.ever_attempts,s.ever_signed_message,s.ever_signed_at < now()-interval '12 minutes' FROM otc_temp_settlements s JOIN otc_p2p_trades t ON t.id=s.trade_id JOIN otc_temp_wallets w ON w.trade_id=s.trade_id AND w.role='ever' WHERE (t.state='delivery_pending' OR (t.state='cancelled' AND t.body->>'offer_refund'='ever')) AND (w.status='active' OR s.ever_state='submitted') AND (s.ever_state IS NULL OR s.ever_state='pending' OR (s.ever_state IN ('claim','submitted','underfunded') AND s.updated_at<now()-interval '2 minutes')) AND s.ever_attempts<60 AND EXISTS(SELECT 1 FROM otc_p2p_attempts a WHERE a.trade_id=s.trade_id AND a.kind='payout' AND a.state='verified' AND a.instructions->'leg'->>'recipient'=w.address) AND (t.body->>'offer_refund'='ever' OR EXISTS(SELECT 1 FROM otc_p2p_attempts p WHERE p.trade_id=s.trade_id AND p.kind='payment' AND p.state='verified')) ORDER BY s.updated_at LIMIT 20";
const CLAIM_EVER: &str = "UPDATE otc_temp_settlements SET ever_state='claim',ever_error=NULL,updated_at=now() WHERE trade_id=$1 AND (ever_state IS NULL OR ever_state='pending' OR (ever_state IN ('claim','underfunded') AND updated_at<now()-interval '2 minutes'))";
const SET_EVER_SIGNED: &str = "UPDATE otc_temp_settlements SET ever_state='submitted',ever_reference=$2,ever_signed_message=$3,ever_signed_at=now(),ever_attempts=0,ever_error=NULL,updated_at=now() WHERE trade_id=$1 AND ever_state='claim'";
// Allow clock skew beyond the ten-minute message lifetime. Preserve the
// overall retry budget and compare the old hash before replacing it.
const RESIGN_EVER: &str = "UPDATE otc_temp_settlements SET ever_reference=$2,ever_signed_message=$3,ever_signed_at=now(),ever_attempts=ever_attempts+1,ever_error=NULL,updated_at=now() WHERE trade_id=$1 AND ever_state='submitted' AND ever_reference=$4 AND ever_signed_at < now()-interval '12 minutes' AND ever_attempts<59";
const SET_EVER_STATE: &str = "UPDATE otc_temp_settlements SET ever_state=$2,
    state=CASE WHEN $2='paid' AND EXISTS (SELECT 1 FROM otc_p2p_trades t WHERE t.id=$1 AND t.body->>'offer_refund'='ever')
               THEN 'refunded' ELSE state END,
    ever_reference=COALESCE($3,ever_reference),ever_error=$4,updated_at=now() WHERE trade_id=$1";
const NOTE_EVER_ERROR: &str = "UPDATE otc_temp_settlements SET ever_attempts=ever_attempts+1,ever_error=$2,ever_state=CASE WHEN ever_state IN ('paid','failed') THEN ever_state WHEN ever_attempts+1>=60 THEN 'failed' WHEN ever_state='submitted' THEN 'submitted' ELSE 'pending' END,updated_at=now() WHERE trade_id=$1";

#[derive(Clone, Debug)]
pub(crate) struct TempWallet {
    pub id: Uuid,
    pub trade_id: Option<Uuid>,
    pub role: String,
    pub chain: String,
    pub address: String,
    pub derivation_index: i32,
    pub status: String,
}

fn row(row: &Row) -> TempWallet {
    TempWallet {
        id: row.get("id"),
        trade_id: row.get("trade_id"),
        role: row.get("role"),
        chain: row.get("chain"),
        address: row.get("address"),
        derivation_index: row.get("derivation_index"),
        status: row.get("status"),
    }
}

/// Inserts one wallet row, returning `false` when `(trade_id, role)` already
/// exists so a repeated Accept cannot create a second address.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn insert(
    client: &(impl GenericClient + Sync),
    id: &Uuid,
    trade_id: Option<&Uuid>,
    role: &str,
    chain: &str,
    address: &str,
    derivation_index: u32,
    salt: &[u8],
    key_ciphertext: &[u8],
    parent_wallet_id: Option<&Uuid>,
    raw: bool,
) -> Result<bool> {
    let index = i32::try_from(derivation_index)
        .map_err(|_| crate::otc::error::invalid("derivation index is out of range"))?;
    let inserted = client
        .execute(
            INSERT,
            &[
                id,
                &trade_id,
                &role,
                &chain,
                &address,
                &index,
                &salt,
                &key_ciphertext,
                &parent_wallet_id,
                &raw,
            ],
        )
        .await?;
    Ok(inserted == 1)
}

#[derive(Clone, Debug)]
pub(crate) struct SettlementRow {
    pub trade_id: Uuid,
    pub wallet_id: Uuid,
    pub chain: String,
    pub role: String,
    pub address: String,
    pub derivation_index: i32,
    pub salt: Vec<u8>,
    pub key_ciphertext: Vec<u8>,
    pub body: serde_json::Value,
    pub state: String,
    pub reference: Option<String>,
    pub fee_reference: Option<String>,
    pub attempts: i32,
    pub deposit_address: Option<String>,
    pub deposit_memo: Option<String>,
    pub quote_id: Option<String>,
    pub source_units: Option<String>,
    pub minimum_units: Option<String>,
    /// Net fronted from the platform reserve when this is set.
    pub reserve_units: Option<String>,
    pub output_signed_transaction: Option<Vec<u8>>,
    pub payout_signed_transaction: Option<Vec<u8>>,
    pub fee_signed_transaction: Option<Vec<u8>>,
    pub deposit_reference: Option<String>,
}

/// One permanent platform treasury for a chain, including its gas reserve.
/// It is stored with salted encryption and is never deleted.
#[derive(Clone)]
pub(crate) struct TreasuryWallet {
    pub id: Uuid,
    pub chain: String,
    pub address: String,
    pub derivation_index: i32,
    pub salt: Vec<u8>,
    pub key_ciphertext: Vec<u8>,
    pub raw: bool,
}

/// A previously derived USD address atomically attached to one new deal.
pub(crate) struct PooledWallet {
    pub id: Uuid,
    pub address: String,
    pub derivation_index: i32,
    pub salt: Vec<u8>,
    pub key_ciphertext: Vec<u8>,
}

pub(crate) struct WalletSecret {
    pub chain: String,
    pub address: String,
    pub derivation_index: i32,
    pub salt: Vec<u8>,
    pub key_ciphertext: Vec<u8>,
}

/// One funded `ever` temporary wallet whose USD side already settled.
#[derive(Clone)]
pub(crate) struct EverPayoutRow {
    pub trade_id: Uuid,
    pub wallet_id: Uuid,
    pub chain: String,
    pub address: String,
    pub derivation_index: i32,
    pub salt: Vec<u8>,
    pub key_ciphertext: Vec<u8>,
    pub body: serde_json::Value,
    pub ever_state: Option<String>,
    pub ever_reference: Option<String>,
    pub ever_attempts: i32,
    pub ever_signed_message: Option<Vec<u8>>,
    pub ever_expired: bool,
}

pub(crate) async fn insert_settlement(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    wallet_id: &Uuid,
) -> Result<()> {
    client
        .execute(INSERT_SETTLEMENT, &[trade_id, wallet_id])
        .await?;
    Ok(())
}

/// Atomically takes the right to sign one payout. A second worker sees `false`
/// and leaves the row to the winner.
pub(crate) async fn claim_awaiting(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
) -> Result<bool> {
    Ok(client.execute(CLAIM, &[trade_id]).await? == 1)
}

pub(crate) async fn defer_intents_quote(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    error: &crate::otc::error::Error,
) -> Result<()> {
    use crate::otc::error::Error;
    let reason = match error {
        Error::IntentsPairUnavailable => "intents_pair_unavailable",
        Error::IntentsQuoteUnavailable => "intents_quote_unavailable",
        Error::IntentsQuoteOverBudget => "intents_quote_over_budget",
        _ => return Err(crate::otc::error::invalid("unexpected quote failure")),
    };
    client
        .execute(
            DEFER_INTENTS_QUOTE,
            &[trade_id, &error.to_string(), &reason],
        )
        .await?;
    Ok(())
}

pub(crate) async fn record_intents_progress(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    progress: &str,
) -> Result<()> {
    client
        .execute(
            "UPDATE otc_temp_settlements SET intents_progress=$2 WHERE trade_id=$1
        AND state='intents_submitted' AND intents_progress IS DISTINCT FROM $2",
            &[trade_id, &progress],
        )
        .await?;
    Ok(())
}

pub(crate) async fn intents_funds_seen(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
) -> Result<bool> {
    Ok(client
        .query_one(
            "SELECT intents_progress IS NOT NULL FROM otc_temp_settlements WHERE trade_id=$1",
            &[trade_id],
        )
        .await?
        .get(0))
}

pub(crate) async fn release_payout_claim(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    error: &str,
) -> Result<()> {
    client
        .execute(RELEASE_PAYOUT_CLAIM, &[trade_id, &error])
        .await?;
    Ok(())
}

/// Only publish an allowlisted stage. RPC errors, signatures and wallet
/// material stay on the operator side of the API.
pub(crate) async fn settlement_phase(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
) -> Result<Option<(String, bool)>> {
    let row = client.query_opt(
        "SELECT CASE
            WHEN s.ever_state='failed' THEN 'ever_failed'
            WHEN s.ever_state='underfunded' THEN 'ever_underfunded'
            WHEN s.ever_state='submitted' AND s.ever_attempts>=10 THEN 'ever_delayed'
            WHEN s.ever_state='submitted' THEN 'ever_submitted'
            WHEN s.ever_state IS DISTINCT FROM 'paid' AND EXISTS (
                SELECT 1 FROM otc_temp_wallets w WHERE w.trade_id=s.trade_id AND w.role='ever' AND w.status='active'
            ) THEN 'ever_pending'
            WHEN s.state='intents_refunded' THEN 'intents_refunded'
            WHEN s.state IN ('failed','stalled') THEN 'settlement_review'
            WHEN EXISTS (SELECT 1 FROM otc_temp_gas g WHERE g.trade_id=s.trade_id
                AND (g.state='failed' OR (g.state='submitted' AND g.submitted_at<now()-interval '30 minutes')))
                THEN 'gas_delayed'
            WHEN s.state='awaiting_payment' AND s.intents_progress='intents_quote_over_budget'
                THEN 'intents_quote_over_budget'
            WHEN s.state='awaiting_payment' AND s.quote_attempts>0 THEN 'intents_quote_retry'
            WHEN s.state='intents_submitted' AND s.intents_progress='INCOMPLETE_DEPOSIT'
                THEN 'intents_review'
            WHEN s.state='intents_submitted' AND s.intents_progress IN ('PROCESSING','DEPOSIT_CONFIRMED')
                THEN 'intents_processing'
            WHEN s.state='intents_submitted' AND s.intents_progress IS NULL THEN 'intents_submitted'
            ELSE 'stablecoin_pending' END, s.ever_state IS NOT DISTINCT FROM 'paid'
         FROM otc_temp_settlements s WHERE s.trade_id=$1", &[trade_id],
    ).await?;
    Ok(row.map(|row| (row.get(0), row.get(1))))
}

pub(crate) async fn settlement_state(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
) -> Result<Option<String>> {
    Ok(client
        .query_opt(SETTLEMENT_STATE, &[trade_id])
        .await?
        .map(|row| row.get(0)))
}

fn settlement(row: &Row) -> SettlementRow {
    SettlementRow {
        trade_id: row.get(0),
        wallet_id: row.get(1),
        chain: row.get(2),
        role: row.get(3),
        address: row.get(4),
        derivation_index: row.get(5),
        salt: row.get(6),
        key_ciphertext: row.get(7),
        body: row.get(8),
        state: row.get(9),
        reference: row.get(10),
        fee_reference: row.get(11),
        attempts: row.get(12),
        deposit_address: row.get(13),
        deposit_memo: row.get(14),
        quote_id: row.get(15),
        source_units: row.get(16),
        minimum_units: row.get(17),
        reserve_units: row.get(18),
        output_signed_transaction: row.get(19),
        payout_signed_transaction: row.get(20),
        fee_signed_transaction: row.get(21),
        deposit_reference: row.get(22),
    }
}

/// Keep concurrent worker instances from preparing transfers from the same
/// treasury. The transaction holds only the lock, so it can be rolled back
/// independently of the signed envelopes already persisted by the worker.
pub(crate) async fn lock_settlement_worker(
    client: &deadpool_postgres::Transaction<'_>,
) -> Result<bool> {
    Ok(client
        .query_one(
            "SELECT pg_try_advisory_xact_lock(hashtextextended('otc_temp_settlement_worker',0))",
            &[],
        )
        .await?
        .get(0))
}

pub(crate) async fn pending_treasury_send(
    client: &(impl GenericClient + Sync),
    chain: &str,
) -> Result<bool> {
    Ok(client
        .query_one(PENDING_TREASURY_SEND, &[&chain])
        .await?
        .get(0))
}

pub(crate) async fn mark_polled(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
) -> Result<()> {
    client
        .execute(
            "UPDATE otc_temp_settlements SET last_polled_at=now() WHERE trade_id=$1",
            &[trade_id],
        )
        .await?;
    Ok(())
}

pub(crate) async fn stall_unconfirmed(
    client: &(impl GenericClient + Sync),
    row: &SettlementRow,
    reason: &str,
) -> Result<()> {
    client.execute(
        "UPDATE otc_temp_settlements SET state='stalled',last_error=$3,updated_at=now() WHERE trade_id=$1 AND state=$2 AND updated_at<now()-interval '30 minutes'",
        &[&row.trade_id, &row.state, &reason],
    ).await?;
    Ok(())
}

pub(crate) async fn mark_payout_confirmed(
    client: &(impl GenericClient + Sync),
    row: &SettlementRow,
) -> Result<()> {
    client.execute(
        "UPDATE otc_temp_settlements SET state='payout_confirmed',attempts=0,last_error=NULL,updated_at=now() WHERE trade_id=$1 AND state=$2 AND reference IS NOT DISTINCT FROM $3",
        &[&row.trade_id, &row.state, &row.reference],
    ).await?;
    Ok(())
}

pub(crate) async fn due_settlements(
    client: &(impl GenericClient + Sync),
) -> Result<Vec<SettlementRow>> {
    Ok(client
        .query(DUE_SETTLEMENTS, &[])
        .await?
        .iter()
        .map(settlement)
        .collect())
}

/// Settlements whose deal closed without a payout, so the deposit goes back to
/// the payer.
pub(crate) async fn refundable_settlements(
    client: &(impl GenericClient + Sync),
) -> Result<Vec<SettlementRow>> {
    Ok(client
        .query(REFUNDABLE, &[])
        .await?
        .iter()
        .map(settlement)
        .collect())
}

pub(crate) async fn claim_refund(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
) -> Result<bool> {
    Ok(client.execute(CLAIM_REFUND, &[trade_id]).await? == 1)
}

pub(crate) async fn set_refund_reference(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    reference: &str,
    signed_transaction: &[u8],
) -> Result<()> {
    let updated = client
        .execute(
            SET_REFUND_REFERENCE,
            &[trade_id, &reference, &signed_transaction],
        )
        .await?;
    if updated != 1 {
        return Err(crate::otc::error::Error::Conflict(
            "refund claim was lost before it was persisted".into(),
        ));
    }
    Ok(())
}

pub(crate) async fn set_state(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    state: &str,
    error: Option<&str>,
) -> Result<()> {
    client
        .execute(SET_STATE, &[trade_id, &state, &error])
        .await?;
    Ok(())
}

/// Stops automatic settlement after a funded Intents swap remains pending for
/// two hours. Funds stay on custodial addresses for operator reconciliation.
pub(crate) async fn stall_expired_intents(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
) -> Result<bool> {
    Ok(client.execute(STALL_EXPIRED_INTENTS, &[trade_id]).await? == 1)
}

pub(crate) async fn set_payout_reference(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    reference: &str,
) -> Result<()> {
    client
        .execute(SET_PAYOUT_REFERENCE, &[trade_id, &reference])
        .await?;
    Ok(())
}

pub(crate) async fn set_temp_payout_reference(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    reference: &str,
    signed_transaction: &[u8],
) -> Result<()> {
    let updated = client
        .execute(
            SET_TEMP_PAYOUT_REFERENCE,
            &[trade_id, &reference, &signed_transaction],
        )
        .await?;
    if updated != 1 {
        return Err(crate::otc::error::Error::Conflict(
            "temporary payout claim was lost before it was persisted".into(),
        ));
    }
    Ok(())
}

/// Persists the fee sweep envelope before it is broadcast. Returns `false` when
/// another worker already moved the row to `fee_submitted`, so the caller must
/// not broadcast a second envelope.
pub(crate) async fn set_fee_reference(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    reference: &str,
    signed_transaction: &[u8],
) -> Result<bool> {
    let updated = client
        .execute(
            SET_FEE_REFERENCE,
            &[trade_id, &reference, &signed_transaction],
        )
        .await?;
    Ok(updated > 0)
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn set_intents_quote(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    reference: &str,
    deposit_address: &str,
    deposit_memo: Option<&str>,
    quote_id: &str,
    source_units: &str,
    minimum_units: &str,
    signed_transaction: &[u8],
) -> Result<()> {
    let updated = client
        .execute(
            SET_INTENTS_QUOTE,
            &[
                trade_id,
                &reference,
                &deposit_address,
                &deposit_memo,
                &quote_id,
                &source_units,
                &minimum_units,
                &signed_transaction,
            ],
        )
        .await?;
    if updated != 1 {
        return Err(crate::otc::error::Error::Conflict(
            "Intents deposit claim was lost before it was persisted".into(),
        ));
    }
    Ok(())
}

pub(crate) async fn set_intents_payout_reference(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    reference: &str,
    signed_transaction: &[u8],
) -> Result<()> {
    let updated = client
        .execute(
            SET_INTENTS_PAYOUT_REFERENCE,
            &[trade_id, &reference, &signed_transaction],
        )
        .await?;
    if updated != 1 {
        return Err(crate::otc::error::Error::Conflict(
            "cross-network payout claim was lost before it was persisted".into(),
        ));
    }
    Ok(())
}

pub(crate) async fn claim_intents_payout(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
) -> Result<bool> {
    Ok(client.execute(CLAIM_INTENTS_PAYOUT, &[trade_id]).await? == 1)
}

pub(crate) async fn reset_temp_payout(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    reference: &str,
) -> Result<()> {
    client.execute(
        "UPDATE otc_temp_settlements SET reference=NULL,payout_signed_transaction=NULL,state='awaiting_payment',updated_at=now() WHERE trade_id=$1 AND state='payout_submitted' AND reference=$2",
        &[trade_id, &reference],
    ).await?;
    Ok(())
}

pub(crate) async fn reset_intents_deposit(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    reference: &str,
) -> Result<()> {
    client.execute(
        "UPDATE otc_temp_settlements SET reference=NULL,deposit_reference=NULL,payout_signed_transaction=NULL,deposit_address=NULL,deposit_memo=NULL,quote_id=NULL,source_units=NULL,minimum_units=NULL,intents_started_at=NULL,state='awaiting_payment',updated_at=now() WHERE trade_id=$1 AND state='intents_submitted' AND deposit_reference=$2 AND intents_progress IS NULL",
        &[trade_id, &reference],
    ).await?;
    Ok(())
}

pub(crate) async fn reset_intents_payout(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    reference: &str,
    reason: &str,
) -> Result<()> {
    client
        .execute(RESET_INTENTS_PAYOUT, &[trade_id, &reason, &reference])
        .await?;
    Ok(())
}

pub(crate) async fn wallet_secret_for_role(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    role: &str,
) -> Result<Option<WalletSecret>> {
    Ok(client
        .query_opt(WALLET_SECRET_FOR_ROLE, &[trade_id, &role])
        .await?
        .map(|row| WalletSecret {
            chain: row.get("chain"),
            address: row.get("address"),
            derivation_index: row.get("derivation_index"),
            salt: row.get("salt"),
            key_ciphertext: row.get("key_ciphertext"),
        }))
}

/// Marks the net as fronted from the reserve and records the payout hash.
pub(crate) async fn set_treasury_payment(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    reference: &str,
    units: &str,
    signed_transaction: &[u8],
) -> Result<()> {
    client
        .execute(
            SET_TREASURY_PAYMENT,
            &[trade_id, &reference, &units, &signed_transaction],
        )
        .await?;
    Ok(())
}

pub(crate) async fn note_error(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    error: &str,
) -> Result<()> {
    client.execute(NOTE_ERROR, &[trade_id, &error]).await?;
    Ok(())
}

/// Atomically takes the right to sign one treasury-to-temp gas transfer for
/// a deal wallet role.
pub(crate) async fn claim_gas(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    role: &str,
    address: &str,
) -> Result<bool> {
    Ok(client
        .execute(CLAIM_GAS, &[trade_id, &role, &address])
        .await?
        == 1)
}

pub(crate) struct SubmittedGas {
    pub trade_id: Uuid,
    pub role: String,
    pub reference: Option<String>,
    pub signed: Option<Vec<u8>>,
    pub sender: Option<String>,
    pub overdue: bool,
    pub chain: Option<String>,
    pub address: String,
}

pub(crate) async fn gas_funding_state(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    role: &str,
) -> Result<Option<String>> {
    Ok(client
        .query_opt(GAS_FUNDING_STATE, &[trade_id, &role])
        .await?
        .map(|row| row.get(0)))
}

pub(crate) async fn gas_to_reconcile(
    client: &(impl GenericClient + Sync),
) -> Result<Vec<SubmittedGas>> {
    Ok(client
        .query(GAS_TO_RECONCILE, &[])
        .await?
        .into_iter()
        .map(|row| SubmittedGas {
            trade_id: row.get(0),
            role: row.get(1),
            reference: row.get(2),
            signed: row.get(3),
            sender: row.get(4),
            overdue: row.get(5),
            chain: row.get(6),
            address: row.get(7),
        })
        .collect())
}

pub(crate) async fn set_gas_signed(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    role: &str,
    reference: &str,
    signed: &[u8],
    chain: &str,
    sender: &str,
) -> Result<bool> {
    Ok(client
        .execute(
            SET_GAS_SIGNED,
            &[trade_id, &role, &reference, &signed, &chain, &sender],
        )
        .await?
        == 1)
}

pub(crate) async fn complete_gas(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    role: &str,
    reference: &str,
) -> Result<()> {
    client
        .execute(COMPLETE_GAS, &[trade_id, &role, &reference])
        .await?;
    Ok(())
}

pub(crate) async fn note_gas_error(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    role: &str,
    reference: Option<&str>,
    error: &str,
) -> Result<()> {
    client
        .execute(NOTE_GAS_ERROR, &[trade_id, &role, &reference, &error])
        .await?;
    Ok(())
}

pub(crate) async fn note_gas_broadcast_error(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    role: &str,
    reference: &str,
    error: &str,
) -> Result<()> {
    client
        .execute(
            NOTE_GAS_BROADCAST_ERROR,
            &[trade_id, &role, &reference, &error],
        )
        .await?;
    Ok(())
}

pub(crate) async fn for_trade(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
) -> Result<Vec<TempWallet>> {
    Ok(client
        .query(FOR_TRADE, &[trade_id])
        .await?
        .iter()
        .map(row)
        .collect())
}

pub(crate) async fn by_address(
    client: &(impl GenericClient + Sync),
    chain: &str,
    address: &str,
) -> Result<Option<TempWallet>> {
    Ok(client
        .query_opt(BY_ADDRESS, &[&chain, &address])
        .await?
        .as_ref()
        .map(row))
}

pub(crate) async fn set_status(
    client: &(impl GenericClient + Sync),
    id: &Uuid,
    status: &str,
) -> Result<()> {
    client.execute(SET_STATUS, &[id, &status]).await?;
    Ok(())
}

/// Detaches a wallet from its deal and returns it to the reusable pool.
pub(crate) async fn recycle(client: &(impl GenericClient + Sync), id: &Uuid) -> Result<()> {
    client.execute(RECYCLE, &[id]).await?;
    Ok(())
}

/// Settles the original deal atomically with returning its dust-bearing wallet.
pub(crate) async fn return_to_pool(
    client: &(impl GenericClient + Sync),
    id: &Uuid,
    trade_id: &Uuid,
    token: &str,
    dust: i64,
) -> Result<()> {
    let returned = client
        .execute(RETURN_TO_POOL, &[id, trade_id, &token, &dust])
        .await?;
    if returned != 1 {
        return Err(crate::otc::error::Error::Conflict(
            "temporary wallet could not be safely returned to the pool".into(),
        ));
    }
    Ok(())
}

/// The active platform reserve for a chain, if it has been provisioned.
pub(crate) async fn treasury(
    client: &(impl GenericClient + Sync),
    chain: &str,
) -> Result<Option<TreasuryWallet>> {
    Ok(client
        .query_opt(TREASURY, &[&chain])
        .await?
        .map(|row| TreasuryWallet {
            id: row.get("id"),
            chain: row.get("chain"),
            address: row.get("address"),
            derivation_index: row.get("derivation_index"),
            salt: row.get("salt"),
            key_ciphertext: row.get("key_ciphertext"),
            raw: row.get("raw"),
        }))
}

/// Locks one empty USD slot under the caller's deal transaction. Row locking
/// with SKIP LOCKED ensures concurrent accepts can never receive the same
/// deposit address.
pub(crate) async fn lock_pool_slot(
    client: &(impl GenericClient + Sync),
    chain: &str,
    token: &str,
    input: bool,
) -> Result<Option<PooledWallet>> {
    Ok(client
        .query_opt(LOCK_POOL_SLOT, &[&chain, &token, &input])
        .await?
        .map(|row| PooledWallet {
            id: row.get("id"),
            address: row.get("address"),
            derivation_index: row.get("derivation_index"),
            salt: row.get("salt"),
            key_ciphertext: row.get("key_ciphertext"),
        }))
}

/// Attaches a slot locked earlier in the same transaction after its trade row
/// exists (the wallet row has a foreign key to that trade).
pub(crate) async fn attach_pool_slot(
    client: &(impl GenericClient + Sync),
    wallet_id: &Uuid,
    trade_id: &Uuid,
    role: &str,
) -> Result<()> {
    let attached = client
        .execute(ATTACH_POOL_SLOT, &[wallet_id, trade_id, &role])
        .await?;
    if attached != 1 {
        return Err(crate::otc::error::Error::Conflict(
            "temporary wallet slot was claimed concurrently".into(),
        ));
    }
    Ok(())
}

pub(crate) async fn due_ever_payouts(
    client: &(impl GenericClient + Sync),
) -> Result<Vec<EverPayoutRow>> {
    Ok(client
        .query(DUE_EVER, &[])
        .await?
        .iter()
        .map(|row| EverPayoutRow {
            trade_id: row.get(0),
            wallet_id: row.get(1),
            chain: row.get(2),
            address: row.get(3),
            derivation_index: row.get(4),
            salt: row.get(5),
            key_ciphertext: row.get(6),
            body: row.get(7),
            ever_state: row.get(8),
            ever_reference: row.get(9),
            ever_attempts: row.get(10),
            ever_signed_message: row.get(11),
            ever_expired: row.get::<_, Option<bool>>(12).unwrap_or(false),
        })
        .collect())
}

/// Claims one payout so competing workers cannot create distinct signed
/// messages for the same temporary wallet.
pub(crate) async fn claim_ever_payout(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
) -> Result<bool> {
    Ok(client.execute(CLAIM_EVER, &[trade_id]).await? == 1)
}

/// Stores the exact signed message and its chain reference before broadcast.
pub(crate) async fn set_ever_signed(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    reference: &str,
    signed_message: &[u8],
) -> Result<bool> {
    Ok(client
        .execute(SET_EVER_SIGNED, &[trade_id, &reference, &signed_message])
        .await?
        == 1)
}

/// Replaces a persisted EVER message that expired without reaching the chain.
/// Only the winner of the reference guard can broadcast the replacement.
pub(crate) async fn resign_ever(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    previous: &str,
    reference: &str,
    signed_message: &[u8],
) -> Result<bool> {
    Ok(client
        .execute(
            RESIGN_EVER,
            &[trade_id, &reference, &signed_message, &previous],
        )
        .await?
        == 1)
}

pub(crate) async fn set_ever_state(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    state: &str,
    reference: Option<&str>,
    error: Option<&str>,
) -> Result<()> {
    client
        .execute(SET_EVER_STATE, &[trade_id, &state, &reference, &error])
        .await?;
    Ok(())
}

pub(crate) async fn note_ever_error(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    error: &str,
) -> Result<()> {
    client.execute(NOTE_EVER_ERROR, &[trade_id, &error]).await?;
    Ok(())
}

/// Soft-deletes every wallet row of one role for a deal (the Ever temp after
/// its payout). Rows are kept for forensics, never hard-deleted.
pub(crate) async fn delete_role(
    client: &(impl GenericClient + Sync),
    trade_id: &Uuid,
    role: &str,
) -> Result<()> {
    client.execute(DELETE_ROLE, &[trade_id, &role]).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        ATTACH_POOL_SLOT, CLAIM_EVER, CLAIM_GAS, COLUMNS, COMPLETE_GAS, DELETE_ROLE, DUE_EVER,
        DUE_SETTLEMENTS, GAS_TO_RECONCILE, LOCK_POOL_SLOT, NOTE_ERROR, NOTE_EVER_ERROR,
        NOTE_GAS_BROADCAST_ERROR, NOTE_GAS_ERROR, REFUNDABLE, RETURN_TO_POOL, SET_EVER_SIGNED,
        SET_GAS_SIGNED, SET_INTENTS_QUOTE, SET_TREASURY_PAYMENT, STALL_EXPIRED_INTENTS, TREASURY,
    };

    #[test]
    fn the_attempt_cap_becomes_a_terminal_stalled_state() {
        assert!(NOTE_ERROR.contains("THEN 'stalled'"));
        assert!(NOTE_ERROR.contains("attempts+1>=10"));
    }

    #[test]
    fn reserve_rows_are_pool_wallets_and_payouts_record_their_amount() {
        assert!(TREASURY.contains("role='treasury'"));
        assert!(TREASURY.contains("trade_id IS NULL"));
        assert!(TREASURY.contains("status='active'"));
        assert!(SET_TREASURY_PAYMENT.contains("reserve_units=$3"));
        assert!(SET_TREASURY_PAYMENT.contains("payout_signed_transaction=$4"));
        assert!(SET_TREASURY_PAYMENT.contains("state='payout_submitted'"));
        assert!(DELETE_ROLE.contains("status='deleted'"));
        assert!(DUE_EVER.contains("w.role='ever'"));
        assert!(DUE_EVER.contains("a.instructions->'leg'->>'recipient'=w.address"));
        assert!(CLAIM_EVER.contains("ever_state='claim'"));
        assert!(SET_EVER_SIGNED.contains("ever_signed_message=$3"));
        assert!(SET_EVER_SIGNED.contains("WHERE trade_id=$1 AND ever_state='claim'"));
    }

    #[test]
    fn a_submitted_ever_payout_stays_recoverable_after_its_wallet_is_retired() {
        // A panic or a throttled RPC after `delete_role` must not hide the row
        // from the worker: the signed reference is enough to finish it.
        assert!(DUE_EVER.contains("(w.status='active' OR s.ever_state='submitted')"));
    }

    #[test]
    fn usd_is_released_only_after_ever_reaches_the_buyer() {
        // The USD worker must not pay the seller while the EVER worker still
        // holds the buyer's asset. Both deposits are required before EVER moves.
        assert!(DUE_SETTLEMENTS.contains("s.state='awaiting_payment'"));
        assert!(DUE_SETTLEMENTS.contains("s.ever_state='paid'"));
        assert!(DUE_SETTLEMENTS.contains("ew.role='ever'"));
        assert!(REFUNDABLE.contains("s.ever_state IS DISTINCT FROM 'paid'"));
        assert!(DUE_EVER.contains("a.kind='payout' AND a.state='verified'"));
        assert!(DUE_EVER.contains("p.kind='payment' AND p.state='verified'"));
        assert!(!DUE_EVER.contains("s.state IN ('settled'"));
        // A completion retry after `settled` must not reopen the paid EVER leg.
        assert!(DUE_SETTLEMENTS.contains("s.state IN ('settled','fee_retained')"));
        assert!(NOTE_EVER_ERROR.contains("ever_state IN ('paid','failed')"));
    }

    #[test]
    fn usd_pool_slots_are_selected_atomically_and_reassigned_with_the_trade() {
        assert!(LOCK_POOL_SLOT.contains("role IN ('usd','usd_in')"));
        assert!(LOCK_POOL_SLOT.contains("trade_id IS NULL"));
        assert!(LOCK_POOL_SLOT.contains("FOR UPDATE SKIP LOCKED"));
        assert!(ATTACH_POOL_SLOT.contains("trade_id=$2"));
        assert!(ATTACH_POOL_SLOT.contains("trade_id IS NULL"));
        assert!(RETURN_TO_POOL.contains("SET trade_id=NULL"));
        assert!(RETURN_TO_POOL.contains("trade_id=$2 AND status='active'"));
        assert!(RETURN_TO_POOL.contains("THEN 'settled'"));
    }

    #[test]
    fn gas_funding_persists_the_envelope_and_replays_it() {
        assert!(CLAIM_GAS.contains("ON CONFLICT(trade_id,role)"));
        assert!(CLAIM_GAS.contains("state='pending'"));
        assert!(SET_GAS_SIGNED.contains("signed_transaction=$4"));
        assert!(SET_GAS_SIGNED.contains("state='claim'"));
        assert!(COMPLETE_GAS.contains("state='submitted' AND reference=$3"));
        assert!(NOTE_GAS_BROADCAST_ERROR.contains("state='submitted'"));
        assert!(GAS_TO_RECONCILE.contains("g.reference,g.signed_transaction"));
        assert!(NOTE_GAS_ERROR.contains("attempts+1>=10"));
        assert!(GAS_TO_RECONCILE.contains("FROM otc_temp_gas"));
    }

    #[test]
    fn intents_pending_timeout_is_measured_from_quote_creation() {
        assert!(SET_INTENTS_QUOTE.contains("intents_started_at=now()"));
        assert!(STALL_EXPIRED_INTENTS.contains("intents_started_at < now()-interval '2 hours'"));
        assert!(STALL_EXPIRED_INTENTS.contains("state='intents_submitted'"));
        assert!(STALL_EXPIRED_INTENTS.contains("state='stalled'"));
    }

    #[test]
    fn selects_every_field_the_view_reads() {
        for column in [
            "id",
            "trade_id",
            "role",
            "chain",
            "address",
            "derivation_index",
            "status",
        ] {
            assert!(COLUMNS.contains(column), "{column}");
        }
    }
}

// ---------------------------------------------------------------------------
// Treasury gas top-up (automatic USDT->native swap when treasury runs low)
// ---------------------------------------------------------------------------

const INSERT_GAS_TOPUP: &str =
    "INSERT INTO otc_temp_gas_topups(id,chain,treasury_address) \
     SELECT $1,$2,$3 \
     WHERE pg_try_advisory_xact_lock(hashtextextended($2,0)) \
       AND NOT EXISTS(SELECT 1 FROM otc_temp_gas_topups WHERE chain=$2 AND state NOT IN ('completed','failed'))";
const ACTIVE_GAS_TOPUP: &str =
    "SELECT id,state,reference,deposit_address,deposit_memo,quote_id,source_units,target_units,intents_started_at,attempts \
     FROM otc_temp_gas_topups \
     WHERE chain=$1 AND state NOT IN ('completed','failed') \
     ORDER BY created_at DESC LIMIT 1";
const SET_GAS_TOPUP_SUBMITTED: &str =
    "UPDATE otc_temp_gas_topups SET state='submitted',reference=$2,signed_transaction=$3,deposit_address=$4,deposit_memo=$5,quote_id=$6,source_units=$7,target_units=$8,last_error=NULL,updated_at=now() \
     WHERE id=$1 AND state='claim'";
const SET_GAS_TOPUP_INTENTS: &str = "UPDATE otc_temp_gas_topups \
     SET state='intents_submitted',intents_started_at=now(),last_error=NULL,updated_at=now() \
     WHERE id=$1 AND state='submitted'";
const SET_GAS_TOPUP_COMPLETED: &str =
    "UPDATE otc_temp_gas_topups SET state='completed',last_error=NULL,updated_at=now() WHERE id=$1";
const FAIL_GAS_TOPUP: &str =
    "UPDATE otc_temp_gas_topups SET state='failed',last_error=$2,updated_at=now() WHERE id=$1 AND state='submitted'";
const NOTE_GAS_TOPUP_ERROR: &str = "UPDATE otc_temp_gas_topups \
     SET attempts=attempts+1,last_error=$2,\
         state=CASE WHEN attempts+1>=10 THEN 'failed' ELSE state END,updated_at=now() \
     WHERE id=$1";
const STALL_EXPIRED_GAS_TOPUP: &str =
    "UPDATE otc_temp_gas_topups \
     SET state='stalled',last_error='NEAR Intents status remained pending for over 2 hours; operator review required',updated_at=now() \
     WHERE id=$1 AND state='intents_submitted' AND intents_started_at < now()-interval '2 hours'";
const GET_TOPUP_SIGNED: &str = "SELECT signed_transaction FROM otc_temp_gas_topups WHERE id=$1";

#[derive(Clone, Debug)]
pub(crate) struct GasTopupRow {
    pub id: Uuid,
    pub state: String,
    pub reference: Option<String>,
    pub deposit_address: Option<String>,
    pub deposit_memo: Option<String>,
    pub quote_id: Option<String>,
    pub source_units: Option<String>,
    pub target_units: Option<String>,
    pub intents_started_at: Option<chrono::DateTime<chrono::Utc>>,
    pub attempts: i32,
}

pub(crate) async fn insert_gas_topup(
    client: &(impl GenericClient + Sync),
    id: &Uuid,
    chain: &str,
    treasury_address: &str,
) -> Result<bool> {
    Ok(client
        .execute(INSERT_GAS_TOPUP, &[id, &chain, &treasury_address])
        .await?
        == 1)
}

pub(crate) async fn active_gas_topup(
    client: &(impl GenericClient + Sync),
    chain: &str,
) -> Result<Option<GasTopupRow>> {
    Ok(client
        .query_opt(ACTIVE_GAS_TOPUP, &[&chain])
        .await?
        .map(|row| GasTopupRow {
            id: row.get(0),
            state: row.get(1),
            reference: row.get(2),
            deposit_address: row.get(3),
            deposit_memo: row.get(4),
            quote_id: row.get(5),
            source_units: row.get(6),
            target_units: row.get(7),
            intents_started_at: row.get(8),
            attempts: row.get(9),
        }))
}

pub(crate) async fn set_gas_topup_submitted(
    client: &(impl GenericClient + Sync),
    id: &Uuid,
    reference: &str,
    signed: &[u8],
    deposit_address: &str,
    deposit_memo: Option<&str>,
    quote_id: &str,
    source_units: &str,
    target_units: &str,
) -> Result<bool> {
    Ok(client
        .execute(
            SET_GAS_TOPUP_SUBMITTED,
            &[
                id,
                &reference,
                &signed,
                &deposit_address,
                &deposit_memo,
                &quote_id,
                &source_units,
                &target_units,
            ],
        )
        .await?
        == 1)
}

pub(crate) async fn set_gas_topup_intents(
    client: &(impl GenericClient + Sync),
    id: &Uuid,
) -> Result<()> {
    client.execute(SET_GAS_TOPUP_INTENTS, &[id]).await?;
    Ok(())
}

pub(crate) async fn fail_gas_topup(
    client: &(impl GenericClient + Sync),
    id: &Uuid,
    error: &str,
) -> Result<()> {
    client.execute(FAIL_GAS_TOPUP, &[id, &error]).await?;
    Ok(())
}

pub(crate) async fn set_gas_topup_completed(
    client: &(impl GenericClient + Sync),
    id: &Uuid,
) -> Result<()> {
    client.execute(SET_GAS_TOPUP_COMPLETED, &[id]).await?;
    Ok(())
}

pub(crate) async fn note_gas_topup_error(
    client: &(impl GenericClient + Sync),
    id: &Uuid,
    error: &str,
) -> Result<()> {
    client.execute(NOTE_GAS_TOPUP_ERROR, &[id, &error]).await?;
    Ok(())
}

pub(crate) async fn stall_expired_gas_topup(
    client: &(impl GenericClient + Sync),
    id: &Uuid,
) -> Result<bool> {
    Ok(client.execute(STALL_EXPIRED_GAS_TOPUP, &[id]).await? == 1)
}

/// Returns the persisted signed transaction bytes for a topup row, used to
/// re-broadcast after an ambiguous RPC response.
pub(crate) async fn gas_topup_signed(
    client: &(impl GenericClient + Sync),
    id: &Uuid,
) -> Result<Option<Vec<u8>>> {
    Ok(client
        .query_opt(GET_TOPUP_SIGNED, &[id])
        .await?
        .and_then(|row| row.get(0)))
}

#[cfg(test)]
mod topup_tests {
    use super::{
        ACTIVE_GAS_TOPUP, FAIL_GAS_TOPUP, INSERT_GAS_TOPUP, NOTE_GAS_TOPUP_ERROR,
        SET_GAS_TOPUP_COMPLETED, SET_GAS_TOPUP_INTENTS, SET_GAS_TOPUP_SUBMITTED,
        STALL_EXPIRED_GAS_TOPUP,
    };

    #[test]
    fn gas_topup_state_machine_queries_are_consistent() {
        assert!(INSERT_GAS_TOPUP.contains("otc_temp_gas_topups"));
        assert!(INSERT_GAS_TOPUP.contains("pg_try_advisory_xact_lock"));
        assert!(INSERT_GAS_TOPUP.contains("state NOT IN ('completed','failed')"));
        assert!(ACTIVE_GAS_TOPUP.contains("state NOT IN ('completed','failed')"));
        assert!(SET_GAS_TOPUP_SUBMITTED.contains("state='submitted'"));
        assert!(SET_GAS_TOPUP_SUBMITTED.contains("deposit_address=$4"));
        assert!(SET_GAS_TOPUP_SUBMITTED.contains("quote_id=$6"));
        assert!(SET_GAS_TOPUP_INTENTS.contains("intents_started_at=now()"));
        assert!(SET_GAS_TOPUP_INTENTS.contains("state='submitted'"));
        assert!(SET_GAS_TOPUP_COMPLETED.contains("state='completed'"));
        assert!(FAIL_GAS_TOPUP.contains("state='failed'"));
        assert!(NOTE_GAS_TOPUP_ERROR.contains("attempts+1>=10"));
        assert!(STALL_EXPIRED_GAS_TOPUP.contains("state='stalled'"));
        assert!(STALL_EXPIRED_GAS_TOPUP.contains("2 hours"));
        assert!(include_str!("../../../migrations/otc_temp_gas_topup.sql").contains("'stalled'"));
    }
}
