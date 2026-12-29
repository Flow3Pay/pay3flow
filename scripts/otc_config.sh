#!/usr/bin/env bash
# Read or apply the live OTC JSON configuration without rebuilding images.
#
# Usage:
#   scripts/otc_config.sh get [output.json]
#   scripts/otc_config.sh solana <config.json> <output.json>
#   scripts/otc_config.sh apply <config.json>
#
# The backend mounts pay3flow-otc-wallet-config at /app/otc-wallet.json. A
# ConfigMap update only affects a new pod, so `apply` restarts the backend
# Deployment and waits for the rollout. No image build or source deploy runs.
#
# Environment overrides:
#   PAY3FLOW_DEPLOY_HOST           SSH host (default: 195.123.218.200)
#   PAY3FLOW_DEPLOY_USER           SSH user (default: root)
#   PAY3FLOW_DEPLOY_IDENTITY_FILE  SSH private key (default: SSH configuration)
#   PAY3FLOW_NAMESPACE             Kubernetes namespace (default: pay3flow)
set -euo pipefail

host="${PAY3FLOW_DEPLOY_HOST:-195.123.218.200}"
user="${PAY3FLOW_DEPLOY_USER:-root}"
namespace="${PAY3FLOW_NAMESPACE:-pay3flow}"
remote="${user}@${host}"
kubectl="${PAY3FLOW_KUBECTL:-/run/current-system/sw/bin/k3s kubectl}"
configmap="pay3flow-otc-wallet-config"
key="otc-wallet.json"

ssh_args=(-o BatchMode=yes -o StrictHostKeyChecking=yes)
if [[ -n "${PAY3FLOW_DEPLOY_IDENTITY_FILE:-}" ]]; then
  ssh_args+=(-i "$PAY3FLOW_DEPLOY_IDENTITY_FILE")
fi

remote_run() {
  # shellcheck disable=SC2029
  ssh "${ssh_args[@]}" "$remote" "$@"
}

usage() {
  echo "usage: $0 get [output.json]" >&2
  echo "       $0 solana <config.json> <output.json>" >&2
  echo "       $0 apply <config.json>" >&2
  exit 2
}

validate_json() {
  python3 -m json.tool "$1" >/dev/null
}

case "${1:-}" in
  get)
    out="${2:-otc-wallet.json}"
    remote_run "sudo $kubectl -n $namespace get configmap $configmap -o go-template='{{index .data \"$key\"}}'" >"$out"
    validate_json "$out"
    echo "wrote $out"
    ;;
  solana)
    [[ $# == 3 && -f "$2" ]] || usage
    # Prepare the ConfigMap locally. Keep the original file for rollback.
    umask 077
    python3 - "$2" "$3" "$(dirname "$0")/../backend/otc.example.json" <<'PY'
import json
import sys

with open(sys.argv[1]) as source, open(sys.argv[3]) as example:
    config = json.load(source)
    pair = json.load(example)["p2p_chain_rpcs"]["solana"]
rpcs = config.setdefault("p2p_chain_rpcs", {})
old = "https://api.mainnet-beta.solana.com"
if "solana" in rpcs and rpcs["solana"] not in ([old, old + "?client=secondary"], pair):
    sys.exit("Custom Solana RPCs found. Review them manually.")
rpcs["solana"] = pair
with open(sys.argv[2], "x") as output:
    json.dump(config, output, indent=2, ensure_ascii=False)
    output.write("\n")
PY
    echo "wrote $3"
    ;;
  apply)
    file="${2:-}"
    [[ -n "$file" && -f "$file" ]] || usage
    python3 - "$file" <<'PY'
import json
import sys
from urllib.parse import urlsplit

with open(sys.argv[1]) as source:
    config = json.load(source)
urls = config.get("p2p_chain_rpcs", {}).get("solana")
if urls is not None and not config.get("demo"):
    pair = [urlsplit(url) for url in urls[:2]]
    if (len(pair) != 2 or any(url.scheme != "https" or not url.hostname for url in pair)
            or pair[0].hostname.rstrip(".") == pair[1].hostname.rstrip(".")):
        sys.exit("Configure two independent HTTPS Solana RPC hosts before applying.")
PY
    remote_run "sudo $kubectl -n $namespace create configmap $configmap --from-file=$key=/dev/stdin --dry-run=client -o yaml | sudo $kubectl apply -f -" <"$file"
    for role in swap users otc b2b; do
      remote_run "sudo $kubectl -n $namespace rollout restart deployment/pay3flow-$role"
      remote_run "sudo $kubectl -n $namespace rollout status --timeout=5m deployment/pay3flow-$role"
    done
    echo "applied $file; backend restarted without rebuilding an image"
    ;;
  *)
    usage
    ;;
esac
