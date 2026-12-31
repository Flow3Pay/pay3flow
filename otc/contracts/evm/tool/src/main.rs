//! Rust tooling for the OTC EVM contracts.
//!
//! The smart contracts stay Solidity because they target the EVM. Everything
//! around them (Foundry invocation, ABI export and the local-chain integration
//! harness) runs from this crate without Node or npm dependencies.

use anyhow::{anyhow, bail, Context, Result};
use k256::ecdsa::SigningKey;
use serde::Deserialize;
use serde_json::{json, Value};
use sha3::{Digest, Keccak256};
use std::{
    cell::Cell,
    env, fs,
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::Duration,
};

const USDT: &str = "0xdac17f958d2ee523a2206206994597c13d831ec7";
const ABI_ARTIFACTS: [(&str, &str); 3] = [
    ("OtcEscrowFactory.sol", "OtcEscrowFactory"),
    ("OtcEscrow.sol", "OtcEscrow"),
    ("Safe.sol", "Safe"),
];

fn main() {
    match run_cli() {
        Ok(code) if code == 0 => {}
        Ok(code) => std::process::exit(code),
        Err(error) => {
            eprintln!("otc-evm: {error:#}");
            std::process::exit(1);
        }
    }
}

fn run_cli() -> Result<i32> {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(command) = args.first().map(String::as_str) else {
        print_usage();
        bail!("missing command");
    };
    let rest = &args[1..];
    match command {
        "build" => {
            let mut forge_args = vec!["build".to_string()];
            forge_args.extend_from_slice(rest);
            run_tool("forge", &forge_args)
        }
        "test" => {
            let mut forge_args = vec![
                "test".to_string(),
                "--no-match-contract".to_string(),
                "UsdtForkTest".to_string(),
            ];
            forge_args.extend_from_slice(rest);
            run_tool("forge", &forge_args)
        }
        "test-fork" => {
            let rpc = env::var("ETHEREUM_FORK_RPC")
                .context("ETHEREUM_FORK_RPC must point to a read-only Ethereum mainnet RPC")?;
            if rpc.trim().is_empty() {
                bail!("ETHEREUM_FORK_RPC must point to a read-only Ethereum mainnet RPC");
            }
            let mut forge_args = vec![
                "test".to_string(),
                "--match-contract".to_string(),
                "UsdtForkTest".to_string(),
                "--fork-url".to_string(),
                rpc,
            ];
            forge_args.extend_from_slice(rest);
            run_tool("forge", &forge_args)
        }
        "export" => {
            export_abi()?;
            Ok(0)
        }
        "test-integration" => test_integration(),
        "forge" | "anvil" | "cast" => run_tool(command, rest),
        "-h" | "--help" | "help" => {
            print_usage();
            Ok(0)
        }
        other => {
            print_usage();
            bail!("unknown command `{other}`")
        }
    }
}

fn print_usage() {
    eprintln!(
        "Usage: cargo run -p pay3flow-otc-evm -- <command> [args...]\n\
         \n\
         Commands:\n\
         \x20 build              Compile the Solidity contracts with Foundry\n\
         \x20 test               Run the offline Solidity test suite\n\
         \x20 test-fork          Run UsdtForkTest against ETHEREUM_FORK_RPC\n\
         \x20 export             Write out/*.json ABIs into abi/\n\
         \x20 test-integration   Run local Anvil + Rust OTC roundtrip (needs OTC_TEST_DATABASE_URL)\n\
         \x20 forge|anvil|cast   Run the Foundry binary with the given arguments\n\
         \n\
         Foundry is resolved from FORGE_BIN/ANVIL_BIN/CAST_BIN, ~/.foundry/bin, then PATH."
    );
}

fn evm_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("tool crate lives inside otc/contracts/evm")
        .to_path_buf()
}

fn resolve_tool(tool: &str) -> PathBuf {
    let env_name = format!("{}_BIN", tool.to_ascii_uppercase());
    if let Some(path) = env::var_os(&env_name) {
        if !path.is_empty() {
            return PathBuf::from(path);
        }
    }
    let executable = if cfg!(windows) {
        format!("{tool}.exe")
    } else {
        tool.to_string()
    };
    for variable in ["HOME", "USERPROFILE"] {
        if let Some(home) = env::var_os(variable) {
            let candidate = PathBuf::from(home)
                .join(".foundry")
                .join("bin")
                .join(&executable);
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    PathBuf::from(tool)
}

fn run_tool(tool: &str, args: &[String]) -> Result<i32> {
    let binary = resolve_tool(tool);
    let status = Command::new(&binary)
        .args(args)
        .current_dir(evm_dir())
        .status()
        .with_context(|| {
            format!(
                "failed to run {} ({tool}); install Foundry without npm via foundryup or a release binary, or set {}_BIN",
                binary.display(),
                tool.to_ascii_uppercase()
            )
        })?;
    Ok(status.code().unwrap_or(1))
}

#[derive(Deserialize)]
struct Artifact {
    abi: Box<serde_json::value::RawValue>,
}

fn export_abi() -> Result<()> {
    let directory = evm_dir().join("abi");
    fs::create_dir_all(&directory)?;
    for (source, name) in ABI_ARTIFACTS {
        let path = evm_dir()
            .join("out")
            .join(source)
            .join(format!("{name}.json"));
        let raw = fs::read_to_string(&path)
            .with_context(|| format!("failed to read {}; run `build` first", path.display()))?;
        let artifact: Artifact = serde_json::from_str(&raw)
            .with_context(|| format!("invalid Forge artifact {}", path.display()))?;
        let output = pretty_json(artifact.abi.get());
        fs::write(directory.join(format!("{name}.json")), output)?;
    }
    Ok(())
}

fn pretty_json(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    let mut output = String::with_capacity(raw.len() * 2);
    let mut indent = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut index = 0usize;
    while index < chars.len() {
        let character = chars[index];
        if in_string {
            output.push(character);
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == '"' {
                in_string = false;
            }
            index += 1;
            continue;
        }
        match character {
            '"' => {
                in_string = true;
                output.push(character);
            }
            '{' | '[' => {
                output.push(character);
                let closing = if character == '{' { '}' } else { ']' };
                let mut next = index + 1;
                while next < chars.len() && chars[next].is_whitespace() {
                    next += 1;
                }
                if next < chars.len() && chars[next] == closing {
                    output.push(closing);
                    index = next;
                } else {
                    indent += 1;
                    push_newline(&mut output, indent);
                }
            }
            '}' | ']' => {
                indent = indent.saturating_sub(1);
                push_newline(&mut output, indent);
                output.push(character);
            }
            ',' => {
                output.push(',');
                push_newline(&mut output, indent);
            }
            ':' => output.push_str(": "),
            c if c.is_whitespace() => {}
            c => output.push(c),
        }
        index += 1;
    }
    output.push('\n');
    output
}

fn push_newline(output: &mut String, indent: usize) {
    output.push('\n');
    for _ in 0..indent {
        output.push_str("  ");
    }
}

fn hex_nibble(byte: u8) -> Result<u8> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => bail!("invalid hex digit"),
    }
}

fn hex_decode(value: &str) -> Result<Vec<u8>> {
    let value = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
        .unwrap_or(value);
    if value.len() % 2 != 0 {
        bail!("odd-length hex value");
    }
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        decoded.push((hex_nibble(pair[0])? << 4) | hex_nibble(pair[1])?);
    }
    Ok(decoded)
}

fn hex_encode(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        encoded.push(DIGITS[(byte >> 4) as usize] as char);
        encoded.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    encoded
}

fn keccak_hex(bytes: &[u8]) -> String {
    format!("0x{}", hex_encode(&Keccak256::digest(bytes)))
}

fn encode_address(address: &str) -> Result<String> {
    let bytes = hex_decode(address)?;
    if bytes.len() != 20 {
        bail!("expected a 20-byte address, got {address}");
    }
    let mut padded = [0u8; 32];
    padded[12..].copy_from_slice(&bytes);
    Ok(hex_encode(&padded))
}

fn normalize_address(address: &str) -> Result<String> {
    let bytes = hex_decode(address)?;
    if bytes.len() != 20 {
        bail!("expected a 20-byte address, got {address}");
    }
    Ok(format!("0x{}", hex_encode(&bytes)))
}

fn arbitrator_address() -> Result<String> {
    let mut key_bytes = [0u8; 32];
    key_bytes[31] = 0x21;
    let key = SigningKey::from_slice(&key_bytes)
        .map_err(|error| anyhow!("invalid local arbitrator key: {error}"))?;
    let public = key.verifying_key().to_encoded_point(false);
    let hash = Keccak256::digest(&public.as_bytes()[1..]);
    Ok(format!("0x{}", hex_encode(&hash[12..])))
}

#[derive(Deserialize)]
struct Bytecode {
    object: String,
}

#[derive(Deserialize)]
struct DeploymentArtifact {
    bytecode: Bytecode,
}

fn artifact_bytecode(source: &str, name: &str) -> Result<String> {
    let path = evm_dir()
        .join("out")
        .join(source)
        .join(format!("{name}.json"));
    let raw = fs::read_to_string(&path)
        .with_context(|| format!("failed to read {}; run `build` first", path.display()))?;
    let artifact: DeploymentArtifact = serde_json::from_str(&raw)
        .with_context(|| format!("invalid Forge artifact {}", path.display()))?;
    if !artifact.bytecode.object.starts_with("0x") || artifact.bytecode.object.len() <= 2 {
        bail!("artifact {} has no deployable bytecode", path.display());
    }
    Ok(artifact.bytecode.object)
}

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Rpc {
    client: reqwest::blocking::Client,
    url: String,
    next_id: Cell<u64>,
}

impl Rpc {
    fn new(url: String) -> Result<Self> {
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()?;
        Ok(Self {
            client,
            url,
            next_id: Cell::new(0),
        })
    }

    fn call(&self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id.get() + 1;
        self.next_id.set(id);
        let body = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let response: Value = self
            .client
            .post(&self.url)
            .json(&body)
            .send()
            .with_context(|| format!("{method} request failed"))?
            .json()
            .with_context(|| format!("{method} returned non-JSON response"))?;
        if let Some(error) = response.get("error") {
            if !error.is_null() {
                bail!("{method}: {error}");
            }
        }
        response
            .get("result")
            .cloned()
            .ok_or_else(|| anyhow!("{method}: response has no result"))
    }
}

fn wait_for_anvil(rpc: &Rpc) -> Result<()> {
    let mut last_error = None;
    for attempt in 0..100 {
        match rpc.call("eth_chainId", json!([])) {
            Ok(_) => return Ok(()),
            Err(error) => {
                last_error = Some(error);
                if attempt < 99 {
                    thread::sleep(Duration::from_millis(50));
                }
            }
        }
    }
    Err(last_error.unwrap_or_else(|| anyhow!("Local Anvil did not start")))
}

fn wait_for_receipt(rpc: &Rpc, hash: &str) -> Result<Value> {
    for attempt in 0..500 {
        let receipt = rpc.call("eth_getTransactionReceipt", json!([hash]))?;
        if !receipt.is_null() {
            return Ok(receipt);
        }
        if attempt < 499 {
            thread::sleep(Duration::from_millis(20));
        }
    }
    bail!("transaction {hash} was not mined")
}

fn deploy(rpc: &Rpc, deployer: &str, bytecode: &str, constructor_args: &str) -> Result<String> {
    let data = format!("{bytecode}{constructor_args}");
    let hash = rpc
        .call(
            "eth_sendTransaction",
            json!([{
                "from": deployer,
                "data": data,
                "gas": "0xb71b00",
                "value": "0x0"
            }]),
        )?
        .as_str()
        .ok_or_else(|| anyhow!("eth_sendTransaction returned no transaction hash"))?
        .to_string();
    let receipt = wait_for_receipt(rpc, &hash)?;
    if receipt.get("status").and_then(Value::as_str) != Some("0x1") {
        bail!("deployment transaction {hash} failed: {receipt}");
    }
    let address = receipt
        .get("contractAddress")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("deployment transaction {hash} returned no contract address"))?;
    normalize_address(address)
}

fn block_number(block: &Value) -> Result<u64> {
    let raw = block
        .get("number")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("RPC block has no number: {block}"))?;
    u64::from_str_radix(raw.trim_start_matches("0x"), 16)
        .map_err(|error| anyhow!("invalid block number {raw}: {error}"))
}

fn test_integration() -> Result<i32> {
    if env::var("OTC_TEST_DATABASE_URL")
        .map(|value| value.trim().is_empty())
        .unwrap_or(true)
    {
        bail!("OTC_TEST_DATABASE_URL must point to a disposable database");
    }
    let port = {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.local_addr()?.port()
    };
    let port_argument = port.to_string();
    let anvil_binary = resolve_tool("anvil");
    let anvil = Command::new(&anvil_binary)
        .args([
            "--chain-id",
            "1",
            "--slots-in-an-epoch",
            "1",
            "--port",
            &port_argument,
            "--silent",
        ])
        .current_dir(evm_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .with_context(|| {
            format!(
                "failed to run {}; install Foundry without npm via foundryup or a release binary, or set ANVIL_BIN",
                anvil_binary.display()
            )
        })?;
    let _anvil = ChildGuard(anvil);

    let rpc = Rpc::new(format!("http://127.0.0.1:{port}"))?;
    wait_for_anvil(&rpc)?;

    let accounts = rpc.call("eth_accounts", json!([]))?;
    let deployer = accounts
        .as_array()
        .and_then(|items| items.first())
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("Anvil returned no unlocked accounts"))?;
    let deployer = normalize_address(deployer)?;
    rpc.call(
        "anvil_setBalance",
        json!([deployer, "0x3635c9adc5dea00000"]),
    )?;

    let singleton = deploy(&rpc, &deployer, &artifact_bytecode("Safe.sol", "Safe")?, "")?;
    let mock = deploy(
        &rpc,
        &deployer,
        &artifact_bytecode("OtcEscrow.t.sol", "MockUsdt")?,
        "",
    )?;
    let mock_code = rpc
        .call("eth_getCode", json!([mock, "latest"]))?
        .as_str()
        .ok_or_else(|| anyhow!("eth_getCode returned no bytecode for MockUsdt"))?
        .to_string();
    rpc.call("anvil_setCode", json!([USDT, mock_code]))?;

    let arbitrator = arbitrator_address()?;
    let mut constructor_args = String::new();
    for address in [USDT, arbitrator.as_str(), singleton.as_str()] {
        constructor_args.push_str(&encode_address(address)?);
    }
    let factory = deploy(
        &rpc,
        &deployer,
        &artifact_bytecode("OtcEscrowFactory.sol", "OtcEscrowFactory")?,
        &constructor_args,
    )?;

    rpc.call("anvil_mine", json!(["0x4"]))?;
    let latest = block_number(&rpc.call("eth_getBlockByNumber", json!(["latest", false]))?)?;
    let finalized = block_number(&rpc.call("eth_getBlockByNumber", json!(["finalized", false]))?)?;
    println!("Local chain checkpoints: {latest} {finalized}");

    let singleton_code = rpc
        .call("eth_getCode", json!([singleton, "latest"]))?
        .as_str()
        .ok_or_else(|| anyhow!("eth_getCode returned no bytecode for Safe singleton"))?
        .to_string();
    let factory_code = rpc
        .call("eth_getCode", json!([factory, "latest"]))?
        .as_str()
        .ok_or_else(|| anyhow!("eth_getCode returned no bytecode for OtcEscrowFactory"))?
        .to_string();
    let factory_hash = keccak_hex(&hex_decode(&factory_code)?);
    let singleton_hash = keccak_hex(&hex_decode(&singleton_code)?);

    let manifest = evm_dir().join("..").join("..").join("Cargo.toml");
    if !manifest.is_file() {
        bail!("OTC Cargo manifest not found at {}", manifest.display());
    }
    let cargo = env::var("CARGO_BIN").unwrap_or_else(|_| "cargo".to_string());
    let status = Command::new(&cargo)
        .args([
            "test",
            "--manifest-path",
            &manifest.to_string_lossy(),
            "--lib",
            "otc::escrow::tests::local_chain_roundtrip",
            "--",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .current_dir(evm_dir())
        .env("ESCROW_TEST_RPC_URL", format!("http://127.0.0.1:{port}"))
        .env("ESCROW_TEST_FACTORY", &factory)
        .env("ESCROW_TEST_FACTORY_CODE_HASH", factory_hash)
        .env("ESCROW_TEST_SINGLETON", &singleton)
        .env("ESCROW_TEST_SINGLETON_CODE_HASH", singleton_hash)
        .env("ESCROW_TEST_ARBITRATOR", &arbitrator)
        .status()
        .with_context(|| format!("failed to run {cargo}"))?;
    Ok(status.code().unwrap_or(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_json_preserves_key_order_and_compact_empty_values() {
        let raw = r#"{"b":1,"a":[{"type":"function","inputs":[]}],"empty":{},"list":[]}"#;
        let expected = "{\n  \"b\": 1,\n  \"a\": [\n    {\n      \"type\": \"function\",\n      \"inputs\": []\n    }\n  ],\n  \"empty\": {},\n  \"list\": []\n}\n";
        assert_eq!(pretty_json(raw), expected);
    }

    #[test]
    fn pretty_json_keeps_strings_untouched() {
        let raw = r#"{"text":"a, b: { \"quoted\" }"}"#;
        let expected = "{\n  \"text\": \"a, b: { \\\"quoted\\\" }\"\n}\n";
        assert_eq!(pretty_json(raw), expected);
    }

    #[test]
    fn address_encoding_pads_to_one_word() {
        assert_eq!(
            encode_address("0x00000000000000000000000000000000000000Ab").unwrap(),
            "00000000000000000000000000000000000000000000000000000000000000ab"
        );
        assert_eq!(
            normalize_address("0x00000000000000000000000000000000000000AB").unwrap(),
            "0x00000000000000000000000000000000000000ab"
        );
    }
}
