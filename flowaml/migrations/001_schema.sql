-- FlowAML wallet risk storage. Every address is stored in canonical form for
-- its network so EVM checks share one key and base58 chains keep their case.
CREATE TABLE IF NOT EXISTS aml_entries (
    id BIGSERIAL PRIMARY KEY,
    network TEXT NOT NULL DEFAULT 'any',
    address TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('sanction', 'freeze', 'label')),
    category TEXT NOT NULL,
    label TEXT NOT NULL,
    source TEXT NOT NULL DEFAULT 'manual',
    reference TEXT,
    risk_weight INTEGER NOT NULL DEFAULT 0 CHECK (risk_weight BETWEEN 0 AND 100),
    active BOOLEAN NOT NULL DEFAULT TRUE,
    metadata JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (network, address, kind, category, label)
);
CREATE INDEX IF NOT EXISTS aml_entries_address_idx ON aml_entries (address);
CREATE INDEX IF NOT EXISTS aml_entries_network_address_idx ON aml_entries (network, address);

CREATE TABLE IF NOT EXISTS aml_checks (
    network TEXT NOT NULL,
    address TEXT NOT NULL,
    score SMALLINT NOT NULL CHECK (score BETWEEN 1 AND 10),
    rating TEXT NOT NULL CHECK (rating IN ('danger', 'mistrust', 'safe')),
    risk_score SMALLINT NOT NULL CHECK (risk_score BETWEEN 0 AND 100),
    findings JSONB NOT NULL DEFAULT '[]'::jsonb,
    breakdown JSONB NOT NULL DEFAULT '{}'::jsonb,
    checked_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (network, address)
);

CREATE TABLE IF NOT EXISTS aml_requests (
    id UUID PRIMARY KEY,
    network TEXT NOT NULL,
    address TEXT NOT NULL,
    score SMALLINT,
    risk_score SMALLINT,
    rating TEXT,
    cached BOOLEAN NOT NULL DEFAULT FALSE,
    findings_count INTEGER NOT NULL DEFAULT 0,
    requested_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS aml_requests_requested_idx ON aml_requests (requested_at DESC);
CREATE INDEX IF NOT EXISTS aml_requests_address_idx ON aml_requests (address, network);
