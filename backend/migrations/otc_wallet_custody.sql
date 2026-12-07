CREATE TABLE IF NOT EXISTS otc_wallet_custody_preferences (
 network TEXT NOT NULL CHECK(network=lower(network) AND length(network) BETWEEN 1 AND 64),
 address TEXT NOT NULL CHECK(address<>'' AND length(address)<=256),
 custodial BOOLEAN NOT NULL DEFAULT FALSE,
 created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
 updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
 PRIMARY KEY(network,address),
 FOREIGN KEY(network,address) REFERENCES otc_login_wallets(chain,address) ON DELETE CASCADE
);
