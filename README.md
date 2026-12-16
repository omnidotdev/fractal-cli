<div align="center">

  <h1 align="center">fractal-cli</h1>

[Website](https://fractal.omni.dev) | [Discord](https://discord.gg/omnidotdev) | [X](https://x.com/omnidotdev) | [Threads](https://www.threads.com/@omnidotdev)

</div>

**fractal-cli** is the command-line client for [Fractal](https://fractal.omni.dev), the GitOps platform for deploying applications to Kubernetes. The installed binary is named `fractal`.

It works two ways, called transports:

- **`api`** (hosted Fractal): every command goes through the Fractal API with a bearer token. No kubeconfig needed.
- **`kube`** (bring your own cluster, BYOC, and platform admins): commands talk straight to your cluster's Kubernetes apiserver through your kubeconfig.

See [Transports](#transports) for how the CLI picks one.

Full documentation: [CLI Reference](https://docs.omni.dev/products/fractal/cli-reference) and [Getting Started](https://docs.omni.dev/products/fractal/getting-started).

## Installation

### Homebrew (macOS and Linux)

```sh
brew install omnidotdev/tap/fractal
```

Upgrade with `brew upgrade omnidotdev/tap/fractal`.

### Arch Linux (AUR)

```sh
yay -S omnidotdev-fractal-cli-bin
```

Any AUR helper works, or build it by hand with `git clone https://aur.archlinux.org/omnidotdev-fractal-cli-bin.git && cd omnidotdev-fractal-cli-bin && makepkg -si`. The package installs `/usr/bin/fractal`, so it conflicts with the unrelated `fractal` Matrix client in the Arch repos.

Both packages are updated automatically on every release. Their version is `<crate version>.<build number>` (for example `0.1.0.42` for the `cli-v42` release).

### Prebuilt binary

Every push to `master` publishes `fractal` binaries for Linux (glibc) and macOS (amd64 + arm64) to this repo's [GitHub Releases](https://github.com/omnidotdev/fractal-cli/releases), tagged `cli-v<build-number>`. Download the one for your platform, mark it executable, and put it on your `PATH`.

```sh
# Linux (amd64)
curl -sSfL https://github.com/omnidotdev/fractal-cli/releases/latest/download/fractal-linux-amd64 -o fractal

# Linux (arm64)
curl -sSfL https://github.com/omnidotdev/fractal-cli/releases/latest/download/fractal-linux-arm64 -o fractal

# macOS (Apple Silicon / arm64)
curl -sSfL https://github.com/omnidotdev/fractal-cli/releases/latest/download/fractal-darwin-arm64 -o fractal

# macOS (Intel / amd64)
curl -sSfL https://github.com/omnidotdev/fractal-cli/releases/latest/download/fractal-darwin-amd64 -o fractal

chmod +x fractal
sudo mv fractal /usr/local/bin/fractal
fractal --version
```

To pin a specific build, swap `latest/download` for `download/cli-v<build-number>` (e.g. `download/cli-v42`); the available builds are listed on the releases page.

`fractal --version` reports the build it came from, e.g. `fractal 0.1.0 (build 42, 1a2b3c4)` for the `cli-v42` release. A binary built from source reports `(dev)`.

A cargo-registry package is not available.

### Build from source

The crate has a path dependency on the `fractal-operator` crate (`../fractal-operator`), so clone this repo and the operator repo side by side. The operator repo is private, so building from source requires Omni org access; everyone else should use the prebuilt binaries above.

```sh
git clone git@github.com:omnidotdev/fractal-cli.git
git clone git@github.com:omnidotdev/fractal-operator.git
cd fractal-cli
cargo build --release
# binary will be at target/release/fractal (relative to this directory)
```

## Quick Start (hosted)

1. Log in. Your browser opens to an "Authorize Fractal CLI" page naming the account you are signed in to; approve, then return to the terminal. With several workspaces, the CLI asks which one to act in:

```sh
fractal login
```

2. Go:

```sh
# list your services across every project you can access
fractal services

# follow a service's logs
fractal logs my-service --follow

# rebuild and redeploy a service
fractal deploy --service my-service
```

For CI and other non-interactive use, set `FRACTAL_API_TOKEN` to an API token instead (see [CI and automation](#ci-and-automation)).

Commands never open a browser on their own; only `fractal login` does. When you are not logged in, or your session has expired or your token was revoked, a command prints what to do (for example, `You're not logged in to Fractal. Run fractal login to sign in, ...`) and exits with status `4`, so scripts can tell "sign in first" apart from other failures (status `1`). On the sign-in page, **Deny** cancels the login: the tab says so and the terminal prints `login canceled`.

A service is addressed by name. When two projects have a service with the same name, pick one with `--project <name-or-slug>` (or `FRACTAL_PROJECT`).

### What works on hosted workspaces

| Over the API | Not available yet on hosted workspaces |
| --- | --- |
| `services`, `projects list`/`get`, `logs` (incl. `--follow`), `deploy`, `cron list`/`run`/`pause`/`resume`/`runs`/`logs`, `env list`/`set`/`set-secret`/`unset`, `scale`, `tokens list`/`create`/`revoke`, `members list`/`add`/`remove`, `workspace list`/`use`/`current`, `login`/`whoami`/`logout` | `exec` (use the Shell tab in the dashboard), `restart` (use `fractal deploy`), `rollback`, `destroy`, `restore`, `canary` (use the service's page in the dashboard), `db-connect` (copy the connection string from the dashboard), `port-forward`, `secrets-sync`, `tokens delete` (use `tokens revoke`) |

The unavailable commands exit immediately with a short message saying what to use instead.

Hosted-only options:

- `fractal env set my-service API_KEY=... --secret` stores the value as a managed secret: it is sent write-only and never shown again (`env list` shows a masked reference).
- `fractal logs` takes `--timestamps` to keep each line's timestamp and `--previous` to read the previous (crashed) container. Logs cover up to 10 pods, newest first, with 200 lines per pod by default (`--tail` up to 5000); `--follow` polls every 2 seconds. `--since` (on either transport) takes a whole number plus a unit, `s`, `m`, `h`, or `d` (e.g. `30s`, `5m`, `1h`, `2d`); anything else, such as a bare `60`, is rejected. A service that is sleeping or scaled to zero has no pods; `logs` says so instead of failing, and `--follow` waits for it to start.
- `fractal tokens` commands work on the workspace commands act in (see [Workspaces](#workspaces)), falling back to the workspace that owns your projects. With an API token, pass `--workspace <id>` or set `FRACTAL_WORKSPACE`.
- `fractal tokens create --scope <project>` restricts a token to specific projects. Pass the project's name from the `NAME` column of `fractal projects list`, not its slug: the API matches scopes against project names.

## Quick Start (BYOC / kube)

```sh
# log in first: the operator install token is minted for your account
fractal login

# onboard your cluster; this also sets the transport to kube on this machine
fractal cluster connect --name us-east-prod

# list what is deployed in the current kubeconfig namespace
fractal services

# tail a service's logs
fractal logs my-service --follow
```

Run `fractal --help` (or `fractal <command> --help`) for the full command list, which includes `scale`, `restart`, `rollback`, `destroy`/`restore`, `env`, `logs`, `cron`, `exec`, `port-forward`, `db-connect`, `secrets-sync`, `members`, `projects`, `services`, `deploy`, `canary`, `tokens`, `cluster`, and shell `completions`.

## Scheduled jobs (`fractal cron`)

`fractal cron` controls existing scheduled jobs (`serviceType: cronJob` services) on both transports:

```sh
fractal cron list                        # every job: schedule, paused or active, last run (--project narrows it)
fractal cron run my-job                  # run once now; prints the run's Job name
fractal cron run my-job --follow         # also wait, stream its logs, and exit non-zero unless it succeeds
fractal cron pause my-job                # stop the schedule (a run in progress finishes)
fractal cron resume my-job
fractal cron runs my-job --limit 5       # recent runs, newest first (1 to 100, default 20)
fractal cron logs my-job                 # the newest run's logs; --job <name> picks a run, --follow waits for it
```

`cron run --follow` (optionally with `--timeout 30m`) makes a job a CI step that fails when the job fails. A run is requested from the operator through the `fractal.omni.dev/run-now` annotation, on either transport, so the CLI never creates Jobs and the run's name is known before it starts; a request the operator cannot start within 10 minutes is dropped, and `--follow` reports that. `run`, `pause`, and `resume` need the `developer` role or higher; `list`, `runs`, and `logs` work with any project role. On `kube`, the commands act on the jobs in the current kubeconfig namespace.

## Transports

The CLI picks a transport per command, highest precedence first:

1. The `--transport api|kube` flag.
2. The `FRACTAL_TRANSPORT` env var (`api` or `kube`).
3. `transport` in the config file, in your OS config dir (`~/.config/fractal/config.toml` on Linux, `~/Library/Application Support/fractal/config.toml` on macOS). `fractal cluster connect` writes `transport = "kube"`, so a BYOC machine keeps talking to its own cluster even after an API login; `fractal cluster disconnect` clears it.
4. Otherwise `api`. Direct cluster access is always an explicit choice (`fractal cluster connect`, `FRACTAL_TRANSPORT=kube`, or `--transport kube`), so a signed-out command tells you to run `fractal login` rather than acting on whatever cluster your kubeconfig points at.

`deploy` always goes through the API, and the `cluster` commands always use kubeconfig, whatever the transport. Run `fractal whoami` to see which transport is active.

## Machine-readable output (`--json`)

Pass the global `--json` flag to get structured JSON instead of the human-formatted tables, for scripting and agent/CI use. It is honored by the read commands and `login`:

```sh
fractal --json services                 # JSON array of services
fractal --json projects list            # JSON array of projects
fractal --json projects get my-project  # JSON object for one project
fractal --json whoami                   # { authenticated, source, kind, email, workspace, ... }
fractal --json logs my-service          # stream metadata line, then NDJSON log lines
fractal --json cron list                # [{ project, name, schedule, timeZone, suspended, lastRun }]
fractal --json cron runs my-job         # [{ name, manual, status, startTime, completionTime, durationSeconds }]
fractal --json cron run my-job          # { service, job, follow }; with --follow, NDJSON log lines then the finished run
```

The `services` JSON rows surface a few fields the human table omits, so CI can discover a service's shape without cluster access to the raw `FractalService`: `serviceType` (`web`, `worker`, `cronJob`, `staticSite`, `database`), the monorepo build subdir `rootDir`, the webhook `watchPaths`, and the cron `schedule`. Commands without a `--json` implementation keep their human output.

> The CLI reads and operates existing services (including monorepo and cron ones: see `fractal cron`); it does not create them. Declare a new service's `serviceType: cronJob` + `schedule`, or its monorepo `rootDir`/`watchPaths`, in a repo-committed `fractal.yaml` or through the dashboard, then deploy it. The read commands above then expose those fields for scripting.

## Authentication

### Log in

```sh
fractal login
```

`fractal login` (also `fractal auth login`) runs the standard browser login flow: it opens your browser to an "Authorize Fractal CLI" page that names the account you are signed in to (the request always carries `prompt=consent`, so an existing browser session is never reused silently), you approve, and the CLI receives the result on a temporary `127.0.0.1` listener. It saves an access token and a refresh token, then refreshes the access token silently before it expires, so you stay logged in without signing in again. If the browser doesn't finish within 5 minutes, the login times out; run `fractal login` again.

On a machine with no browser (an SSH session, or Linux with no display), or with `--no-browser`, the CLI prints the sign-in URL instead. Open it in any browser and approve. The browser then lands on a `127.0.0.1` address that may fail to load; copy the full URL from its address bar and paste it into the terminal.

To log in as a different account than the one signed in to the browser, run `fractal login --switch-account`. It sends `prompt=login consent`, so the browser asks you to sign in again and then shows the approval page for the new account.

When the login finishes, the terminal prints `Logged in as <email>` and the selected workspace (see [Workspaces](#workspaces)).

When a session can no longer be refreshed (for example after a long time unused, or after you sign out everywhere), commands report `Session expired, run fractal login`.

### Workspaces

A browser login's token lists every workspace you belong to but names none as active, so the CLI selects one and sends its id as the `X-Fractal-Workspace` header on every API request. The API checks the id against your verified memberships.

At the end of `fractal login`:

- With one workspace, it is selected automatically.
- With several, on a terminal, the CLI shows a numbered list sorted by name, with the workspace you used last preselected.
- With several and no terminal (or with `--json`), the CLI does not prompt: it keeps the workspace you used last when it is still yours, and otherwise prints how to pick one.

```sh
fractal workspace list              # your workspaces; the current one is marked with * (--json supported)
fractal workspace use <slug-or-id>  # act in this workspace from now on (validated, then saved)
fractal workspace current           # show the workspace commands act in (--json supported)
```

The workspace is chosen in this order: the global `--workspace <slug-or-id>` flag, then `FRACTAL_WORKSPACE` (slug or id), then the saved workspace, then your only workspace when you belong to exactly one. A slug or id you are not a member of is rejected.

The header is only sent for a browser login. An API token (`ftk_...`) is bound to its workspaces when it is created and never sends it.

### Check and clear the login

- `fractal whoami` (also `fractal auth whoami`) prints who you are logged in as, the active workspace (for example `Workspace: Omni (omni)`, or how to pick one when none is selected), the credential's source, and the transport. On the `api` transport it also checks the credential against the API and reports how many projects it can see in that workspace. With `--json`, it emits the same fields (`email`, `name`, `userId`, `workspace`, `workspaceSource`, `workspaces`, `kind`, `source`, ...).
- `fractal logout` (also `fractal auth logout`) clears the saved credentials, revoking a browser session with the identity provider first. A saved API token is only removed from the machine, not revoked; revoke it with `fractal tokens revoke` or in the dashboard.

### Credential precedence

The CLI resolves its credential in this order:

1. `FRACTAL_API_TOKEN`: a Fractal API token (`ftk_...`). The recommended option for CI.
2. `FRACTAL_AUTH_TOKEN`: the older name for the same override, still honored.
3. The saved login in the config file (mode 0600 on Unix): `$XDG_CONFIG_HOME/fractal/config.toml` on Linux (usually `~/.config/fractal/config.toml`) and `~/Library/Application Support/fractal/config.toml` on macOS.

To save an API token instead of logging in through the browser, run `fractal login --token ftk_...` (or `--token -` to read it from stdin, keeping it out of shell history). The CLI checks the token against the API before saving it.

### CI and automation

Set `FRACTAL_API_TOKEN` to an API token (create one in the dashboard or with `fractal tokens create`) instead of logging in interactively. The env token takes precedence over any saved login. When it is set, `fractal login` detects it and returns immediately without opening a browser, so it is safe to call unattended; `fractal whoami` reports `source: "env"`. A typical CI step:

```sh
export FRACTAL_API_TOKEN="$FRACTAL_CI_TOKEN"
fractal --json whoami   # sanity-check the token is accepted
fractal deploy --project myproject --service my-api
```

`deploy` reads the service's namespace from the API. Pass `--namespace` too to skip that lookup, and `--env <name>` to rebuild only one environment.

## Configuration

| Variable | Purpose | Default |
| --- | --- | --- |
| `FRACTAL_API_TOKEN` | Fractal API token. Takes precedence over any saved login. | (unset) |
| `FRACTAL_AUTH_TOKEN` | Older name for the token override, used when `FRACTAL_API_TOKEN` is unset. | (unset) |
| `FRACTAL_API_URL` | Base URL of the Fractal API. Overrides `api_url` in the config file. | `https://api.fractal.omni.dev` |
| `FRACTAL_TRANSPORT` | `api` or `kube`. Overrides the config file; the `--transport` flag overrides this. | `api` |
| `FRACTAL_PROJECT` | Default project for service commands on the `api` transport. The `--project` flag overrides it. | (unset) |
| `FRACTAL_WORKSPACE` | Workspace to act in (slug or id). Overrides the saved workspace; the `--workspace` flag overrides it. See [Workspaces](#workspaces). | (saved workspace) |
| `FRACTAL_AUTH_URL` | Base URL of the identity provider used by `fractal login`. Endpoints are read from its discovery document. | `https://identity.omni.dev` |
| `FRACTAL_OAUTH_CLIENT_ID` | OAuth client id for `fractal login`, for development against a non-production identity provider. | (built in) |
| `KUBECONFIG` | Kubeconfig path used by the `kube` transport and `cluster` commands. The first entry wins when colon-separated. | `~/.kube/config` |

The config file (see [Credential precedence](#credential-precedence) for its path) can also hold `transport = "api" | "kube"` and `api_url = "..."` at the top level.

## Bring your own cluster (BYOC)

With BYOC, the Fractal operator runs in your Kubernetes cluster while Omni's control plane manages it. `fractal cluster connect` onboards a Kubernetes cluster to Fractal. It:

1. Resolves your kubeconfig (from `--kubeconfig`, then `KUBECONFIG`, then `~/.kube/config`), validates it, and sanity-pings the apiserver to confirm connectivity and report reachable nodes.
2. Mints a single-use install token from the control-plane API. This needs a credential, so run `fractal login` (or set `FRACTAL_API_TOKEN`) first; without one, `cluster connect` stops and tells you to log in.
3. Prints the `curl -H "Authorization: Bearer <token>" ... | kubectl apply -f -` command that installs the fractal-operator into the `fractal-system` namespace. The token travels in the header, never in the URL, and installs one cluster only.
4. Saves `transport = "kube"` in the CLI config, so later commands on this machine use your kubeconfig even if you also log in.

```sh
# onboard the current kubeconfig context
fractal cluster connect --name us-east-prod

# bring your own registry (the pull credential stays with you and never transits Omni)
fractal cluster connect --name us-east-prod --registry registry.example.com/myorg
```

After applying the printed manifest, verify the operator is running:

```sh
fractal cluster status
```

Related cluster commands: `fractal cluster list-tokens` and `fractal cluster revoke-token <id>`.

To point the CLI back at the hosted API on a machine that ran `cluster connect`, run `fractal cluster disconnect`. It clears the saved `transport = "kube"` (keeping your login), so commands use the hosted API again. It does not touch the cluster: workloads keep running, and it prints the command that removes the operator (`kubectl -n fractal-system delete deploy fractal-operator`). For a one-off, pass `--transport api` or set `FRACTAL_TRANSPORT=api` instead.

## Development

### Prerequisites

- [Rust](https://rustup.rs) 1.85+

### Commands

```sh
cargo build            # build
cargo run -- --help    # run
cargo test             # test
cargo clippy           # lint (pedantic + all denied)
cargo fmt              # format
```

## License

The code in this repository is licensed under Apache 2.0, &copy; [Omni LLC](https://omni.dev). See [LICENSE.md](LICENSE.md) for more information.
