#!/usr/bin/env bash
# Read or apply the live OTC JSON configuration without rebuilding images.
#
# Usage:
#   scripts/otc_config.sh get [output.json]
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
  apply)
    file="${2:-}"
    [[ -n "$file" && -f "$file" ]] || usage
    validate_json "$file"
    remote_run "sudo $kubectl -n $namespace create configmap $configmap --from-file=$key=/dev/stdin --dry-run=client -o yaml | sudo $kubectl apply -f -" <"$file"
    remote_run "sudo $kubectl -n $namespace rollout restart deployment/pay3flow-backend"
    remote_run "sudo $kubectl -n $namespace rollout status --timeout=5m deployment/pay3flow-backend"
    echo "applied $file; backend restarted without rebuilding an image"
    ;;
  *)
    usage
    ;;
esac
