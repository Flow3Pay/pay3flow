# Run from any directory with ruby experiments/solana-deploy.rb (requires jq).
require "json"
require "open3"
require "yaml"
require_relative "../deploy/render"

ROOT = File.expand_path("..", __dir__)
PUBLIC_RPC = "https://solana-rpc.publicnode.com"
PROJECT = "PUBLIC_REOWN_PROJECT_ID"
REFERENCE = { "name" => "pay3flow-secrets", "key" => PROJECT, "optional" => true }

def check_frontend(container, expected_rpc)
  env = container.fetch("env").to_h { |entry| [entry.fetch("name"), entry] }
  raise "wrong browser RPC" unless env.dig("PUBLIC_SOLANA_RPC_URL", "value") == expected_rpc
  raise "missing optional Reown key" unless env.dig(PROJECT, "valueFrom", "secretKeyRef") == REFERENCE
end

Dir.chdir(ROOT) do
  [{}, { "PAY3FLOW_PUBLIC_SOLANA_RPC_URL" => "", "PAY3FLOW_PUBLIC_REOWN_PROJECT_ID" => "  " },
   { "PAY3FLOW_PUBLIC_SOLANA_RPC_URL" => "https://rpc.example", "PAY3FLOW_PUBLIC_REOWN_PROJECT_ID" => "test-id" }].each do |env|
    docs = YAML.load_stream(Pay3flow::Render.render("deploy/kubernetes.yaml.in", environment: env))
    frontend = docs.find { |doc| doc["kind"] == "Deployment" && doc.dig("metadata", "name") == "pay3flow-frontend" }
    secret = docs.find { |doc| doc["kind"] == "Secret" && doc.dig("metadata", "name") == "pay3flow-secrets" }
    check_frontend(frontend.dig("spec", "template", "spec", "containers", 0),
                   env["PAY3FLOW_PUBLIC_SOLANA_RPC_URL"].to_s.empty? ? PUBLIC_RPC : env["PAY3FLOW_PUBLIC_SOLANA_RPC_URL"])
    expected_id = env["PAY3FLOW_PUBLIC_REOWN_PROJECT_ID"].to_s.strip
    if expected_id.empty?
      raise "unexpected Reown secret" if secret.fetch("stringData").key?(PROJECT)
    else
      raise "missing Reown secret" unless secret.fetch("stringData")[PROJECT] == expected_id
    end
  end

  # Exercise the actual strategic merge patch from both image release paths offline.
  %w[deploy/deploy.ps1 deploy/release.nix].each do |file|
    source = File.read(file).delete("`")
    default = source.lines.find { |line| line.include?("PAY3FLOW_PUBLIC_SOLANA_RPC_URL") }
    raise "wrong default in #{file}" unless default.include?(PUBLIC_RPC)
    filter = source.match(/'(\{spec:.*?imagePullPolicy:.*?\})'/)[1]
    args = %w[tag revision sui_rpc aptos_rpc ton_api ton_manifest].flat_map { |name| ["--arg", name, "fixture"] }
    patch, status = Open3.capture2("jq", "-n", "--arg", "service", "frontend", "--arg", "solana_rpc", PUBLIC_RPC, *args, filter)
    raise "invalid patch in #{file}" unless status.success?
    check_frontend(JSON.parse(patch).dig("spec", "template", "spec", "containers", 0), PUBLIC_RPC)
  end
  puts "Solana and Reown deployment checks passed"
end
