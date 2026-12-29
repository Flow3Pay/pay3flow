use std::collections::{BTreeSet, HashSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use pay3flow_swap::provider_adapter::{P2pAdapterMarket, ProviderAdapters, WorkflowConfig};
use pay3flow_swap::providers::{ProviderExchangeMethod, ProviderFeeModel, ProviderGuidance};
use serde::Deserialize;

#[path = "providerfile_code.rs"]
mod providerfile_code;

#[path = "providerfile_test.rs"]
mod providerfile_test;

use providerfile_code::{normalize_path_source, CodeSource};
use providerfile_test::TestBlock;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProviderFile {
    #[serde(default)]
    exchange_methods: Vec<ProviderExchangeMethod>,
    #[serde(default)]
    currency_exceptions: Vec<String>,
    buy: Option<RawProvider>,
    sell: Option<RawProvider>,
    adapter: Option<ProviderAdapters>,
    workflow: Option<WorkflowConfig>,
    fees: Option<ProviderFeeModel>,
    guidance: Option<ProviderGuidance>,
    code: Option<RawCodeBlock>,
    test: Option<TestBlock>,
    review_code: Option<RawReviewCodeBlock>,
    #[serde(default)]
    payment_methods: Vec<RawPaymentMethod>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCodeBlock {
    language: String,
    source: CodeSource,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawReviewCodeBlock {
    language: String,
    source: CodeSource,
    profile_host: Option<String>,
    #[serde(default)]
    profile_hosts: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProvider {
    source_url: String,
    name: String,
    #[serde(rename = "currency")]
    currencies: Vec<String>,
    #[serde(default)]
    banks: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPaymentMethod {
    id: String,
    name: String,
    #[serde(default = "default_payment_method_role")]
    role: String,
    country: String,
    currency: String,
    #[serde(default = "default_payment_method_kind")]
    kind: String,
    #[serde(default)]
    domain: String,
    #[serde(default)]
    icon_url: String,
    color: String,
    initials: String,
    #[serde(default)]
    popular: bool,
    bank_fee_percent: Option<f64>,
    p2p_query: String,
    currency_group: Option<String>,
}

fn default_payment_method_role() -> String {
    "both".into()
}

fn default_payment_method_kind() -> String {
    "bank".into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Operation {
    Buy,
    Sell,
}

impl Operation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Buy => "buy",
            Self::Sell => "sell",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProviderDefinition {
    pub slug: String,
    pub exchange_methods: Vec<ProviderExchangeMethod>,
    pub operation: Operation,
    pub source_url: String,
    pub name: String,
    pub currencies: Vec<String>,
    pub currency_exceptions: Vec<String>,
    pub banks: Vec<String>,
    pub adapter: Option<ProviderAdapters>,
    pub workflow: Option<WorkflowConfig>,
    pub fee_model: Option<ProviderFeeModel>,
    pub guidance: Option<ProviderGuidance>,
    pub source_file: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PaymentMethodDefinition {
    pub id: String,
    pub name: String,
    pub role: String,
    pub country: String,
    pub currency: String,
    pub kind: String,
    pub domain: String,
    pub icon_url: String,
    pub color: String,
    pub initials: String,
    pub popular: bool,
    pub bank_fee_percent: Option<f64>,
    pub p2p_query: String,
    pub currency_group: Option<String>,
    pub source_file: String,
}

struct ParsedProviderFile {
    providers: Vec<ProviderDefinition>,
    payment_methods: Vec<PaymentMethodDefinition>,
    test: Option<TestBlock>,
}

#[derive(Debug)]
pub struct ProviderFileError(String);

impl fmt::Display for ProviderFileError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for ProviderFileError {}

pub fn parse(
    contents: &str,
    slug: &str,
    source_file: &str,
) -> Result<Vec<ProviderDefinition>, ProviderFileError> {
    Ok(parse_document_with_path(contents, slug, source_file, None)?.providers)
}

fn parse_document_with_path(
    contents: &str,
    slug: &str,
    source_file: &str,
    providerfile_path: Option<&Path>,
) -> Result<ParsedProviderFile, ProviderFileError> {
    let normalized = normalize_path_source(contents)
        .map_err(|error| ProviderFileError(format!("{source_file}: {error}")))?;
    let mut raw: RawProviderFile = toml::from_str(&normalized)
        .map_err(|error| ProviderFileError(format!("{source_file}: {error}")))?;
    let currency_exceptions = normalized_values(raw.currency_exceptions, true);
    if currency_exceptions.iter().any(|currency| {
        currency == "ALL"
            || !(2..=12).contains(&currency.len())
            || !currency.bytes().all(|byte| byte.is_ascii_alphanumeric())
    }) {
        return Err(ProviderFileError(format!(
            "{source_file}: currency_exceptions must contain fiat codes, not ALL"
        )));
    }
    if let Some(p2p) = raw
        .adapter
        .as_mut()
        .and_then(|adapter| adapter.p2p.as_mut())
    {
        if !p2p.excluded_fiats.is_empty() {
            return Err(ProviderFileError(format!(
                "{source_file}: use top-level currency_exceptions instead of adapter.p2p.excluded_fiats"
            )));
        }
        p2p.excluded_fiats = currency_exceptions.clone();
    }
    if raw.buy.is_none() && raw.sell.is_none() && raw.payment_methods.is_empty() {
        return Err(ProviderFileError(format!(
            "{source_file}: at least one [buy], [sell], or [[payment_methods]] section is required"
        )));
    }
    if (raw.buy.is_some() || raw.sell.is_some()) && raw.exchange_methods.is_empty() {
        return Err(ProviderFileError(format!(
            "{source_file}: exchange_methods must contain p2p, exchanger, or both"
        )));
    }
    if let Some(code) = &raw.code {
        if code.language != "rust" {
            return Err(ProviderFileError(format!(
                "{source_file}: [code].language must be \"rust\""
            )));
        }
        code.source
            .validate()
            .map_err(|error| ProviderFileError(format!("{source_file}: {error}")))?;
        if let Some(path) = providerfile_path {
            code.source
                .load(path)
                .map_err(|error| ProviderFileError(format!("{source_file}: {error}")))?;
        }
    }
    if let Some(test) = &raw.test {
        test.validate()
            .map_err(|error| ProviderFileError(format!("{source_file}: {error}")))?;
        if let (Some(source), Some(path)) = (&test.source, providerfile_path) {
            source
                .load(path)
                .map_err(|error| ProviderFileError(format!("{source_file}: {error}")))?;
        }
    }
    if let Some(code) = &raw.review_code {
        if code.language != "rust" {
            return Err(ProviderFileError(format!(
                "{source_file}: [review_code].language must be \"rust\""
            )));
        }
        code.source
            .validate()
            .map_err(|error| ProviderFileError(format!("{source_file}: {error}")))?;
        if let Some(path) = providerfile_path {
            code.source
                .load(path)
                .map_err(|error| ProviderFileError(format!("{source_file}: {error}")))?;
        }
        for host in code.profile_host.iter().chain(code.profile_hosts.iter()) {
            if host.is_empty()
                || host.len() > 253
                || !host
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'))
            {
                return Err(ProviderFileError(format!(
                    "{source_file}: [review_code] profile hosts must be DNS hosts"
                )));
            }
        }
    }
    if raw
        .guidance
        .as_ref()
        .is_some_and(|guidance| !guidance.review_sources.is_empty())
        && raw.review_code.is_none()
    {
        return Err(ProviderFileError(format!(
            "{source_file}: configured review sources require [review_code]"
        )));
    }

    if let Some(adapter) = &raw.adapter {
        adapter
            .validate(raw.buy.is_some(), raw.sell.is_some(), source_file)
            .map_err(ProviderFileError)?;
        if let Some(p2p) = &adapter.p2p {
            let method = match p2p.market {
                P2pAdapterMarket::P2p => ProviderExchangeMethod::P2p,
                P2pAdapterMarket::DirectExchange => ProviderExchangeMethod::Exchanger,
            };
            require_exchange_method(&raw.exchange_methods, method, source_file, "adapter.p2p")?;
        }
        if adapter.market.is_some() || adapter.bestchange.is_some() || adapter.papa_change.is_some()
        {
            require_exchange_method(
                &raw.exchange_methods,
                ProviderExchangeMethod::Exchanger,
                source_file,
                "exchange adapter",
            )?;
        }
    }
    if let Some(workflow) = &raw.workflow {
        workflow
            .validate(raw.buy.is_some(), raw.sell.is_some(), source_file)
            .map_err(ProviderFileError)?;
        require_exchange_method(
            &raw.exchange_methods,
            ProviderExchangeMethod::Exchanger,
            source_file,
            "workflow",
        )?;
    }
    if raw.workflow.is_some()
        && raw
            .adapter
            .as_ref()
            .is_some_and(|adapter| adapter.p2p.is_some())
    {
        return Err(ProviderFileError(format!(
            "{source_file}: configure either [adapter.p2p] or [workflow], not both"
        )));
    }

    let payment_methods = raw
        .payment_methods
        .into_iter()
        .map(|method| normalize_payment_method(method, source_file))
        .collect::<Result<Vec<_>, _>>()?;
    let adapter = raw.adapter;
    let workflow = raw.workflow;
    let fee_model = raw.fees.map(normalize_fee_model).transpose()?;
    let guidance = raw.guidance.map(normalize_guidance).transpose()?;
    let exchange_methods = raw
        .exchange_methods
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let providers = [(Operation::Buy, raw.buy), (Operation::Sell, raw.sell)]
        .into_iter()
        .filter_map(|(operation, provider)| provider.map(|provider| (operation, provider)))
        .map(|(operation, provider)| {
            normalize(
                provider,
                slug,
                exchange_methods.clone(),
                operation,
                source_file,
                &currency_exceptions,
                adapter.clone(),
                workflow.clone(),
                fee_model.clone(),
                guidance.clone(),
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ParsedProviderFile {
        providers,
        payment_methods,
        test: raw.test,
    })
}

fn require_exchange_method(
    methods: &[ProviderExchangeMethod],
    required: ProviderExchangeMethod,
    source_file: &str,
    component: &str,
) -> Result<(), ProviderFileError> {
    if methods.contains(&required) {
        Ok(())
    } else {
        Err(ProviderFileError(format!(
            "{source_file}: {component} requires exchange_methods to include {}",
            required.as_str()
        )))
    }
}

pub fn compile_dir(root: &Path) -> Result<String, ProviderFileError> {
    let mut files = Vec::new();
    collect_providerfiles(root, &mut files)?;
    files.sort();

    let mut definitions = Vec::new();
    let mut payment_methods = Vec::new();
    let mut identities = HashSet::new();
    let mut payment_method_ids = HashSet::new();
    let mut tests = Vec::new();
    for path in files {
        let relative = path.strip_prefix(root).unwrap_or(&path);
        let slug = slug_for(relative)?;
        let source_file = relative.to_string_lossy().replace('\\', "/");
        let contents = fs::read_to_string(&path).map_err(|error| {
            ProviderFileError(format!("cannot read {}: {error}", path.display()))
        })?;
        let parsed = parse_document_with_path(&contents, &slug, &source_file, Some(&path))?;
        if let Some(test) = parsed.test {
            tests.push((path, source_file, test));
        }
        for definition in parsed.providers {
            let identity = (definition.slug.clone(), definition.operation);
            if !identities.insert(identity) {
                return Err(ProviderFileError(format!(
                    "duplicate provider section: {}/{}",
                    definition.slug,
                    definition.operation.as_str()
                )));
            }
            definitions.push(definition);
        }
        for method in parsed.payment_methods {
            if !payment_method_ids.insert(method.id.clone()) {
                return Err(ProviderFileError(format!(
                    "duplicate payment method id: {}",
                    method.id
                )));
            }
            payment_methods.push(method);
        }
    }
    for (path, source_file, test) in tests {
        test.run(&path)
            .map_err(|error| ProviderFileError(format!("{source_file}: {error}")))?;
        eprintln!("{source_file}: [test] passed");
    }
    Ok(render_sql_with_payment_methods(
        &definitions,
        &payment_methods,
    ))
}

pub fn render_sql(definitions: &[ProviderDefinition]) -> String {
    render_sql_with_payment_methods(definitions, &[])
}

fn render_sql_with_payment_methods(
    definitions: &[ProviderDefinition],
    payment_methods: &[PaymentMethodDefinition],
) -> String {
    let mut sql = String::from(
        "-- Generated from providers/**/Providerfile. Do not edit by hand.\n\
         -- Regenerate with: cargo run --bin providerfile\n\
         -- The application embeds this migration; Providerfiles are not read at runtime.\n",
    );
    if definitions.is_empty() {
        sql.push_str("DELETE FROM providers WHERE source_file LIKE '%/Providerfile';\n");
    } else {
        let identities = definitions
            .iter()
            .map(|definition| {
                format!(
                    "({}, {})",
                    sql_string(&definition.slug),
                    sql_string(definition.operation.as_str())
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        sql.push_str(&format!(
            "DELETE FROM providers\n\
             WHERE source_file LIKE '%/Providerfile'\n\
               AND (slug, operation) NOT IN ({identities});\n\n"
        ));
    }
    for definition in definitions {
        let currencies = sql_array(&definition.currencies);
        let banks = sql_array(&definition.banks);
        let currency_exceptions = sql_array(&definition.currency_exceptions);
        let exchange_methods = sql_array(
            &definition
                .exchange_methods
                .iter()
                .map(|method| method.as_str().to_string())
                .collect::<Vec<_>>(),
        );
        let adapter = definition
            .adapter
            .as_ref()
            .map(|adapter| serde_json::to_string(adapter).expect("adapter config is serializable"))
            .unwrap_or_else(|| "{}".into());
        let workflow = definition
            .workflow
            .as_ref()
            .map(|workflow| serde_json::to_string(workflow).expect("workflow is serializable"))
            .unwrap_or_else(|| "{}".into());
        let fee_model = definition
            .fee_model
            .as_ref()
            .map(|fee_model| serde_json::to_string(fee_model).expect("fee model is serializable"))
            .unwrap_or_else(|| "{}".into());
        let guidance = definition
            .guidance
            .as_ref()
            .map(|guidance| {
                serde_json::to_string(guidance).expect("provider guidance is serializable")
            })
            .unwrap_or_else(|| "{}".into());
        sql.push_str(&format!(
            "INSERT INTO providers (slug, operation, source_url, name, currencies, currency_exceptions, banks, exchange_methods, adapter, workflow, fee_model, guidance, source_file)\n\
             VALUES ({}, {}, {}, {}, {currencies}, {currency_exceptions}, {banks}, {exchange_methods}, {}::JSONB, {}::JSONB, {}::JSONB, {}::JSONB, {})\n\
             ON CONFLICT (slug, operation) DO UPDATE SET\n\
                 source_url = EXCLUDED.source_url,\n\
                 name = EXCLUDED.name,\n\
                 currencies = EXCLUDED.currencies,\n\
                 currency_exceptions = EXCLUDED.currency_exceptions,\n\
                 banks = EXCLUDED.banks,\n\
                 exchange_methods = EXCLUDED.exchange_methods,\n\
                 adapter = EXCLUDED.adapter,\n\
                 workflow = EXCLUDED.workflow,\n\
                 fee_model = EXCLUDED.fee_model,\n\
                 guidance = EXCLUDED.guidance,\n\
                 source_file = EXCLUDED.source_file,\n\
                 updated_at = now();\n\n",
            sql_string(&definition.slug),
            sql_string(definition.operation.as_str()),
            sql_string(&definition.source_url),
            sql_string(&definition.name),
            sql_string(&adapter),
            sql_string(&workflow),
            sql_string(&fee_model),
            sql_string(&guidance),
            sql_string(&definition.source_file),
        ));
    }
    if !payment_methods.is_empty() {
        sql.push('\n');
    }
    if payment_methods.is_empty() {
        sql.push_str(
            "DELETE FROM banks WHERE picker_visible AND source_file LIKE '%/Providerfile';\n",
        );
    } else {
        let ids = payment_methods
            .iter()
            .map(|method| sql_string(&method.id))
            .collect::<Vec<_>>()
            .join(", ");
        sql.push_str(&format!(
            "DELETE FROM banks\n WHERE picker_visible\n   AND source_file LIKE '%/Providerfile'\n   AND method_id NOT IN ({ids});\n\n"
        ));
    }
    for method in payment_methods {
        let bank_fee_percent = method
            .bank_fee_percent
            .map(|value| value.to_string())
            .unwrap_or_else(|| "NULL".into());
        let currency_group = method
            .currency_group
            .as_deref()
            .map(sql_string)
            .unwrap_or_else(|| "NULL".into());
        sql.push_str(&format!(
            "INSERT INTO banks (name, method_id, display_name, role, country, currency, domain, icon_url, schemes, status, kind, color, initials, popular, bank_fee_percent, p2p_query, currency_group, picker_visible, source_file)\n\
             VALUES ({}, {}, {}, {}, {}, {}, {}, {}, '', 'enabled', {}, {}, {}, {}, {bank_fee_percent}, {}, {currency_group}, TRUE, {})\n\
             ON CONFLICT (name) DO UPDATE SET\n\
                 method_id = EXCLUDED.method_id,\n\
                 display_name = EXCLUDED.display_name,\n\
                 role = EXCLUDED.role,\n\
                 country = EXCLUDED.country,\n\
                 currency = EXCLUDED.currency,\n\
                 domain = EXCLUDED.domain,\n\
                 icon_url = EXCLUDED.icon_url,\n\
                 status = EXCLUDED.status,\n\
                 kind = EXCLUDED.kind,\n\
                 color = EXCLUDED.color,\n\
                 initials = EXCLUDED.initials,\n\
                 popular = EXCLUDED.popular,\n\
                 bank_fee_percent = EXCLUDED.bank_fee_percent,\n\
                 p2p_query = EXCLUDED.p2p_query,\n\
                 currency_group = EXCLUDED.currency_group,\n\
                 picker_visible = TRUE,\n\
                 source_file = EXCLUDED.source_file,\n\
                 updated_at = now();\n\n",
            sql_string(&method.id),
            sql_string(&method.id),
            sql_string(&method.name),
            sql_string(&method.role),
            sql_string(&method.country),
            sql_string(&method.currency),
            sql_string(&method.domain),
            sql_string(&method.icon_url),
            sql_string(&method.kind),
            sql_string(&method.color),
            sql_string(&method.initials),
            method.popular,
            sql_string(&method.p2p_query),
            sql_string(&method.source_file),
        ));
    }
    while sql.ends_with('\n') {
        sql.pop();
    }
    sql
}

fn normalize(
    raw: RawProvider,
    slug: &str,
    exchange_methods: Vec<ProviderExchangeMethod>,
    operation: Operation,
    source_file: &str,
    currency_exceptions: &[String],
    adapter: Option<ProviderAdapters>,
    workflow: Option<WorkflowConfig>,
    fee_model: Option<ProviderFeeModel>,
    guidance: Option<ProviderGuidance>,
) -> Result<ProviderDefinition, ProviderFileError> {
    let source_url = raw.source_url.trim().to_string();
    if !source_url.starts_with("https://") && !source_url.starts_with("http://") {
        return Err(ProviderFileError(format!(
            "{source_file}: {}/source_url must use http or https",
            operation.as_str()
        )));
    }
    let name = raw.name.trim().to_string();
    if name.is_empty() {
        return Err(ProviderFileError(format!(
            "{source_file}: {}/name must not be empty",
            operation.as_str()
        )));
    }
    let currencies = normalized_values(raw.currencies, true);
    if currencies.is_empty() {
        return Err(ProviderFileError(format!(
            "{source_file}: {}/currency must contain at least one value",
            operation.as_str()
        )));
    }
    if currencies.iter().any(|currency| {
        !(2..=12).contains(&currency.len())
            || !currency.bytes().all(|byte| byte.is_ascii_alphanumeric())
    }) {
        return Err(ProviderFileError(format!(
            "{source_file}: {}/currency values must be 2-12 ASCII letters or digits",
            operation.as_str()
        )));
    }
    if currencies.contains(&"ALL".to_string()) && currencies.len() != 1 {
        return Err(ProviderFileError(format!(
            "{source_file}: {}/currency = [\"all\"] cannot be combined with specific currencies",
            operation.as_str()
        )));
    }
    if !currency_exceptions.is_empty() && currencies != ["ALL"] {
        return Err(ProviderFileError(format!(
            "{source_file}: currency_exceptions requires {}/currency = [\"all\"]",
            operation.as_str()
        )));
    }

    Ok(ProviderDefinition {
        slug: slug.to_string(),
        exchange_methods,
        operation,
        source_url,
        name,
        currencies,
        currency_exceptions: currency_exceptions.to_vec(),
        banks: normalized_values(raw.banks, false),
        adapter,
        workflow,
        fee_model,
        guidance,
        source_file: source_file.to_string(),
    })
}

fn normalize_fee_model(fee_model: ProviderFeeModel) -> Result<ProviderFeeModel, ProviderFileError> {
    let kind = fee_model.kind.trim().to_ascii_lowercase();
    if kind.is_empty() {
        return Err(ProviderFileError("fees/kind must not be empty".into()));
    }
    let description = fee_model.description.trim().to_string();
    if description.is_empty() {
        return Err(ProviderFileError(
            "fees/description must not be empty".into(),
        ));
    }
    let docs_url = fee_model.docs_url.trim().to_string();
    if !docs_url.starts_with("https://") && !docs_url.starts_with("http://") {
        return Err(ProviderFileError(
            "fees/docs_url must use http or https".into(),
        ));
    }
    Ok(ProviderFeeModel {
        kind,
        description,
        docs_url,
    })
}

fn normalize_guidance(
    mut guidance: ProviderGuidance,
) -> Result<ProviderGuidance, ProviderFileError> {
    guidance.description = guidance.description.trim().to_string();
    if guidance.description.is_empty() {
        return Err(ProviderFileError(
            "guidance/description must not be empty".into(),
        ));
    }
    guidance.steps = guidance
        .steps
        .into_iter()
        .map(|step| step.trim().to_string())
        .filter(|step| !step.is_empty())
        .collect();
    guidance.buy_steps = guidance
        .buy_steps
        .into_iter()
        .map(|step| step.trim().to_string())
        .filter(|step| !step.is_empty())
        .collect();
    guidance.sell_steps = guidance
        .sell_steps
        .into_iter()
        .map(|step| step.trim().to_string())
        .filter(|step| !step.is_empty())
        .collect();
    for (index, link) in guidance.links.iter_mut().enumerate() {
        link.label = link.label.trim().to_string();
        link.url = link.url.trim().to_string();
        if link.label.is_empty() {
            return Err(ProviderFileError(format!(
                "guidance/links/{index}/label must not be empty"
            )));
        }
        if !link.url.starts_with("https://") && !link.url.starts_with("http://") {
            return Err(ProviderFileError(format!(
                "guidance/links/{index}/url must use http or https"
            )));
        }
    }
    if guidance.review_sources.len() > 2 {
        return Err(ProviderFileError(
            "guidance/review_sources supports at most two sources per provider".into(),
        ));
    }
    for (index, source) in guidance.review_sources.iter_mut().enumerate() {
        source.kind = source.kind.trim().to_ascii_lowercase();
        source.url = source.url.trim().to_string();
        if source.kind.is_empty()
            || source.kind.len() > 32
            || !source
                .kind
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        {
            return Err(ProviderFileError(format!(
                "guidance/review_sources/{index}/kind must be a lowercase source identifier"
            )));
        }
        let url = reqwest::Url::parse(&source.url).map_err(|_| {
            ProviderFileError(format!(
                "guidance/review_sources/{index}/url must use https"
            ))
        })?;
        if url.scheme() != "https" || url.host_str().is_none() {
            return Err(ProviderFileError(format!(
                "guidance/review_sources/{index}/url must be a valid review URL"
            )));
        }
    }
    Ok(guidance)
}

fn normalize_payment_method(
    raw: RawPaymentMethod,
    source_file: &str,
) -> Result<PaymentMethodDefinition, ProviderFileError> {
    let id = raw.id.trim().to_ascii_lowercase();
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return Err(ProviderFileError(format!(
            "{source_file}: payment method id must contain 1-64 lowercase ASCII letters, digits, or dashes"
        )));
    }
    let name = raw.name.trim().to_string();
    if name.is_empty() {
        return Err(ProviderFileError(format!(
            "{source_file}: payment method `{id}` name must not be empty"
        )));
    }
    let role = raw.role.trim().to_ascii_lowercase();
    if !matches!(role.as_str(), "sender" | "recipient" | "both") {
        return Err(ProviderFileError(format!(
            "{source_file}: payment method `{id}` role must be sender, recipient, or both"
        )));
    }
    let kind = raw.kind.trim().to_ascii_lowercase();
    if !matches!(kind.as_str(), "bank" | "cash" | "currency" | "wallet") {
        return Err(ProviderFileError(format!(
            "{source_file}: payment method `{id}` kind must be bank, cash, currency, or wallet"
        )));
    }
    let country = raw.country.trim().to_ascii_uppercase();
    if (country.len() != 2 && country != "GLOBAL")
        || !country.bytes().all(|byte| byte.is_ascii_uppercase())
    {
        return Err(ProviderFileError(format!(
            "{source_file}: payment method `{id}` country must be a two-letter code or GLOBAL"
        )));
    }
    let currency = raw.currency.trim().to_ascii_uppercase();
    if !(2..=12).contains(&currency.len())
        || !currency.bytes().all(|byte| byte.is_ascii_alphanumeric())
    {
        return Err(ProviderFileError(format!(
            "{source_file}: payment method `{id}` currency must be a 2-12 character alphanumeric code"
        )));
    }
    let domain = raw.domain.trim().to_ascii_lowercase();
    if domain.contains("//") || domain.contains('/') || domain.chars().any(char::is_whitespace) {
        return Err(ProviderFileError(format!(
            "{source_file}: payment method `{id}` domain must be a bare host name"
        )));
    }
    let icon_url = raw.icon_url.trim().to_string();
    if !icon_url.is_empty() && !icon_url.starts_with('/') && !icon_url.starts_with("data:") {
        return Err(ProviderFileError(format!(
            "{source_file}: payment method `{id}` icon_url must be a local path or data URL"
        )));
    }
    let color = raw.color.trim().to_ascii_lowercase();
    if color.len() != 7
        || !color.starts_with('#')
        || !color[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(ProviderFileError(format!(
            "{source_file}: payment method `{id}` color must be a six-digit hex color"
        )));
    }
    let initials = raw.initials.trim().to_string();
    if initials.is_empty() || initials.chars().count() > 12 {
        return Err(ProviderFileError(format!(
            "{source_file}: payment method `{id}` initials must contain 1-12 characters"
        )));
    }
    if raw
        .bank_fee_percent
        .is_some_and(|fee| !fee.is_finite() || fee < 0.0)
    {
        return Err(ProviderFileError(format!(
            "{source_file}: payment method `{id}` bank_fee_percent must be a non-negative finite number"
        )));
    }
    let p2p_query = raw.p2p_query.trim().to_string();
    if p2p_query.is_empty() {
        return Err(ProviderFileError(format!(
            "{source_file}: payment method `{id}` p2p_query must not be empty"
        )));
    }
    let currency_group = raw
        .currency_group
        .map(|group| group.trim().to_ascii_lowercase())
        .filter(|group| !group.is_empty());

    Ok(PaymentMethodDefinition {
        id,
        name,
        role,
        country,
        currency,
        kind,
        domain,
        icon_url,
        color,
        initials,
        popular: raw.popular,
        bank_fee_percent: raw.bank_fee_percent,
        p2p_query,
        currency_group,
        source_file: source_file.to_string(),
    })
}

fn normalized_values(values: Vec<String>, uppercase: bool) -> Vec<String> {
    values
        .into_iter()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .map(|value| {
            if uppercase {
                value.to_ascii_uppercase()
            } else {
                value
            }
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn collect_providerfiles(
    directory: &Path,
    files: &mut Vec<PathBuf>,
) -> Result<(), ProviderFileError> {
    let entries = fs::read_dir(directory).map_err(|error| {
        ProviderFileError(format!("cannot read {}: {error}", directory.display()))
    })?;
    for entry in entries {
        let entry = entry.map_err(|error| ProviderFileError(error.to_string()))?;
        let path = entry.path();
        if path.is_dir() {
            collect_providerfiles(&path, files)?;
        } else if path.file_name().is_some_and(|name| name == "Providerfile") {
            files.push(path);
        }
    }
    Ok(())
}

fn slug_for(relative: &Path) -> Result<String, ProviderFileError> {
    let parent = relative.parent().unwrap_or_else(|| Path::new(""));
    let slug = parent
        .components()
        .filter_map(|component| component.as_os_str().to_str())
        .collect::<Vec<_>>()
        .join("-")
        .to_ascii_lowercase();
    if slug.is_empty()
        || slug.len() > 64
        || !slug
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return Err(ProviderFileError(format!(
            "{}: parent directory must form a 1-64 character provider slug",
            relative.display()
        )));
    }
    Ok(slug)
}

fn sql_array(values: &[String]) -> String {
    if values.is_empty() {
        "ARRAY[]::TEXT[]".to_string()
    } else {
        format!(
            "ARRAY[{}]::TEXT[]",
            values
                .iter()
                .map(|value| sql_string(value))
                .collect::<Vec<_>>()
                .join(", ")
        )
    }
}

fn sql_string(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = r#"
exchange_methods = ["p2p", "exchanger"]

[sell]
source_url = "https://exchange.example"
name = "Example Sell"
currency = ["usd", "rub", "eur", "amd"]
banks = [""]

[buy]
source_url = "https://exchange.example"
banks = [""]
currency = ["usd", "rub", "eur", "amd"]
name = "Example Buy"
"#;

    const HTTP_JSON_EXAMPLE: &str = r#"
exchange_methods = ["p2p"]

[adapter.p2p]
kind = "http_json"
endpoint = "https://api.provider.example/v1/quote"
method = "POST"
headers = { Origin = "https://provider.example" }
asset_codes = { USDT = "USDT_TRC" }
fiat_probe_amount = 1000
asset_probe_amount = 100
default_min_fiat = 1
default_max_fiat = 1000000000
default_available_asset = 1000000000

[adapter.p2p.buy]
amount_mode = "fiat_probe"
request_json = '''{"from":"{{fiat}}","to":"{{asset}}","amount":"{{amount}}"}'''

[adapter.p2p.sell]
amount_mode = "asset_probe"
request_json = '''{"from":"{{asset}}","to":"{{fiat}}","amount":"{{amount}}"}'''

[adapter.p2p.offer]
ad_id_pointer = "/id"
fiat_amount_pointer = "/output/amount"
asset_amount_pointer = "/input/amount"

[sell]
source_url = "https://provider.example"
name = "Example Sell"
currency = ["rub"]

[buy]
source_url = "https://provider.example"
name = "Example Buy"
currency = ["rub"]
"#;

    const FEE_METADATA_EXAMPLE: &str = r#"
exchange_methods = ["exchanger"]

[sell]
source_url = "https://provider.example"
name = "Example Sell"
currency = ["eth"]

[fees]
kind = "quote_dependent"
description = "The fee is returned by the quote."
docs_url = "https://provider.example/docs/fees"
"#;

    const CODE_EXAMPLE: &str = r#"
exchange_methods = ["exchanger"]

[code]
language = "rust"
source = '''
pub struct ExampleRouteProvider;
'''

[sell]
source_url = "https://provider.example"
name = "Example Sell"
currency = ["eth"]
"#;

    const PAYMENT_METHOD_EXAMPLE: &str = r##"
payment_methods = [
  { id = "by-example-bank", name = "Example Bank", country = "by", currency = "byn", color = "#ffc700", initials = "EB", popular = true, p2p_query = "Example Bank", domain = "bank.example", bank_fee_percent = 0.5 }
]
"##;

    #[test]
    fn parses_and_normalizes_the_documented_shape() {
        let definitions = parse(EXAMPLE, "example", "example/Providerfile").unwrap();

        assert_eq!(definitions.len(), 2);
        assert_eq!(
            definitions[0].exchange_methods,
            [
                ProviderExchangeMethod::P2p,
                ProviderExchangeMethod::Exchanger
            ]
        );
        assert_eq!(definitions[0].operation, Operation::Buy);
        assert_eq!(definitions[0].currencies, ["AMD", "EUR", "RUB", "USD"]);
        assert!(definitions[0].banks.is_empty());
        assert_eq!(definitions[1].operation, Operation::Sell);
    }

    #[test]
    fn accepts_all_currencies_only_as_a_standalone_wildcard() {
        let source = r#"
exchange_methods = ["p2p"]
[buy]
source_url = "https://example.com/p2p"
name = "Any fiat"
currency = ["all"]
"#;
        let definitions = parse(source, "example", "example/Providerfile").unwrap();
        assert_eq!(definitions[0].currencies, ["ALL"]);
        let invalid = source.replace("[\"all\"]", "[\"all\", \"AMD\"]");
        assert!(parse(&invalid, "example", "example/Providerfile").is_err());
    }

    #[test]
    fn currency_exceptions_apply_to_catalog_and_p2p_adapter() {
        let source = r#"
exchange_methods = ["p2p"]
currency_exceptions = ["rub", " RUB "]
[buy]
source_url = "https://example.com/p2p"
name = "Example Buy"
currency = ["all"]
[adapter.p2p]
kind = "http_json"
endpoint = "https://example.com/api"
method = "GET"
default_min_fiat = 1
default_max_fiat = 10000
default_available_asset = 10000
[adapter.p2p.buy]
query = { fiat = "{{fiat}}" }
items_pointer = "/data"
[adapter.p2p.offer]
price_pointer = "/price"
"#;
        let definitions = parse(source, "example", "example/Providerfile").unwrap();
        assert_eq!(definitions[0].currency_exceptions, ["RUB"]);
        assert_eq!(
            definitions[0]
                .adapter
                .as_ref()
                .unwrap()
                .p2p
                .as_ref()
                .unwrap()
                .excluded_fiats,
            ["RUB"]
        );
        assert!(parse(
            &source.replace("[\"all\"]", "[\"KZT\"]"),
            "example",
            "example/Providerfile"
        )
        .is_err());
    }

    #[test]
    fn checked_in_p2p_currency_rules_match_observed_market_support() {
        for (slug, source, exclusions) in [
            (
                "binance",
                include_str!("providers/binance/Providerfile"),
                &["RUB"][..],
            ),
            (
                "bybit",
                include_str!("providers/bybit/Providerfile"),
                &[][..],
            ),
            ("okx", include_str!("providers/okx/Providerfile"), &[][..]),
            (
                "bitget",
                include_str!("providers/bitget/Providerfile"),
                &[][..],
            ),
            ("mexc", include_str!("providers/mexc/Providerfile"), &[][..]),
        ] {
            let definitions = parse(source, slug, "Providerfile").unwrap();
            assert_eq!(definitions.len(), 2, "{slug}");
            for definition in definitions {
                assert_eq!(definition.currencies, ["ALL"], "{slug}");
                assert_eq!(definition.currency_exceptions, exclusions, "{slug}");
                let adapter = definition.adapter.unwrap().p2p.unwrap();
                assert!(adapter.supported_fiats.is_empty(), "{slug}");
                assert_eq!(adapter.excluded_fiats, exclusions, "{slug}");
            }
        }
        let htx = include_str!("providers/htx/Providerfile");
        for (slug, source) in [
            ("rapira", include_str!("providers/rapira/Providerfile")),
            ("htx", htx),
        ] {
            let definitions = parse(source, slug, "Providerfile").unwrap();
            assert_eq!(definitions.len(), 2, "{slug}");
            for definition in definitions {
                assert_eq!(definition.currencies, ["RUB"], "{slug}");
                let adapter = definition.adapter.unwrap().p2p.unwrap();
                assert_eq!(adapter.supported_fiats, ["RUB"], "{slug}");
            }
        }
    }

    #[test]
    fn p2p_venues_have_services_for_route_links_and_reputation() {
        let services = include_str!("../shared/migrations/schema.sql")
            .split_once("INSERT INTO services (slug, display_name)")
            .unwrap()
            .1
            .split_once("ON CONFLICT")
            .unwrap()
            .0;
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("providers");
        let mut files = Vec::new();
        collect_providerfiles(&root, &mut files).unwrap();
        for path in files {
            let slug = slug_for(path.strip_prefix(&root).unwrap()).unwrap();
            let source = fs::read_to_string(&path).unwrap();
            let parsed =
                parse_document_with_path(&source, &slug, "Providerfile", Some(&path)).unwrap();
            if parsed.providers.iter().any(|provider| {
                provider
                    .exchange_methods
                    .contains(&ProviderExchangeMethod::P2p)
            }) {
                assert!(
                    services.contains(&format!("('{slug}',")),
                    "missing service for {slug}"
                );
            }
        }
    }

    #[test]
    fn rejects_unknown_p2p_item_conditions() {
        let invalid = include_str!("providers/htx/Providerfile").replace("equals", "equalz");
        assert!(parse(&invalid, "htx", "Providerfile").is_err());
    }

    #[test]
    fn per_symbol_market_requests_require_bounded_codes_and_a_placeholder() {
        let whitebird = include_str!("providers/whitebird/Providerfile");
        assert!(parse(whitebird, "whitebird", "whitebird/Providerfile").is_ok());
        for invalid in [
            whitebird.replace("symbol = \"{{asset}}\"", "symbol = \"BTCUSDT\""),
            whitebird.replace("\"BTCUSDT\", \"ETHUSDT\"", "\"\", \"ETHUSDT\""),
            whitebird.replace("\"BTCUSDT\", \"ETHUSDT\"", "\"BTC USDT\", \"ETHUSDT\""),
        ] {
            assert!(parse(&invalid, "whitebird", "whitebird/Providerfile").is_err());
        }
    }

    #[test]
    fn rejects_unknown_fields_instead_of_ignoring_typos() {
        let invalid = EXAMPLE.replace("source_url", "sorce_url");
        assert!(parse(&invalid, "example", "Providerfile").is_err());
    }

    #[test]
    fn accepts_a_declarative_http_json_adapter() {
        assert!(parse(HTTP_JSON_EXAMPLE, "example", "example/Providerfile").is_ok());
    }

    #[test]
    fn accepts_a_catalog_only_payment_method_providerfile() {
        let parsed = parse_document_with_path(
            PAYMENT_METHOD_EXAMPLE,
            "payment-methods",
            "payment-methods/Providerfile",
            None,
        )
        .unwrap();

        assert!(parsed.providers.is_empty());
        assert_eq!(parsed.payment_methods.len(), 1);
        assert_eq!(parsed.payment_methods[0].country, "BY");
        assert_eq!(parsed.payment_methods[0].currency, "BYN");

        let sql = render_sql_with_payment_methods(&[], &parsed.payment_methods);
        assert!(sql.contains("'by-example-bank'"));
        assert!(sql.contains("'Example Bank'"));
        assert!(sql.contains("picker_visible"));
    }

    #[test]
    fn georgian_catalog_covers_all_banks_with_distinct_currency_groups_and_assets() {
        let parsed = parse_document_with_path(
            include_str!("providers/payment-methods/Providerfile"),
            "payment-methods",
            "payment-methods/Providerfile",
            None,
        )
        .unwrap();
        let methods = parsed.payment_methods;
        let banks = methods
            .iter()
            .filter(|m| m.country == "GE" && m.kind == "bank")
            .collect::<Vec<_>>();
        let groups = banks
            .iter()
            .map(|m| m.currency_group.as_deref().unwrap())
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(groups.len(), 18);
        assert!(groups.iter().all(|g| g.starts_with("ge-")));
        for group in groups {
            let currencies = banks
                .iter()
                .filter(|m| m.currency_group.as_deref() == Some(group))
                .map(|m| m.currency.as_str())
                .collect::<Vec<_>>();
            if matches!(group, "ge-neo" | "ge-vtb") {
                assert_eq!(currencies, ["GEL"]);
            } else {
                assert_eq!(currencies, ["GEL", "USD", "EUR"]);
            }
        }
        assert_eq!(
            methods
                .iter()
                .map(|m| &m.id)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            methods.len()
        );
        for id in ["currency-gel", "currency-eur", "ge-gel-cash", "ge-eur-cash"] {
            assert!(methods.iter().any(|m| m.id == id), "{id}");
        }
        for method in banks {
            assert!(method.bank_fee_percent.is_none());
            if !method.icon_url.is_empty() {
                assert!(Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../pay3flow-svelte-frontend/static")
                    .join(method.icon_url.trim_start_matches('/'))
                    .is_file());
            }
        }
    }

    #[test]
    fn accepts_backend_owned_currency_and_wallet_cards() {
        let document = r##"
payment_methods = [
  { id = "currency-usd", name = "US dollar", country = "GLOBAL", currency = "USD", kind = "currency", color = "#168451", initials = "$", p2p_query = "USD" },
  { id = "global-matic", name = "Polygon", country = "GLOBAL", currency = "MATIC", kind = "wallet", color = "#8247e5", initials = "MATIC", icon_url = "/icons/assets/matic.webp", p2p_query = "MATIC" }
]
"##;
        let parsed = parse_document_with_path(
            document,
            "payment-methods",
            "payment-methods/Providerfile",
            None,
        )
        .unwrap();

        assert_eq!(parsed.payment_methods[0].kind, "currency");
        assert_eq!(parsed.payment_methods[1].kind, "wallet");
        assert_eq!(
            parsed.payment_methods[1].icon_url,
            "/icons/assets/matic.webp"
        );
    }

    #[test]
    fn rejects_adapter_missing_its_exchange_method() {
        let invalid = HTTP_JSON_EXAMPLE.replace(
            "exchange_methods = [\"p2p\"]",
            "exchange_methods = [\"exchanger\"]",
        );

        let error = parse(&invalid, "example", "example/Providerfile")
            .unwrap_err()
            .to_string();
        assert!(error.contains("adapter.p2p requires exchange_methods to include p2p"));
    }

    #[test]
    fn accepts_compile_time_rust_code() {
        assert!(parse(CODE_EXAMPLE, "example", "example/Providerfile").is_ok());
    }

    #[test]
    fn accepts_compile_time_rust_code_from_a_path() {
        let external = CODE_EXAMPLE.replace(
            "source = '''\npub struct ExampleRouteProvider;\n'''",
            "source = path[\"adapter.rs\"]",
        );

        assert!(parse(&external, "example", "example/Providerfile").is_ok());
    }

    #[test]
    fn compile_dir_loads_external_rust_code() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "pay3flow-providerfile-{}-{unique}",
            std::process::id()
        ));
        let provider = root.join("external");
        fs::create_dir_all(&provider).unwrap();
        fs::write(
            provider.join("Providerfile"),
            CODE_EXAMPLE.replace(
                "source = '''\npub struct ExampleRouteProvider;\n'''",
                "source = path[\"adapter.rs\"]",
            ),
        )
        .unwrap();
        fs::write(
            provider.join("adapter.rs"),
            "pub struct ExternalRouteProvider;\n",
        )
        .unwrap();

        let result = compile_dir(&root);
        fs::remove_dir_all(&root).unwrap();

        assert!(result.is_ok());
    }

    #[test]
    fn rejects_unsupported_or_empty_code() {
        assert!(parse(
            &CODE_EXAMPLE.replace("language = \"rust\"", "language = \"javascript\""),
            "example",
            "example/Providerfile",
        )
        .is_err());
        assert!(parse(
            &CODE_EXAMPLE.replace("pub struct ExampleRouteProvider;", ""),
            "example",
            "example/Providerfile",
        )
        .is_err());
    }

    #[test]
    fn parses_and_renders_fee_metadata() {
        let definitions = parse(FEE_METADATA_EXAMPLE, "example", "example/Providerfile").unwrap();

        assert_eq!(
            definitions[0].fee_model.as_ref().unwrap().kind,
            "quote_dependent"
        );
        assert!(render_sql(&definitions).contains("fee_model"));
        assert!(render_sql(&definitions).contains("quote_dependent"));
    }

    #[test]
    fn escapes_values_in_generated_sql() {
        let definitions = parse(
            &EXAMPLE.replace("Example Buy", "Banker's Buy"),
            "example",
            "example/Providerfile",
        )
        .unwrap();

        assert!(render_sql(&definitions).contains("Banker''s Buy"));
    }

    #[test]
    fn generated_sql_removes_deleted_providerfiles() {
        let definitions = parse(EXAMPLE, "example", "example/Providerfile").unwrap();
        let sql = render_sql(&definitions);

        assert!(sql.contains("DELETE FROM providers"));
        assert!(sql.contains("(slug, operation) NOT IN (('example', 'buy'), ('example', 'sell'))"));
    }

    #[test]
    fn validates_every_checked_in_providerfile() {
        let providers = Path::new(env!("CARGO_MANIFEST_DIR")).join("providers");
        let sql = compile_dir(&providers).unwrap();

        assert!(sql.contains("'whitebird'"));
        assert!(sql.contains("'binance'"));
        assert!(sql.contains("'cow-swap'"));
        assert!(sql.contains("'near-intents'"));
        assert!(sql.contains("'id-pay'"));
        assert!(sql.contains("'skylabs'"));
        assert!(sql.contains("'papa-change'"));
        assert!(sql.contains("'by-belarusbank'"));
        assert!(sql.contains("'BYN'"));
        assert!(sql.contains("workflow"));
    }

    #[test]
    fn runs_optional_tests_before_rendering_sql() {
        let root = tempfile::tempdir().unwrap();
        let provider = root.path().join("example");
        fs::create_dir(&provider).unwrap();
        let providerfile = provider.join("Providerfile");
        fs::write(&providerfile, EXAMPLE).unwrap();
        let expected = compile_dir(root.path()).unwrap();
        let with_tests = format!("{EXAMPLE}\n[test]\nsource = path[\"tests.rs\"]\n");
        fs::write(&providerfile, &with_tests).unwrap();
        fs::write(
            provider.join("tests.rs"),
            "#[test] fn passes() { assert_eq!(6 * 7, 42); }",
        )
        .unwrap();
        assert_eq!(compile_dir(root.path()).unwrap(), expected);

        fs::write(
            provider.join("tests.rs"),
            "#[test] fn fails() { assert_eq!(1, 2); }",
        )
        .unwrap();
        let error = compile_dir(root.path()).unwrap_err().to_string();
        assert!(error.contains("example/Providerfile: [test]: Rust tests failed"));

        fs::remove_file(provider.join("tests.rs")).unwrap();
        assert!(compile_dir(root.path())
            .unwrap_err()
            .to_string()
            .contains("cannot read"));
    }

    #[test]
    fn accepts_declarative_tests_and_validates_custom_test_paths() {
        let http_test =
            format!("{EXAMPLE}\n[test]\nsource_url = 'https://provider.example/health'\n");
        assert!(parse(&http_test, "example", "example/Providerfile").is_ok());
        let invalid = format!("{EXAMPLE}\n[test]\nsource = path[\"../tests.rs\"]\n");
        assert!(parse(&invalid, "example", "example/Providerfile")
            .unwrap_err()
            .to_string()
            .contains("[test].source path must stay inside"));
    }
}
