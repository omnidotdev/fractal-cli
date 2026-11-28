use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use colored::Colorize;
use k8s_openapi::api::core::v1::Node;
use kube::api::ListParams;
use kube::config::{KubeConfigOptions, Kubeconfig};
use kube::{Api, Client, Config};

/// Shape of `POST /v1/clusters/install-tokens` request body. Currently
/// just the optional human-readable cluster label.
#[derive(serde::Serialize)]
struct MintTokenRequest<'a> {
    #[serde(rename = "clusterName", skip_serializing_if = "Option::is_none")]
    cluster_name: Option<&'a str>,
}

/// Shape of the successful mint response. Matches
/// `src/routes/clusters.ts` on the server side.
#[derive(serde::Deserialize)]
struct MintTokenResponse {
    /// The install endpoint. It never carries the token
    #[serde(rename = "installUrl")]
    install_url: String,
    /// The single-use install token, sent as an `Authorization: Bearer`
    /// header. Absent from an older API, whose `installUrl` embedded it
    #[serde(default)]
    token: Option<String>,
    #[serde(rename = "expiresAt")]
    expires_at: String,
    instructions: String,
}

/// Shape of one row in the list endpoint response. Mirrors the
/// `presentToken` function in `fractal-api/src/routes/clusters.ts`.
#[derive(serde::Deserialize)]
struct ListedInstallToken {
    id: String,
    #[serde(rename = "clusterName")]
    cluster_name: Option<String>,
    status: String,
    #[serde(rename = "createdAt")]
    created_at: String,
    #[serde(rename = "expiresAt")]
    expires_at: String,
}

#[derive(serde::Deserialize)]
struct ListedInstallTokensResponse {
    tokens: Vec<ListedInstallToken>,
}

/// Build a reqwest client and resolve the API URL + token, using the
/// same precedence as every other API-backed command: `FRACTAL_API_TOKEN`,
/// then `FRACTAL_AUTH_TOKEN`, then the saved login (refreshed first when
/// it is about to expire), plus the workspace header a browser login
/// sends
async fn api_session() -> Result<(String, String, reqwest::Client, Option<String>)> {
    let base = crate::api::api_url();
    let api = crate::api::ApiClient::from_env()?;
    let token = api.bearer_token().await?;
    let workspace = api.workspace_header().await?;
    let client = reqwest::Client::builder()
        .build()
        .context("failed to build HTTP client")?;
    Ok((base, token, client, workspace))
}

/// The `X-Fractal-Workspace` header for a browser login, else nothing
fn workspace_headers(workspace: Option<&str>) -> reqwest::header::HeaderMap {
    let mut headers = reqwest::header::HeaderMap::new();
    if let Some(value) = workspace.and_then(|w| reqwest::header::HeaderValue::from_str(w).ok()) {
        headers.insert(crate::workspace::WORKSPACE_HEADER, value);
    }
    headers
}

/// Mint a per-cluster install token from the Fractal API.
///
/// # Errors
///
/// Returns an error if no credential is configured, the HTTP call
/// fails, or the server returns a non-2xx status.
async fn mint_install_token(cluster_name: Option<&str>) -> Result<MintTokenResponse> {
    let (base, token, client, workspace) = api_session().await?;
    let url = format!("{}/v1/clusters/install-tokens", base.trim_end_matches('/'));
    let resp = client
        .post(&url)
        .bearer_auth(&token)
        .headers(workspace_headers(workspace.as_deref()))
        .json(&MintTokenRequest { cluster_name })
        .send()
        .await
        .with_context(|| format!("POST {url} failed"))?;

    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        anyhow::bail!(
            "mint endpoint returned {status}: {}",
            if body.is_empty() {
                "<empty body>"
            } else {
                &body
            }
        );
    }

    resp.json::<MintTokenResponse>()
        .await
        .context("install token response could not be parsed")
}

/// List the caller's install tokens. Prints a table with status,
/// cluster label, and expiry. Output matches the dashboard's Clusters
/// page shape.
///
/// # Errors
///
/// Returns an error if no credential is configured, the HTTP call
/// fails, or the server returns a non-2xx status.
pub async fn list_tokens() -> Result<()> {
    let (base, token, client, workspace) = api_session().await?;
    let url = format!("{}/v1/clusters/install-tokens", base.trim_end_matches('/'));
    let resp = client
        .get(&url)
        .bearer_auth(&token)
        .headers(workspace_headers(workspace.as_deref()))
        .send()
        .await
        .with_context(|| format!("GET {url} failed"))?;

    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        anyhow::bail!(
            "list endpoint returned {status}: {}",
            if body.is_empty() {
                "<empty body>"
            } else {
                &body
            }
        );
    }

    let parsed: ListedInstallTokensResponse = resp
        .json()
        .await
        .context("list response could not be parsed")?;

    if parsed.tokens.is_empty() {
        println!("{}", "(no install tokens issued)".dimmed());
        return Ok(());
    }

    println!(
        "{:<24}  {:<10}  {:<24}  {}",
        "CLUSTER".bold(),
        "STATUS".bold(),
        "CREATED".bold(),
        "EXPIRES".bold(),
    );
    for tok in parsed.tokens {
        let cluster = tok.cluster_name.as_deref().unwrap_or("(unnamed)");
        let status = match tok.status.as_str() {
            "active" => tok.status.green().to_string(),
            "used" => tok.status.dimmed().to_string(),
            _ => tok.status.yellow().to_string(),
        };
        println!(
            "{:<24}  {:<10}  {:<24}  {}\n  {}: {}",
            cluster.cyan(),
            status,
            tok.created_at.dimmed(),
            tok.expires_at.dimmed(),
            "id".dimmed(),
            tok.id.dimmed(),
        );
    }
    Ok(())
}

/// Revoke a previously-minted install token by id. fractal-api scopes
/// the delete to the caller's tokens; a 404 means the id wasn't yours
/// or never existed.
///
/// # Errors
///
/// Returns an error if no credential is configured, the HTTP call
/// fails, or the server returns a non-2xx status.
pub async fn revoke_token(id: &str) -> Result<()> {
    let (base, token, client, workspace) = api_session().await?;
    let url = format!(
        "{}/v1/clusters/install-tokens/{}",
        base.trim_end_matches('/'),
        urlencode_path_segment(id),
    );
    let resp = client
        .delete(&url)
        .bearer_auth(&token)
        .headers(workspace_headers(workspace.as_deref()))
        .send()
        .await
        .with_context(|| format!("DELETE {url} failed"))?;

    let status = resp.status();
    if status.as_u16() == 404 {
        anyhow::bail!("token {id} not found (it may belong to another user, or never existed)");
    }
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        anyhow::bail!(
            "revoke endpoint returned {status}: {}",
            if body.is_empty() {
                "<empty body>"
            } else {
                &body
            }
        );
    }
    println!("{} token {} revoked", "\u{2713}".green(), id.cyan());
    Ok(())
}

/// Minimal URL-path-segment escape. The install-token id is a UUID
/// per the DB column default, but defending against arbitrary input is
/// cheap and avoids surprises if the id format ever changes.
fn urlencode_path_segment(s: &str) -> String {
    use std::fmt::Write as _;

    let mut out = String::with_capacity(s.len());
    for byte in s.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => {
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out
}

/// Resolve the kubeconfig path to use.
///
/// Precedence:
///   1. Explicit `--kubeconfig` flag value
///   2. `KUBECONFIG` env var
///   3. `~/.kube/config`
///
/// The env-reading side effects live in the public wrapper; the inner
/// `resolve_kubeconfig_path_inner` is pure so tests don't need to mutate
/// process env (which is `unsafe` under edition 2024).
fn resolve_kubeconfig_path(explicit: Option<&Path>) -> Result<PathBuf> {
    let kubeconfig_env = std::env::var("KUBECONFIG").ok();
    let home_env = std::env::var("HOME").ok();
    resolve_kubeconfig_path_inner(explicit, kubeconfig_env.as_deref(), home_env.as_deref())
}

fn resolve_kubeconfig_path_inner(
    explicit: Option<&Path>,
    kubeconfig_env: Option<&str>,
    home_env: Option<&str>,
) -> Result<PathBuf> {
    if let Some(p) = explicit {
        return Ok(p.to_path_buf());
    }
    if let Some(env) = kubeconfig_env {
        if let Some(first) = env.split(':').next() {
            if !first.is_empty() {
                return Ok(PathBuf::from(first));
            }
        }
    }
    let home = home_env.context("HOME env var not set")?;
    Ok(PathBuf::from(home).join(".kube/config"))
}

/// Append the BYOC registry to a minted install URL as query params. The
/// registry is non-secret config (host + insecure flag); the pull credential is
/// customer-managed and never sent here. `/` and `:` are legal unescaped in a
/// query value and registry refs carry no `&`/`=`/`#`, so no encoding is needed.
fn install_url_with_registry(base: &str, registry: Option<&str>, insecure: bool) -> String {
    registry.map_or_else(
        || base.to_string(),
        |reg| format!("{base}?registry={reg}&registryInsecure={insecure}"),
    )
}

/// The `curl | kubectl apply` command that redeems an install token at `url`.
/// The token travels in an `Authorization` header so it never lands in a URL
/// (access logs, proxies, pasted links); without one (an older API that put it
/// in the URL) the URL is fetched as is.
fn install_command(url: &str, token: Option<&str>) -> String {
    token.map_or_else(
        || format!("curl -sSfL '{url}' | kubectl apply -f -"),
        |tok| format!("curl -sSfL -H 'Authorization: Bearer {tok}' '{url}' | kubectl apply -f -"),
    )
}

/// Mint an install token and print the install endpoint + instructions. The
/// single-use token is the only install path: there is no public static
/// bundle to fall back to.
async fn mint_and_print(
    cluster_name: Option<&str>,
    registry: Option<&str>,
    registry_insecure: bool,
) -> Result<()> {
    let minted = mint_install_token(cluster_name)
        .await
        .context("could not mint an install token")?;
    let install_url = install_url_with_registry(&minted.install_url, registry, registry_insecure);
    println!(
        "{} {}):",
        "Install endpoint (token single-use, expires".bold(),
        minted.expires_at.bold()
    );
    println!("  {}", install_url.cyan());
    println!();
    if let Some(reg) = registry {
        let host = reg.split('/').next().unwrap_or(reg);
        println!(
            "{}",
            "BYOC registry: create the pull credential first (it never transits Omni):".bold()
        );
        println!(
            "  {}",
            format!(
                "kubectl -n fractal-system create secret docker-registry \
fractal-registry-credentials --docker-server={host} --docker-username=<user> \
--docker-password=<pass>"
            )
            .dimmed()
        );
        println!();
    }
    println!("{}", "To install, run:".bold());
    if registry.is_some() {
        println!(
            "  {}",
            install_command(&install_url, minted.token.as_deref()).dimmed()
        );
    } else {
        for line in minted.instructions.lines() {
            println!("  {}", line.dimmed());
        }
    }
    println!();
    println!(
        "{} once the operator pod is Ready, run {} to verify.",
        "Then:".bold(),
        "fractal cluster status".cyan()
    );
    Ok(())
}

/// Validate cluster connectivity, then print install instructions.
///
/// Mints a single-use install token via the API (which needs a
/// credential: `fractal login` or `FRACTAL_API_TOKEN`) and prints the
/// signed URL + curl-into-kubectl command.
///
/// # Errors
///
/// Returns an error if the kubeconfig cannot be loaded, no credential is
/// configured, or the install token can't be minted. Cluster
/// introspection failures (node list) are surfaced as warnings rather
/// than hard errors so the user still gets the install URL.
pub async fn connect(
    kubeconfig: Option<PathBuf>,
    context: Option<String>,
    cluster_name: Option<String>,
    registry: Option<String>,
    registry_insecure: bool,
) -> Result<()> {
    // Fail fast: without a credential there is no install URL to print
    if crate::api::credential().is_none() {
        anyhow::bail!("{NOT_LOGGED_IN}");
    }
    let path = resolve_kubeconfig_path(kubeconfig.as_deref())?;
    if !path.exists() {
        anyhow::bail!(
            "kubeconfig not found at {} (pass --kubeconfig or set KUBECONFIG)",
            path.display()
        );
    }

    println!(
        "{} {}",
        "Loading kubeconfig:".bold(),
        path.display().to_string().dimmed()
    );

    let kc = Kubeconfig::read_from(&path)
        .with_context(|| format!("failed to parse kubeconfig at {}", path.display()))?;

    let opts = KubeConfigOptions {
        context: context.clone(),
        cluster: None,
        user: None,
    };
    let config = Config::from_custom_kubeconfig(kc.clone(), &opts)
        .await
        .context("failed to build client config from kubeconfig")?;

    let server = config.cluster_url.to_string();
    let client = Client::try_from(config).context("failed to build kube client")?;

    // Sanity-ping the apiserver. List nodes — cheap, present on every
    // cluster, and gives us a node count to show the user.
    let nodes: Api<Node> = Api::all(client.clone());
    let node_list = nodes.list(&ListParams::default().limit(20)).await;

    let active_ctx = context
        .clone()
        .or_else(|| kc.current_context.clone())
        .unwrap_or_else(|| "<none>".to_string());

    println!("{} {}", "Context:".bold(), active_ctx.cyan());
    println!("{} {}", "Apiserver:".bold(), server.cyan());

    // A BYOC machine keeps talking to its own cluster even after an API
    // login; `--transport` / `FRACTAL_TRANSPORT` still override this
    persist_kube_transport();

    match node_list {
        Ok(list) => {
            let count = list.items.len();
            let truncated = if count == 20 { "+" } else { "" };
            println!(
                "{} {} nodes reachable",
                "Connectivity:".bold(),
                format!("{count}{truncated}").green(),
            );
        }
        Err(err) => {
            println!(
                "{} {} ({})",
                "Connectivity:".bold(),
                "could not list nodes".yellow(),
                err
            );
        }
    }

    println!();

    mint_and_print(
        cluster_name.as_deref(),
        registry.as_deref(),
        registry_insecure,
    )
    .await
}

/// Error for `cluster connect` without a credential. The operator is
/// installed from a signed, single-use URL minted for your account, so
/// there is nothing to install until you log in.
const NOT_LOGGED_IN: &str = "not logged in: the operator install URL is minted for your account. \
Run `fractal login` (or set FRACTAL_API_TOKEN), then rerun `fractal cluster connect`";

/// Record `transport = "kube"` in the CLI config. Failure is a warning:
/// connecting the cluster matters more than remembering the preference.
fn persist_kube_transport() {
    let result = crate::config::Config::load().and_then(|mut cfg| {
        if cfg.transport.as_deref() == Some("kube") {
            return Ok(false);
        }
        cfg.transport = Some("kube".to_string());
        cfg.save().map(|()| true)
    });
    match result {
        Ok(true) => println!(
            "{} {}",
            "Transport:".bold(),
            "kube (saved; override with --transport or FRACTAL_TRANSPORT)".dimmed()
        ),
        Ok(false) => {}
        Err(e) => eprintln!(
            "{} could not save transport preference: {e}",
            "warning:".yellow()
        ),
    }
}

/// Inspect cluster install state.
///
/// Reports whether the fractal-operator Deployment is present and Ready
/// in the `fractal-system` namespace.
///
/// # Errors
///
/// Returns an error if the apiserver is unreachable. Missing operator is
/// reported as informational output, not an error.
pub async fn status() -> Result<()> {
    use k8s_openapi::api::apps::v1::Deployment;

    let client = Client::try_default()
        .await
        .context("failed to build kube client (is kubeconfig configured?)")?;

    let deploys: Api<Deployment> = Api::namespaced(client, "fractal-system");

    if let Some(dep) = deploys.get_opt("fractal-operator").await? {
        let status = dep.status.unwrap_or_default();
        let ready = status.ready_replicas.unwrap_or(0);
        let desired = status.replicas.unwrap_or(0);
        if ready > 0 && ready == desired {
            println!(
                "{} operator {} ({}/{} replicas ready)",
                "\u{2713}".green(),
                "Ready".green(),
                ready,
                desired,
            );
        } else {
            println!(
                "{} operator {} ({}/{} replicas ready)",
                "\u{26A0}".yellow(),
                "NotReady".yellow(),
                ready,
                desired,
            );
        }
    } else {
        println!(
            "{} no fractal-operator Deployment in {} namespace",
            "\u{2717}".red(),
            "fractal-system".bold(),
        );
        println!("  run {} to install", "fractal cluster connect".cyan());
    }

    Ok(())
}

/// Point this machine back at the hosted API and explain how to remove
/// the operator.
///
/// Clears the `transport` saved by `cluster connect`, so commands fall
/// back to the default (`api` when logged in). It does not touch the
/// cluster: the operator and its workloads keep running until you
/// delete them, and the printed `kubectl` command does that.
///
/// # Errors
///
/// Returns an error if the config file can't be read or written.
pub fn disconnect() -> Result<()> {
    let path = crate::config::config_path()?;
    match clear_saved_transport(&path)? {
        Some(previous) => println!(
            "{} cleared the saved {} transport ({}); commands now default to {} when you are logged in",
            "\u{2713}".green(),
            previous.cyan(),
            path.display().to_string().dimmed(),
            "api".cyan(),
        ),
        None => println!(
            "{} no saved transport to clear; commands already use the default",
            "\u{2713}".green(),
        ),
    }
    println!();
    println!("Workloads on this cluster keep running. To remove the operator, run:");
    println!(
        "  {}",
        "kubectl -n fractal-system delete deploy fractal-operator".cyan(),
    );
    Ok(())
}

/// Remove the saved `transport` from the config at `path`, keeping the
/// login and API URL. Returns the value it cleared, if any; a missing
/// config file is left alone.
fn clear_saved_transport(path: &Path) -> Result<Option<String>> {
    let mut cfg = crate::config::Config::load_from(path)?;
    let previous = cfg.transport.take();
    if previous.is_some() {
        cfg.save_to(path)?;
    }
    Ok(previous)
}

#[cfg(test)]
mod tests {
    use super::{
        NOT_LOGGED_IN, clear_saved_transport, install_command, install_url_with_registry,
        resolve_kubeconfig_path_inner,
    };
    use crate::config::{AuthConfig, Config};
    use std::path::PathBuf;

    #[test]
    fn disconnect_clears_saved_kube_transport_and_keeps_login() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        Config {
            transport: Some("kube".to_string()),
            api_url: Some("https://api.example.test".to_string()),
            auth: AuthConfig {
                access_token: Some("at".to_string()),
                ..AuthConfig::default()
            },
            ..Config::default()
        }
        .save_to(&path)
        .unwrap();

        assert_eq!(
            clear_saved_transport(&path).unwrap().as_deref(),
            Some("kube")
        );
        let back = Config::load_from(&path).unwrap();
        assert!(back.transport.is_none());
        assert_eq!(back.api_url.as_deref(), Some("https://api.example.test"));
        assert_eq!(back.auth.access_token.as_deref(), Some("at"));
        assert!(
            !std::fs::read_to_string(&path)
                .unwrap()
                .contains("transport")
        );

        // A second disconnect is a no-op
        assert!(clear_saved_transport(&path).unwrap().is_none());
    }

    #[test]
    fn disconnect_without_a_config_file_creates_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("absent.toml");
        assert!(clear_saved_transport(&path).unwrap().is_none());
        assert!(!path.exists());
    }

    #[test]
    fn not_logged_in_points_at_login_not_a_static_bundle() {
        assert!(NOT_LOGGED_IN.contains("fractal login"));
        assert!(NOT_LOGGED_IN.contains("fractal cluster connect"));
        assert!(!NOT_LOGGED_IN.contains("http"));
    }

    #[test]
    fn install_url_without_registry_is_unchanged() {
        assert_eq!(
            install_url_with_registry("https://api/v1/install/tok", None, false),
            "https://api/v1/install/tok"
        );
    }

    #[test]
    fn install_url_appends_registry_and_insecure() {
        assert_eq!(
            install_url_with_registry(
                "https://api/v1/install/tok",
                Some("registry.example.com/myorg"),
                false
            ),
            "https://api/v1/install/tok?registry=registry.example.com/myorg&registryInsecure=false"
        );
        assert_eq!(
            install_url_with_registry("https://api/v1/install/tok", Some("r.io/o"), true),
            "https://api/v1/install/tok?registry=r.io/o&registryInsecure=true"
        );
    }

    #[test]
    fn install_command_sends_the_token_in_a_header_not_the_url() {
        let cmd = install_command(
            "https://api/v1/install?registry=r.io/o&registryInsecure=false",
            Some("tok123"),
        );
        assert_eq!(
            cmd,
            "curl -sSfL -H 'Authorization: Bearer tok123' \
'https://api/v1/install?registry=r.io/o&registryInsecure=false' | kubectl apply -f -"
        );
    }

    #[test]
    fn install_command_without_a_token_fetches_the_url_as_is() {
        assert_eq!(
            install_command("https://api/v1/install/tok", None),
            "curl -sSfL 'https://api/v1/install/tok' | kubectl apply -f -"
        );
    }

    #[test]
    fn mint_response_reads_the_token_and_tolerates_its_absence() {
        let with: super::MintTokenResponse = serde_json::from_str(
            r#"{"installUrl":"https://api/v1/install","token":"t","expiresAt":"x","instructions":"i"}"#,
        )
        .unwrap();
        assert_eq!(with.token.as_deref(), Some("t"));
        let without: super::MintTokenResponse = serde_json::from_str(
            r#"{"installUrl":"https://api/v1/install/t","expiresAt":"x","instructions":"i"}"#,
        )
        .unwrap();
        assert!(without.token.is_none());
    }

    #[test]
    fn explicit_path_wins() {
        let explicit = PathBuf::from("/tmp/custom-kubeconfig");
        let resolved =
            resolve_kubeconfig_path_inner(Some(&explicit), Some("/tmp/from-env"), Some("/home/u"))
                .unwrap();
        assert_eq!(resolved, explicit);
    }

    #[test]
    fn env_var_used_when_no_explicit_path() {
        let resolved =
            resolve_kubeconfig_path_inner(None, Some("/tmp/from-env"), Some("/home/u")).unwrap();
        assert_eq!(resolved, PathBuf::from("/tmp/from-env"));
    }

    #[test]
    fn first_kubeconfig_entry_wins_when_colon_separated() {
        let resolved =
            resolve_kubeconfig_path_inner(None, Some("/tmp/primary:/tmp/secondary"), Some("/h"))
                .unwrap();
        assert_eq!(resolved, PathBuf::from("/tmp/primary"));
    }

    #[test]
    fn empty_kubeconfig_entry_falls_through_to_home() {
        let resolved = resolve_kubeconfig_path_inner(None, Some(":"), Some("/home/u")).unwrap();
        assert_eq!(resolved, PathBuf::from("/home/u/.kube/config"));
    }

    #[test]
    fn home_used_when_no_env_set() {
        let resolved = resolve_kubeconfig_path_inner(None, None, Some("/home/u")).unwrap();
        assert_eq!(resolved, PathBuf::from("/home/u/.kube/config"));
    }

    #[test]
    fn missing_home_is_an_error() {
        let err = resolve_kubeconfig_path_inner(None, None, None).unwrap_err();
        assert!(err.to_string().contains("HOME"));
    }
}
