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
 ADD COLUMN IF NOT EXISTS pool_polled_at TIMESTAMPTZ;
CREATE INDEX IF NOT EXISTS otc_temp_pool_work ON otc_temp_wallets(chain,pool_state,pool_polled_at)
 WHERE pool_state IS NOT NULL AND pool_state <> 'closed';
-- Protect reissued addresses even if two spellings of a transfer reference
-- are submitted. Keep pre-migration verified attempts in the replay boundary.
CREATE UNIQUE INDEX IF NOT EXISTS otc_temp_wallet_receipts
 ON otc_p2p_attempts(temp_wallet_id, (evidence->>'identity')) WHERE state='verified'
 AND temp_wallet_id IS NOT NULL AND chain NOT IN ('solana','everscale');

-- Detached children made by the previous recycling worker have never
-- received a deposit. Check them just like new keys before first use.
UPDATE otc_temp_wallets w SET pool_state='preparing'
 WHERE pool_state IS NULL AND status='active' AND parent_wallet_id IS NOT NULL
 AND trade_id IS NULL AND funding_id IS NULL AND role IN ('usd','usd_in')
 AND NOT EXISTS (SELECT 1 FROM otc_p2p_attempts a WHERE a.temp_wallet_id=w.id)
 AND NOT EXISTS (SELECT 1 FROM otc_temp_settlements s WHERE s.wallet_id=w.id);
