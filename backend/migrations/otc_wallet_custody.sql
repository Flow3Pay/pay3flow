ALTER TABLE otc_wallet_challenges
 DROP CONSTRAINT IF EXISTS otc_wallet_challenges_chain_check;
ALTER TABLE otc_wallet_challenges
 ADD CONSTRAINT otc_wallet_challenges_chain_check
 CHECK(chain IN ('ethereum','everscale','gnosis','arbitrum-one','base','polygon-pos','avalanche-c','bnb-smart-chain','optimism','sei','near','tron','solana','sui','ton','aptos'));
ALTER TABLE otc_login_wallets
 DROP CONSTRAINT IF EXISTS otc_login_wallets_chain_check;
ALTER TABLE otc_login_wallets
 ADD CONSTRAINT otc_login_wallets_chain_check
 CHECK(chain IN ('ethereum','everscale','gnosis','arbitrum-one','base','polygon-pos','avalanche-c','bnb-smart-chain','optimism','sei','near','tron','solana','sui','ton','aptos'));

-- Upgrade verified wallets only after widening the login chain constraint.
-- Expiry affects transfers, not account ownership. Preserve case-sensitive
-- Solana and TRON keys and never guess between multiple legacy owners.
INSERT INTO otc_login_wallets(chain,address,actor)
 SELECT chain,canonical,min(actor) FROM (
   SELECT chain,actor,CASE WHEN chain IN ('ethereum','everscale')
     THEN lower(address) ELSE address END AS canonical
   FROM otc_wallets WHERE chain IN ('ethereum','everscale','gnosis','arbitrum-one','base','polygon-pos','avalanche-c','bnb-smart-chain','optimism','sei','near','tron','solana','sui','ton','aptos')
 ) verified
 GROUP BY chain,canonical HAVING count(DISTINCT actor)=1
 ON CONFLICT DO NOTHING;

CREATE TABLE IF NOT EXISTS otc_wallet_custody_preferences (
 network TEXT NOT NULL CHECK(network=lower(network) AND length(network) BETWEEN 1 AND 64),
 address TEXT NOT NULL CHECK(address<>'' AND length(address)<=256),
 custodial BOOLEAN NOT NULL DEFAULT FALSE,
 created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
 updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
 PRIMARY KEY(network,address),
 FOREIGN KEY(network,address) REFERENCES otc_login_wallets(chain,address) ON DELETE CASCADE
);
