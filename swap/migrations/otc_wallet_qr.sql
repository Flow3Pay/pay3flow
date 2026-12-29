-- Transient address suggestions only. There is deliberately no order or account ID.
CREATE UNLOGGED TABLE IF NOT EXISTS otc_wallet_qr (
    reader uuid PRIMARY KEY,
    writer uuid UNIQUE NOT NULL,
    network text NOT NULL,
    address text,
    expires_at timestamptz NOT NULL DEFAULT now() + interval '5 minutes'
);
