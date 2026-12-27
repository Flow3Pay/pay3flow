-- Activation precedes any trade or funding id. NULL is a legacy wallet,
-- treasury, or EVER wallet. Never presume that an old detached key is ready.
ALTER TABLE otc_temp_wallets
 ADD COLUMN IF NOT EXISTS pool_state TEXT CHECK (pool_state IN
   ('preparing','funding','funded','deploying','ready','leased','closing','returning','closed','blocked')),
 ADD COLUMN IF NOT EXISTS pool_token TEXT,
 ADD COLUMN IF NOT EXISTS pool_dust BIGINT NOT NULL DEFAULT 0 CHECK (pool_dust BETWEEN 0 AND 999999),
 ADD COLUMN IF NOT EXISTS pool_reference TEXT,
 ADD COLUMN IF NOT EXISTS pool_signed BYTEA,
 ADD COLUMN IF NOT EXISTS pool_treasury TEXT,
 ADD COLUMN IF NOT EXISTS pool_error TEXT,
 ADD COLUMN IF NOT EXISTS pool_last_sent_at TIMESTAMPTZ,
 ADD COLUMN IF NOT EXISTS pool_failures SMALLINT NOT NULL DEFAULT 0,
 ADD COLUMN IF NOT EXISTS pool_polled_at TIMESTAMPTZ;
CREATE INDEX IF NOT EXISTS otc_temp_pool_work ON otc_temp_wallets(chain,pool_state,pool_polled_at)
 WHERE pool_state IS NOT NULL AND pool_state <> 'closed';
-- Protect reissued addresses even if two spellings of a transfer reference
-- are submitted. Keep pre-migration verified attempts in the replay boundary.
ALTER TABLE otc_p2p_attempts ADD COLUMN IF NOT EXISTS temp_receipt_historical_duplicate BOOLEAN NOT NULL DEFAULT FALSE;
DO $$ BEGIN
    IF to_regclass('otc_temp_wallet_receipts') IS NULL THEN
        WITH ranked AS (
            SELECT id, row_number() OVER (
                PARTITION BY temp_wallet_id,evidence->>'identity' ORDER BY updated_at,id
            ) AS receipt_rank
            FROM otc_p2p_attempts WHERE state='verified' AND temp_wallet_id IS NOT NULL
              AND chain NOT IN ('solana','everscale') AND evidence->>'identity' IS NOT NULL
        )
        UPDATE otc_p2p_attempts a SET temp_receipt_historical_duplicate=TRUE
        FROM ranked r WHERE a.id=r.id AND r.receipt_rank>1;
    END IF;
END $$;
CREATE UNIQUE INDEX IF NOT EXISTS otc_temp_wallet_receipts
 ON otc_p2p_attempts(temp_wallet_id, (evidence->>'identity')) WHERE state='verified'
 AND temp_wallet_id IS NOT NULL AND chain NOT IN ('solana','everscale')
 AND NOT temp_receipt_historical_duplicate;

-- Detached children made by the previous recycling worker have never
-- received a deposit. Check them just like new keys before first use.
UPDATE otc_temp_wallets w SET pool_state='preparing'
 WHERE pool_state IS NULL AND status='active' AND parent_wallet_id IS NOT NULL
 AND trade_id IS NULL AND funding_id IS NULL AND role IN ('usd','usd_in')
 AND NOT EXISTS (SELECT 1 FROM otc_p2p_attempts a WHERE a.temp_wallet_id=w.id)
 AND NOT EXISTS (SELECT 1 FROM otc_temp_settlements s WHERE s.wallet_id=w.id);

-- Older settlements detached the key but left no fee ledger on the wallet.
-- Recover only a single, unambiguous denomination and recheck it on chain.
WITH history AS (
 SELECT s.wallet_id,
   COALESCE(t.body->'temp_wallet'->>'token',t.body->>'stablecoin_contract',t.body->>'usdt_contract') AS token,
   t.body->'fee_policy'->>'gross_units' AS gross,
   COALESCE(s.source_units,t.body->'fee_policy'->>'net_units') AS spent,
   s.state='settled' AND s.fee_reference IS NULL AND s.reserve_units IS NULL AS retained
 FROM otc_temp_wallets w JOIN otc_temp_settlements s ON s.wallet_id=w.id
 JOIN otc_p2p_trades t ON t.id=s.trade_id
 WHERE w.pool_state IS NULL AND w.status='active' AND NOT w.raw
   AND w.trade_id IS NULL AND w.funding_id IS NULL AND w.role IN ('usd','usd_in')
), totals AS (
 SELECT wallet_id,min(token) AS token,
   sum(CASE WHEN gross ~ '^[0-9]{1,38}$' AND spent ~ '^[0-9]{1,38}$'
       THEN gross::numeric-spent::numeric END) AS dust
 FROM history GROUP BY wallet_id
 HAVING count(DISTINCT token)=1 AND bool_and(retained AND token IS NOT NULL
   AND COALESCE(gross ~ '^[0-9]{1,38}$' AND spent ~ '^[0-9]{1,38}$',false))
)
UPDATE otc_temp_wallets w SET pool_state='preparing',pool_token=t.token,
    pool_dust=t.dust::bigint,updated_at=now()
 FROM totals t WHERE w.id=t.wallet_id AND t.dust BETWEEN 0 AND 999999;
