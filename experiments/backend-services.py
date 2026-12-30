#!/usr/bin/env python3
"""Check Compose, Kubernetes and every Axum route through a local Caddy gateway.

Run from the repository root with Python 3, PyYAML, Ruby, Caddy and Docker
Compose. CADDY and COMPOSE may point at standalone binaries. No cluster or
Docker daemon is needed. Set BASE_REF to compare routes with a git revision.
"""
import contextlib
import http.client
import http.server
import json
import os
from pathlib import Path
import re
import socket
import subprocess
import tempfile
import threading
import time

import yaml

ROLES = ("swap", "users", "otc", "b2b")
SERVICES = {"pay3flow-" + role for role in ROLES}
GATEWAY = Path("deploy/backend.Caddyfile").read_text()
ROUTES = re.compile(r'\.route\(\s*"([^"]+)"\s*,\s*(?:axum::routing::)?'
                    r'(get|post|put|delete)\([^)]*\)(?:\.(get|post|put|delete)\()?')


def methods(source):
    matches = ROUTES.findall(source)
    assert len(matches) == source.count(".route("), "unrecognized route registration"
    for path, first, second in matches:
        yield path, first.upper()
        if second:
            yield path, second.upper()


def routes():
    files = {
        "swap": ["swap/src/server/routing/api.rs", "swap/src/hex.rs", "core/runtime/src/http.rs"],
        "otc": ["otc/src/main.rs", "otc/src/otc/http.rs"],
        "users": ["users/src/http/mod.rs", "users/src/http/wallet.rs"],
        "b2b": ["b2b/src/main.rs"],
    }
    found, previous = [], []
    for role, sources in files.items():
        for file in sources:
            source = Path(file).read_text().split("#[cfg(test)]")[0]
            found.extend((path, verb, role) for path, verb in methods(source))
    if base := os.getenv("BASE_REF"):
        for file in ("server/routing/api.rs", "otc/http.rs", "hex.rs"):
            original = subprocess.check_output(["git", "show", f"{base}:backend/src/{file}"], text=True)
            previous.extend(methods(original.split("#[cfg(test)]")[0]))
    if previous:
        assert sorted(previous) == sorted((path, verb) for path, verb, _ in found)
    assert {role for _, _, role in found} == set(ROLES)
    return found


def independent_packages():
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"]))
    packages = {package["name"]: package for package in metadata["packages"]}
    root = Path(metadata["workspace_root"])
    locations = {name: Path(p["manifest_path"]).parent.relative_to(root) for name, p in packages.items()}
    assert {p.parts[0] for p in locations.values()} == set(ROLES) | {"core"}, locations
    for service in SERVICES:
        package = packages[service]
        assert Path(package["manifest_path"]).parent == Path(service.removeprefix("pay3flow-")).resolve()
        assert any(t["kind"] == ["bin"] and t["name"] == service for t in package["targets"])
    libraries = {name for name, path in locations.items() if path.parts[0] == "core"}
    assert libraries == {"pay3flow-runtime", "pay3flow-wallets"}, libraries
    for library in libraries:
        assert locations[library] == Path("core") / library.removeprefix("pay3flow-")
        assert all(t["kind"] == ["lib"] for t in packages[library]["targets"]), library
    # Only SWAP embeds the migrations in production. Tests may use them too.
    assert (root / "core/migrations/schema.sql").is_file()
    migrators = {p["name"] for p in packages.values() for dep in p["dependencies"]
                 if dep["name"] == "pay3flow-runtime" and dep["kind"] != "dev"
                 and "migrations" in dep["features"]}
    assert migrators == {"pay3flow-swap"}, migrators
    # Check library dependencies too, to catch indirect application coupling.
    for package in packages.values():
        assert SERVICES.isdisjoint(d["name"] for d in package["dependencies"]), package["name"]
    print("Four independent services, two libraries under core and one schema owner")


def resources(raw):
    return {(item["kind"], item["metadata"]["name"]): item for item in yaml.safe_load_all(raw)}


def check_deployments(objects):
    deployments = {name for kind, name in objects if kind == "Deployment"}
    assert deployments - {"pay3flow-gateway", "pay3flow-frontend"} == SERVICES, deployments
    gateway = objects["ConfigMap", "pay3flow-gateway"]
    assert gateway["data"]["Caddyfile"] == GATEWAY
    images, databases = set(), set()
    for role in ROLES:
        name = "pay3flow-" + role
        service = objects["Service", name]["spec"]
        pod = objects["Deployment", name]["spec"]["template"]
        assert service["selector"] == pod["metadata"]["labels"]
        assert service["ports"][0]["port"] == 8080
        container = pod["spec"]["containers"][0]
        assert "command" not in container and "args" not in container
        assert f"/{role}:" in container["image"]
        assert container["readinessProbe"]["httpGet"]["path"] == "/health/ready"
        assert bool(pod["spec"].get("initContainers")) == (role != "swap")
        images.add(container["image"])
        env = {item["name"]: item for item in container["env"]}
        databases.add(json.dumps(env["DATABASE_URL"]))
        assert ("TG_BOT_TOKEN" in env) == (role == "users")
        assert not any(name.startswith("OTC_TREASURY_KEY_") for name in env)
        assert "OTC_OBSERVER_FUNCTION_KEY" not in env
        assert "OTC_LEGACY_DRAIN" not in env
        assert ("OTC_VERIFIER_TOKEN" in env) == (role == "otc")
        for key in ("OTC_INTENTS_VAULT", "OTC_INTENTS_SWAP_VAULT", "OTC_FEE_RECIPIENTS"):
            assert (key in env) == (role in ("users", "otc"))
    assert len(images) == len(ROLES) and len(databases) == 1


def deployments(paths):
    compose = [os.environ["COMPOSE"]] if "COMPOSE" in os.environ else ["docker", "compose"]
    services = json.loads(subprocess.check_output(compose + ["config", "--format", "json"]))["services"]
    builds = {name for name, spec in services.items()
              if spec.get("build", {}).get("dockerfile") == "deploy/service.Dockerfile"}
    assert builds == SERVICES, builds
    roles = [services["pay3flow-" + role] for role in ROLES]
    for role, service in zip(ROLES, roles):
        assert service["image"] == f"pay3flow-{role}:local"
        assert service["build"]["args"]["SERVICE"] == role
        assert service["build"]["dockerfile"] == "deploy/service.Dockerfile"
        assert not service.get("command")
        assert not service["environment"]["OTC_OBSERVER_FUNCTION_KEY"]
        assert not any(v for k, v in service["environment"].items() if k.startswith("OTC_TREASURY_KEY_"))
    assert len({item["environment"]["DATABASE_URL"] for item in roles}) == 1
    assert all("ports" not in item for item in roles)
    assert services["backend"]["ports"][0]["published"] == "8080"
    for mode in ["external", "in-cluster"]:
        env = dict(PAY3FLOW_DATABASE_MODE=mode, PAY3FLOW_DATABASE_URL="postgres://fixture/db",
                   PAY3FLOW_REDIS_URL="redis://fixture", PAY3FLOW_INGRESS_TLS_SECRET="fixture",
                   PATH=os.environ["PATH"])
        objects = resources(subprocess.check_output(["ruby", "deploy/render.rb"], env=env))
        check_deployments(objects)
        for role in ROLES:
            job = objects["Job", "pay3flow-build-" + role]["spec"]["template"]["spec"]
            args = job["containers"][0]["args"]
            assert "--build-arg=SERVICE=" + role in args
            assert f"--destination=$(IMAGE_REGISTRY)/{role}:$(IMAGE_TAG)" in args
            assert "--dockerfile=/workspace/source/deploy/service.Dockerfile" in args
        assert (("StatefulSet", "pay3flow-postgres") in objects) == (mode == "in-cluster")
        service = objects["Service", "pay3flow-backend"]["spec"]
        assert service["ports"][0]["nodePort"] == 30081
        assert service["selector"] == objects["Deployment", "pay3flow-gateway"]["spec"]["template"]["metadata"]["labels"]
        ingress = objects["Ingress", "pay3flow"]["spec"]
        assert ingress["tls"][0]["secretName"] == "fixture"
        prefixes = [p["path"] for p in ingress["rules"][0]["http"]["paths"]
                    if p["backend"]["service"]["name"] == "pay3flow-backend"]
        for path, _, _ in paths:
            assert any(path == prefix or path.startswith(prefix + "/") for prefix in prefixes), path
    original = yaml.safe_load(Path("deploy/backend.yaml.in").read_text())
    old = original["spec"]["template"]["spec"]["containers"][0]
    old["env"] = [item for item in old["env"] if not item["name"].startswith("OTC_INTENTS_")]
    old["env"].extend({"name": name, "value": "legacy"} for name in
                      ("OTC_TREASURY_KEY_SOLANA", "OTC_OBSERVER_FUNCTION_KEY", "OTC_LEGACY_DRAIN"))
    original["status"] = {"readyReplicas": 1}
    migrated = resources(subprocess.check_output(
        ["ruby", "deploy/render.rb", "--split-backend", "localhost/pay3flow/backend:test"],
        input=json.dumps(original).encode()))
    check_deployments(migrated)
    assert ("Service", "pay3flow-backend") not in migrated
    print("Compose, both database modes, TLS ingress and live deployment migration passed")


class Upstream(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/health/ready" or (self.server.role != "swap" and self.path.startswith("/health/ready?")):
            self.send_response(200 if self.server.ready else 503)
            self.end_headers()
        else:
            self.echo()

    def echo(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        self.send_response(200)
        self.end_headers()
        self.wfile.write(json.dumps([self.server.role, self.command, self.path,
                                     self.headers.get("Authorization"), body.decode()]).encode())

    do_POST = do_PUT = do_DELETE = echo

    def log_message(self, *args):
        pass


@contextlib.contextmanager
def gateway(ports):
    with tempfile.TemporaryDirectory() as directory:
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        config = GATEWAY.replace("\n:8080 {", f"\nhttp://127.0.0.1:{port} {{\n\tbind 127.0.0.1")
        for role, upstream in ports.items():
            config = config.replace(f"pay3flow-{role}:8080", f"127.0.0.1:{upstream}")
        path = Path(directory) / "Caddyfile"
        path.write_text(config)
        with subprocess.Popen([os.getenv("CADDY", "caddy"), "run", "--config", path]) as server:
            try:
                for _ in range(100):
                    try:
                        socket.create_connection(("127.0.0.1", port)).close()
                        break
                    except ConnectionRefusedError:
                        assert server.poll() is None
                        time.sleep(0.05)
                yield port
            finally:
                server.terminate()


def proxy(paths):
    ports, servers = {}, {}
    with contextlib.ExitStack() as stack:
        for role in ROLES:
            server = stack.enter_context(http.server.HTTPServer(("127.0.0.1", 0), Upstream))
            servers[role] = server
            server.ready = True
            server.role = role
            thread = threading.Thread(target=server.serve_forever, args=(0.05,))
            thread.start()
            stack.callback(thread.join)
            stack.callback(server.shutdown)
            ports[role] = server.server_port
        with gateway(ports) as port, contextlib.closing(http.client.HTTPConnection("127.0.0.1", port)) as client:
            for failed in (None, *ROLES):
                if failed:
                    servers[failed].ready = False
                client.request("GET", "/health/ready")
                response = client.getresponse()
                response.read()
                assert response.status == (503 if failed else 200), failed
                if failed:
                    servers[failed].ready = True
            for path, verb, role in paths:
                url = re.sub(r":\w+|\{\w+\}", "example", path) + "?query=one%2Btwo"
                payload = None if verb == "GET" else "payload"
                client.request(verb, url, payload, {"Authorization": "Bearer test"})
                response = client.getresponse()
                assert response.status == 200, (url, response.status)
                assert json.loads(response.read()) == [role, verb, url, "Bearer test", payload or ""], url
    print(f"Gateway preserved methods, paths, queries, authorization and payloads for {len(paths)} routes")


if __name__ == "__main__":
    independent_packages()
    paths = routes()
    deployments(paths)
    proxy(paths)
