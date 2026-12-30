ALTER TABLE b2b_merchants ADD COLUMN IF NOT EXISTS wallet_address TEXT;
ALTER TABLE b2b_merchants ALTER COLUMN user_id DROP NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS b2b_merchants_wallet_idx ON b2b_merchants(wallet_address);

DO $$ BEGIN
    ALTER TABLE b2b_merchants ADD CONSTRAINT b2b_merchant_one_identity
        CHECK ((user_id IS NULL) <> (wallet_address IS NULL));
EXCEPTION WHEN duplicate_object THEN NULL;
END $$;

CREATE TABLE IF NOT EXISTS b2b_wallet_challenges (
    id UUID PRIMARY KEY,
    address TEXT NOT NULL,
    message TEXT NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    consumed_at TIMESTAMPTZ
);
CREATE INDEX IF NOT EXISTS b2b_wallet_challenge_address_idx ON b2b_wallet_challenges(address);
CREATE INDEX IF NOT EXISTS b2b_wallet_challenge_expiry_idx ON b2b_wallet_challenges(expires_at);

ALTER TABLE b2b_wallet_challenges ADD COLUMN IF NOT EXISTS chain TEXT NOT NULL DEFAULT 'ethereum';
ALTER TABLE b2b_wallet_challenges ADD COLUMN IF NOT EXISTS sign_in_origin TEXT;

CREATE TABLE IF NOT EXISTS b2b_wallet_sessions (
    token_hash BYTEA PRIMARY KEY,
    merchant_id UUID NOT NULL REFERENCES b2b_merchants(id),
    expires_at TIMESTAMPTZ NOT NULL
);
CREATE INDEX IF NOT EXISTS b2b_wallet_session_expiry_idx ON b2b_wallet_sessions(expires_at);
