# Working with `servers`

This project uses the `servers` CLI to reach hosts from `~/.ssh/config` and to
deploy this project. `servers` is already installed on this machine; do not
install, update or replace it.

Call `servers` instead of `ssh`/`scp` directly. Use an explicit host alias so
commands stay non-interactive. `servers help` prints all commands.

## Hosts

```sh
servers list                 # aliases, users and addresses from ~/.ssh/config
```

- Do not edit `~/.ssh/config`, keys or secrets by hand. Use `servers add`,
  `servers remove <alias>`, `servers rename <old> <new>` or `servers edit` only
  when the user asks for a host change.
- If the alias you need is not listed, stop and ask the user. Never invent a
  host address or credentials.
- Protected hosts may ask for a one-time secret when a command starts. Do not
  save, log or repeat that secret.

## Run commands on a server

```sh
servers <alias> "<command>"  # run one command over SSH and return its output
servers <alias>              # interactive shell (only when the user will type)
```

Prefer `servers <alias> "<command>"` for checks and automation. The command
runs in the remote user's home directory. `servers test` checks connectivity to
every configured host.

## Deploy this project

`deploy.csd.toml` in this directory describes the deployment: `path` is the
remote working directory (relative to home) and `commands` is either one local
Bash/Nix file or a list of remote commands, local script files and inline Nix
expressions.

```sh
servers <alias> deploy       # deploy to a specific host; no menu
servers deploy               # interactive host picker (avoid in automation)
```

Before deploying, read `deploy.csd.toml` and every local script it names.
A failed step stops the deployment and returns a non-zero status. Local files
must stay inside this directory. Do not put server names, addresses, passwords
or keys in `deploy.csd.toml`.

## Transfer files

```sh
servers <alias> send <local-path> [in <remote-dest>]   # upload
servers <alias> get <remote-path> [in <local-dest>]    # download
```

Without `in <dest>`, uploads go to the remote home directory and downloads land
in the current local directory.

## Agents on the server

Agents run on the server in the server's own environment, inside `tmux`/`screen`,
so they survive a dropped connection. Running the same command reattaches.

```sh
servers agents                              # configured agent names
servers <alias> <agent> [path]              # run/attach in <path> on the server
servers <alias> <agent> [path] --detach     # start detached
servers <alias> sessions                    # agents still running there
servers <alias> <agent> --mirror [path]     # local agent on a synced copy
servers <alias> sync|push|pull [path]       # mirror sync controls
servers ws                                  # local mirror workspaces
```

Use `--detach` when you start an agent from automation. Agent names come from
`~/.servers/config.toml`; `servers agents` lists them. The agent binary must
already be installed on the server, or use `--mirror` for a local copy. In
`--mirror` mode the workspace is kept under `~/.servers/ws/<alias>/<path>` and
synced both ways while the agent runs.
