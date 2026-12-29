#!/usr/bin/env bash
# Test the cutover against a disposable API server. No nodes or controllers run.
set -euo pipefail
umask 077

# Resolve the Ruby binary before switching to a disposable home directory.
ruby=$(ruby -rrbconfig -e 'puts RbConfig.ruby')
base=${BASE_REF:?Set BASE_REF to a revision before the service split}
tmp=$(mktemp -d)
cleanup() {
  if [[ -n ${server_pid:-} ]]; then
    kill "$server_pid" 2>/dev/null || true
    wait "$server_pid" || true
  fi
  if [[ -n ${etcd_pid:-} ]]; then
    kill "$etcd_pid" 2>/dev/null || true
    wait "$etcd_pid" || true
  fi
  rm -rf "$tmp"
}
server_pid=
etcd_pid=
trap cleanup EXIT
git archive "$base" deploy/render.rb deploy/in-cluster-services.yaml.in deploy/kubernetes.yaml.in |
  tar -xC "$tmp"
export HOME="$tmp" KUBECONFIG="$tmp/config"
export PATH="${KUBEBUILDER_ASSETS:+$KUBEBUILDER_ASSETS:}$PATH"
export GOMAXPROCS=1 GOMEMLIMIT=330MiB
read -r api port peer < <(python3 - <<'PORTS'
import socket
sockets = [socket.socket() for _ in range(3)]
for s in sockets:
    s.bind(("127.0.0.1", 0))
print(*(s.getsockname()[1] for s in sockets))
PORTS
)

# Keep the client certificate, server certificate and signing key local to this run.
openssl genrsa -out "$tmp/sa.key" 2048
openssl rsa -in "$tmp/sa.key" -pubout -out "$tmp/sa.pub"
openssl req -x509 -newkey rsa:2048 -nodes -keyout "$tmp/ca.key" -out "$tmp/ca.crt" \
  -subj "/CN=fixture-ca" -days 1
openssl req -newkey rsa:2048 -nodes -keyout "$tmp/client.key" -out "$tmp/client.csr" \
  -subj '/CN=fixture/O=system:masters'
openssl x509 -req -in "$tmp/client.csr" -CA "$tmp/ca.crt" -CAkey "$tmp/ca.key" \
  -CAcreateserial -out "$tmp/client.crt" -days 1
openssl req -x509 -newkey rsa:2048 -nodes -keyout "$tmp/server.key" -out "$tmp/server.crt" \
  -subj "/CN=localhost" -addext 'subjectAltName=IP:127.0.0.1' -days 1
kubectl config set-cluster local --server="https://127.0.0.1:$api" --certificate-authority="$tmp/server.crt"
kubectl config set-credentials fixture --client-certificate="$tmp/client.crt" --client-key="$tmp/client.key"
kubectl config set-context local --cluster=local --user=fixture
kubectl config use-context local

client_url="http://127.0.0.1:$port"
peer_url="http://127.0.0.1:$peer"
etcd --name=local --data-dir="$tmp/etcd" --listen-client-urls="$client_url" \
  --advertise-client-urls="$client_url" --listen-peer-urls="$peer_url" \
  --initial-advertise-peer-urls="$peer_url" --initial-cluster="local=$peer_url" \
  --quota-backend-bytes=33554432 --log-level=warn >"$tmp/etcd.log" 2>&1 &
etcd_pid=$!
kube-apiserver --etcd-servers="$client_url" --bind-address=127.0.0.1 --advertise-address=127.0.0.1 \
  --secure-port="$api" --cert-dir="$tmp/certs" --tls-cert-file="$tmp/server.crt" \
  --tls-private-key-file="$tmp/server.key" --client-ca-file="$tmp/ca.crt" \
  --service-account-issuer=https://localhost --service-account-signing-key-file="$tmp/sa.key" \
  --service-account-key-file="$tmp/sa.pub" --service-cluster-ip-range=10.0.0.0/24 \
  --authorization-mode=RBAC --anonymous-auth=false >"$tmp/apiserver.log" 2>&1 &
server_pid=$!
for ((attempt=0; attempt<60; attempt++)); do
  if kubectl get --raw /readyz >"$tmp/ready.log" 2>&1; then break; fi
  kill -0 "$server_pid" "$etcd_pid" || break
  sleep 1
done
if ! kubectl get --raw /readyz; then
  tail -n 15 "$tmp/etcd.log" "$tmp/apiserver.log"
  exit 1
fi

kube() { kubectl -n pay3flow "$@"; }
render() { env -i PATH="$PATH" PAY3FLOW_INGRESS_HOST=fixture.invalid "$@"; }
kubectl create namespace pay3flow --save-config
kube create serviceaccount default
for mode in in-cluster external; do
  args=()
  if [[ $mode == external ]]; then args+=(PAY3FLOW_DATABASE_URL=postgres://fixture/db PAY3FLOW_REDIS_URL=redis://fixture); fi
  render PAY3FLOW_DATABASE_MODE="$mode" PAY3FLOW_INGRESS_TLS_SECRET=fixture "${args[@]}" "$ruby" deploy/render.rb >"$tmp/$mode.yaml"
  kubectl apply --validate=strict --dry-run=server -f "$tmp/$mode.yaml"
done
render "$ruby" "$tmp/deploy/render.rb" >"$tmp/previous.yaml"
kubectl apply --validate=strict -f "$tmp/previous.yaml"
kube get deployment pay3flow-backend -o json >"$tmp/backend.json"
kube get service pay3flow-backend -o json >"$tmp/service.json"
render "$ruby" deploy/render.rb --split-backend localhost/pay3flow/backend:fixture < "$tmp/backend.json" > "$tmp/split.yaml"
kube apply --dry-run=server --validate=strict -f "$tmp/split.yaml"
kube apply -f "$tmp/split.yaml"
for role in swap users otc b2b gateway; do
  kube get deployment "pay3flow-$role" -o json >"$tmp/$role.json"
  jq '{kind:"Pod", apiVersion:"v1", spec:.spec.template.spec,
       metadata:{name:.metadata.name,namespace:.metadata.namespace,labels:.spec.template.metadata.labels}}' \
    "$tmp/$role.json" | kube create --dry-run=server -f -
  if [[ $role != gateway ]]; then
    kube get service "pay3flow-$role" -o json | jq -e --slurpfile d "$tmp/$role.json" --arg role "$role" '
      .spec.selector as $selector | $d[0].spec.template | (.metadata.labels | contains($selector)) and
      (.spec.containers[0] | .image == ("localhost/pay3flow/" + $role + ":fixture") and .command == null and .args == null and
        any(.env[]; .name == "DATABASE_URL" and .valueFrom.secretKeyRef == {name:"pay3flow-secrets",key:"DATABASE_URL"}))'
  fi
done
kube patch service pay3flow-backend --type=json -p='[{"op":"replace","path":"/spec/selector","value":{"app.kubernetes.io/name":"pay3flow-gateway"}}]'
check_service() {
  kube get service pay3flow-backend -o json | jq -e --slurpfile old "$tmp/service.json" --slurpfile target "$tmp/$1.json" '
    .spec.selector == $target[0].spec.selector.matchLabels and
    .metadata.uid == $old[0].metadata.uid and .spec.clusterIP == $old[0].spec.clusterIP and
    .spec.ports == $old[0].spec.ports and .spec.ports[0].nodePort == 30081'
}
check_service gateway
kube scale deployment/pay3flow-backend --replicas=0

# Both automatic and manual restores must use the same patch. Extract the
# jq programs without executing any remote deployment commands.
scripts=(deploy/release.nix deploy/deploy.ps1 deploy/powershell/rollback.ps1)
tr -d '`' <deploy/deploy.ps1 >"$tmp/deploy.sh"
release=$(grep -F '(if $service == "frontend"' deploy/release.nix | cut -d"'" -f2)
test "$release" = "$(grep -F '(if $service == "frontend"' "$tmp/deploy.sh" | cut -d"'" -f2)"
grep -h 'jq .*service-before.json' "${scripts[@]}" | cut -d"'" -f2 >"$tmp/filters"
grep -h 'kube patch deployment .*service-rollback.json' "${scripts[@]}" |
  sed -E 's/^.*--type=([a-z]+) .*$/\1/' >"$tmp/types"
for file in filters types; do
  test "$(wc -l <"$tmp/$file")" -eq 4
  test "$(sort -u "$tmp/$file" | wc -l)" -eq 1
done
rollback=$(head -n 1 "$tmp/filters")
patch_type=$(head -n 1 "$tmp/types")
# Cover both a first release and a previously annotated deployment.
kube patch deployment pay3flow-frontend --type=merge \
  -p '{"spec":{"template":{"metadata":{"annotations":{"pay3flow.io/source-revision":"previous","example.org/keep":"yes"}}}}}'
for service in swap users otc b2b frontend; do
  kube get deployment "pay3flow-$service" -o json >"$tmp/before.json"
  patch=$(jq -n --arg service "$service" --arg tag next --arg revision next \
    --arg solana_rpc fixture --arg sui_rpc fixture --arg aptos_rpc fixture \
    --arg ton_api fixture --arg ton_manifest fixture "$release")
  kube patch deployment "pay3flow-$service" --type=strategic -p "$patch" -o json |
    jq -e --arg role "$service" '
      (.spec.template.spec.containers | length) == 1 and
      .spec.template.spec.containers[0].image == ("localhost/pay3flow/"+$role+":next") and
      .spec.template.metadata.annotations["pay3flow.io/source-revision"] == "next"'
  jq "$rollback" "$tmp/before.json" >"$tmp/rollback.json"
  kube patch deployment "pay3flow-$service" --type="$patch_type" --patch-file "$tmp/rollback.json" \
    -o json >"$tmp/restored.json"
  diff -u <(jq -S .spec "$tmp/before.json") <(jq -S .spec "$tmp/restored.json")
done

kube scale deployment/pay3flow-backend --replicas="$(jq .spec.replicas "$tmp/backend.json")"
kube patch service pay3flow-backend --type=json -p="$(jq -c '[{op:"replace",path:"/spec/selector",value:.spec.selector}]' "$tmp/service.json")"
check_service backend
for role in b2b otc users swap gateway; do
  kube scale "deployment/pay3flow-$role" --replicas=0
done
echo 'PASS API admission, migration, selectors and rollback'
