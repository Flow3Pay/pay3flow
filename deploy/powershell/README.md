# PowerShell deploy (Windows)

Deploy Pay3Flow production from this Windows machine — no Nix, bash or jq
needed locally. Everything runs through the scripts in this folder; the
heavy lifting (image builds, Kubernetes rollout) still happens on the
production host, exactly like `nix run .#deploy` (see `../release.nix`).

## Quick start

From the repository root:

```powershell
.\deploy\deploy.ps1
```

Follow the [first rollout procedure](../README.md) once for older clusters.
The script archives the current committed `HEAD`, builds five images
on the host, snapshots the running deployments, rolls out SWAP, users, OTC, B2B and then
frontend, verifies readiness + fiat benchmarks + the public home page, and
restores the previous deployments automatically if anything fails.

Other entry points:

```powershell
.\deploy\powershell\verify.ps1                                  # public check + deployment status
.\deploy\powershell\rollback.ps1 -ImageTag live-20261210-abc1234 # restore a snapshot
.\deploy\powershell\ssh.ps1                                     # interactive host shell
.\deploy\powershell\fix-key-acl.ps1                             # tighten key ACL if SSH complains
```

`deploy.ps1` options mirror the Nix flow: `-Revision <sha>`,
`-ImageTag <tag>`, `-ReuseImages` (reuse images already built for the tag).

## SSH key

The production private key lives at:

```
deploy\powershell\ssh\lefine_pro
```

It is **git-ignored** (`deploy/powershell/ssh/*` in the root `.gitignore`) —
never commit it. Its ACL is restricted to your Windows user; OpenSSH refuses
keys that other users can read. If it ever complains, run `fix-key-acl.ps1`.

> The key must use LF line endings. If you copy a fresh key from e.g. WSL or
> Linux and Windows turns it into CRLF, OpenSSH reports "invalid format" —
> rewrite it with LF endings and re-run `fix-key-acl.ps1`.
> `Test-DeployKey` in the module detects CRLF and fixes it automatically.

Defaults (override with env vars, same names as the Nix flow):

| Setting  | Env var                        | Default                 |
|----------|--------------------------------|-------------------------|
| Host     | `PAY3FLOW_DEPLOY_HOST`         | `195.123.218.200`       |
| User     | `PAY3FLOW_DEPLOY_USER`         | `root`                  |
| Key file | `PAY3FLOW_DEPLOY_IDENTITY_FILE`| `ssh\lefine_pro` (here) |
| Namespace| `PAY3FLOW_NAMESPACE`           | `pay3flow`              |
| Public URL | `PAY3FLOW_PUBLIC_URL`        | `https://pay3flow.lefine.pro` |

Requirements: Windows OpenSSH client (`ssh.exe` ships with Windows 10/11),
Git, PowerShell 5.1+. The first connection accepts the host key
(`StrictHostKeyChecking=accept-new`); pin it manually afterwards if wanted.

## What the deploy does on the host

Identical to `deploy/release.nix`:

1. `git archive <revision>` is streamed over SSH into
   `/root/pay3flow-releases/<revision>` (credential-free source only).
2. `nerdctl` builds `localhost/pay3flow/<service>:<tag>` for `swap`, `users`,
   `otc`, `b2b` and `frontend` in the k3s containerd namespace.
3. Current deployments + ConfigMap are saved to
   `/var/lib/pay3flow/backups/<tag>/` (an existing snapshot is never
   overwritten).
4. All five deployments roll out in sequence and public
   readiness must pass. Any failure restores the snapshot.
5. On success, `pay3flow-config` gets the new `IMAGE_TAG`/`SOURCE_REVISION`
   and the snapshot path is printed for `rollback.ps1`.
