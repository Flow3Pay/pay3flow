-- Settlement state for stablecoin temporary wallets (spec phases D/E).
-- One row per deal that uses a temporary USD wallet.
CREATE TABLE IF NOT EXISTS otc_temp_settlements (
 trade_id UUID PRIMARY KEY REFERENCES otc_p2p_trades(id) ON DELETE CASCADE,
 wallet_id UUID NOT NULL REFERENCES otc_temp_wallets(id),
 state TEXT NOT NULL DEFAULT 'awaiting_payment'
   CHECK(state IN ('awaiting_payment','payout_claim','payout_submitted','payout_confirmed','intents_submitted','intents_payout_claim','intents_payout_submitted','intents_refunded','fee_submitted','fee_retained','stalled','settled','failed','refund_claim','refund_submitted','refunded')),
 reference TEXT,
 fee_reference TEXT,
 deposit_address TEXT,
 deposit_memo TEXT,
 quote_id TEXT,
 intents_started_at TIMESTAMPTZ,
 source_units TEXT,
 minimum_units TEXT,
 -- Net paid from the platform reserve instead of the temporary wallet; the
 -- withheld deposit is then swept in full to the fee recipient.
 reserve_units TEXT,
 output_signed_transaction BYTEA,
 payout_signed_transaction BYTEA,
 fee_signed_transaction BYTEA,
 attempts INTEGER NOT NULL DEFAULT 0,
 last_error TEXT,
 updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
-- Tables created by an earlier build gain the Intents columns in place.
ALTER TABLE otc_temp_settlements ADD COLUMN IF NOT EXISTS deposit_address TEXT;
ALTER TABLE otc_temp_settlements ADD COLUMN IF NOT EXISTS deposit_memo TEXT;
ALTER TABLE otc_temp_settlements ADD COLUMN IF NOT EXISTS deposit_reference TEXT;
UPDATE otc_temp_settlements SET deposit_reference=reference
 WHERE state IN ('intents_submitted','intents_payout_claim') AND deposit_reference IS NULL;
ALTER TABLE otc_temp_settlements ADD COLUMN IF NOT EXISTS quote_id TEXT;
ALTER TABLE otc_temp_settlements ADD COLUMN IF NOT EXISTS intents_started_at TIMESTAMPTZ;
UPDATE otc_temp_settlements SET intents_started_at=updated_at
 WHERE state='intents_submitted' AND intents_started_at IS NULL;
ALTER TABLE otc_temp_settlements ADD COLUMN IF NOT EXISTS source_units TEXT;
ALTER TABLE otc_temp_settlements ADD COLUMN IF NOT EXISTS minimum_units TEXT;
ALTER TABLE otc_temp_settlements ADD COLUMN IF NOT EXISTS reserve_units TEXT;
ALTER TABLE otc_temp_settlements ADD COLUMN IF NOT EXISTS output_signed_transaction BYTEA;
ALTER TABLE otc_temp_settlements ADD COLUMN IF NOT EXISTS payout_signed_transaction BYTEA;
ALTER TABLE otc_temp_settlements ADD COLUMN IF NOT EXISTS fee_signed_transaction BYTEA;
ALTER TABLE otc_temp_settlements ADD COLUMN IF NOT EXISTS last_polled_at TIMESTAMPTZ;
-- Persist the reason for an unsigned retry and positive deposit observations.
ALTER TABLE otc_temp_settlements ADD COLUMN IF NOT EXISTS intents_progress TEXT;
ALTER TABLE otc_temp_settlements ADD COLUMN IF NOT EXISTS quote_attempts INTEGER NOT NULL DEFAULT 0;
ALTER TABLE otc_temp_settlements DROP CONSTRAINT IF EXISTS otc_temp_settlements_state_check;
ALTER TABLE otc_temp_settlements ADD CONSTRAINT otc_temp_settlements_state_check
  CHECK(state IN ('awaiting_payment','payout_claim','payout_submitted','payout_confirmed','intents_submitted','intents_payout_claim','intents_payout_submitted','intents_refunded','fee_submitted','fee_retained','stalled','settled','failed','refund_claim','refund_submitted','refunded'));
-- Earlier builds had a narrower state check; widen it in place.
CREATE INDEX IF NOT EXISTS otc_temp_settlements_due
 ON otc_temp_settlements(state, updated_at);

-- Treasury-to-deal-wallet native gas funding, one row per deal wallet role.
-- The signed envelope is stored before broadcast so an ambiguous RPC response
-- can replay the same transfer instead of signing a second one.
CREATE TABLE IF NOT EXISTS otc_temp_gas (
 trade_id UUID NOT NULL REFERENCES otc_p2p_trades(id) ON DELETE CASCADE,
 role TEXT NOT NULL,
 address TEXT NOT NULL,
 state TEXT NOT NULL DEFAULT 'pending'
   CHECK(state IN ('pending','claim','submitted','failed')),
 reference TEXT,
 signed_transaction BYTEA,
 attempts INTEGER NOT NULL DEFAULT 0,
 last_error TEXT,
 updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
 PRIMARY KEY(trade_id, role)
);
ALTER TABLE otc_temp_gas ADD COLUMN IF NOT EXISTS submitted_at TIMESTAMPTZ;
ALTER TABLE otc_temp_gas ADD COLUMN IF NOT EXISTS chain TEXT;
ALTER TABLE otc_temp_gas ADD COLUMN IF NOT EXISTS sender TEXT;
ALTER TABLE otc_temp_gas ADD COLUMN IF NOT EXISTS last_polled_at TIMESTAMPTZ;
UPDATE otc_temp_gas SET submitted_at=updated_at WHERE state='submitted' AND submitted_at IS NULL;
CREATE INDEX IF NOT EXISTS otc_temp_gas_due ON otc_temp_gas(state, updated_at);
