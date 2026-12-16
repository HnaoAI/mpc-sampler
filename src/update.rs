//! Mise à jour automatique depuis les versions publiées sur GitHub.
//!
//! Au démarrage, l'application lit la dernière version publiée (API GitHub) et la compare
//! à la sienne. Si elle est plus récente, l'utilisateur peut l'installer : l'archive
//! `MPC-Sampler-mac.zip` est téléchargée avec `curl`, décompressée avec `ditto`, puis
//! remplace « MPC Sampler.app » sur place avant de relancer l'application.
//!
//! `curl` et `ditto` ne posent pas l'attribut de quarantaine : la nouvelle version
//! s'ouvre donc sans le blocage Gatekeeper (« Ouvrir quand même ») du premier lancement.
//! On retire quand même cet attribut par sécurité.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

use anyhow::{bail, Context, Result};
use eframe::egui;

/// Version de cette application (numéro écrit par la publication automatique).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const REPO: &str = "HnaoAI/mpc-sampler";
/// Archive de l'application dans chaque version publiée.
const ASSET_NAME: &str = "MPC-Sampler-mac.zip";

/// Une version publiée sur GitHub.
#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub page: String,
    pub zip_url: Option<String>,
}

#[derive(Clone, Debug)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading(Release),
    /// La nouvelle version est installée : il reste à relancer.
    Installed(String),
    Failed(String),
}

/// État partagé entre l'interface et le fil de mise à jour.
#[derive(Clone)]
pub struct Updater {
    state: Arc<Mutex<UpdateState>>,
}

impl Default for Updater {
    fn default() -> Self {
        Self {
            state: Arc::new(Mutex::new(UpdateState::Idle)),
        }
    }
}

impl Updater {
    pub fn state(&self) -> UpdateState {
        self.state.lock().unwrap().clone()
    }

    fn set(&self, s: UpdateState, ctx: &egui::Context) {
        *self.state.lock().unwrap() = s;
        ctx.request_repaint();
    }

    /// Cherche une nouvelle version en arrière-plan.
    pub fn check(&self, ctx: &egui::Context) {
        if matches!(
            self.state(),
            UpdateState::Checking | UpdateState::Downloading(_)
        ) {
            return;
        }
        self.set(UpdateState::Checking, ctx);
        let me = self.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let s = match fetch_latest() {
                Ok(r) if is_newer(&r.version, VERSION) => UpdateState::Available(r),
                Ok(_) => UpdateState::UpToDate,
                Err(e) => UpdateState::Failed(format!("{e:#}")),
            };
            me.set(s, &ctx);
        });
    }

    /// Télécharge et installe `release` à la place de l'application en cours.
    pub fn install(&self, release: Release, ctx: &egui::Context) {
        self.set(UpdateState::Downloading(release.clone()), ctx);
        let me = self.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let s = match install(&release) {
                Ok(()) => UpdateState::Installed(release.version),
                Err(e) => UpdateState::Failed(format!("{e:#}")),
            };
            me.set(s, &ctx);
        });
    }

    pub fn dismiss(&self) {
        *self.state.lock().unwrap() = UpdateState::Idle;
    }
}

/// Lit la dernière version publiée.
pub fn fetch_latest() -> Result<Release> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let out = Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            "15",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "User-Agent: mpc-sampler-updater",
            &url,
        ])
        .output()
        .context("curl introuvable")?;
    if !out.status.success() {
        bail!("pas de connexion à GitHub");
    }
    parse_release(&out.stdout)
}

fn parse_release(json: &[u8]) -> Result<Release> {
    let v: serde_json::Value = serde_json::from_slice(json).context("réponse GitHub illisible")?;
    let tag = v["tag_name"].as_str().context("version sans numéro")?;
    let zip_url = v["assets"].as_array().and_then(|a| {
        a.iter()
            .find(|x| x["name"].as_str() == Some(ASSET_NAME))
            .and_then(|x| x["browser_download_url"].as_str())
            .map(str::to_owned)
    });
    Ok(Release {
        version: tag.trim_start_matches('v').to_owned(),
        notes: clean_notes(v["body"].as_str().unwrap_or("")),
        page: v["html_url"].as_str().unwrap_or("").to_owned(),
        zip_url,
    })
}

/// Notes générées par GitHub, rendues lisibles : sans titres Markdown, auteurs ni liens.
fn clean_notes(body: &str) -> String {
    body.lines()
        .filter(|l| !l.contains("Full Changelog") && !l.trim().is_empty())
        .map(|l| {
            let l = l.trim_start_matches('#').trim();
            if l.eq_ignore_ascii_case("What's Changed") {
                return "Nouveautés :".to_owned();
            }
            let l = l.split(" by @").next().unwrap_or(l);
            match l.strip_prefix("* ") {
                Some(item) => format!("• {item}"),
                None => l.to_owned(),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_version(v: &str) -> Vec<u64> {
    v.trim_start_matches('v')
        .split(['.', '-', '+'])
        .map_while(|p| p.parse().ok())
        .collect()
}

/// `candidate` est-elle plus récente que `current` ?
pub fn is_newer(candidate: &str, current: &str) -> bool {
    let (a, b) = (parse_version(candidate), parse_version(current));
    let n = a.len().max(b.len());
    let pad = |v: &Vec<u64>, i: usize| v.get(i).copied().unwrap_or(0);
    (0..n)
        .map(|i| pad(&a, i).cmp(&pad(&b, i)))
        .find(|o| o.is_ne())
        .is_some_and(|o| o.is_gt())
}

/// Dossier « MPC Sampler.app » de l'application en cours, si elle tourne depuis un .app.
pub fn current_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let bundle = exe.parent()?.parent()?.parent()?.to_path_buf();
    (bundle.extension()? == "app").then_some(bundle)
}

/// Peut-on remplacer l'application sur place ?
pub fn can_install() -> std::result::Result<PathBuf, &'static str> {
    if !cfg!(target_os = "macos") {
        return Err("la mise à jour automatique n'existe que sur Mac");
    }
    let bundle =
        current_bundle().ok_or("l'application ne tourne pas depuis « MPC Sampler.app »")?;
    if bundle.to_string_lossy().contains("AppTranslocation") {
        return Err("glisse d'abord MPC Sampler dans le dossier Applications, puis relance-le");
    }
    Ok(bundle)
}

fn run(cmd: &mut Command, what: &str) -> Result<()> {
    let st = cmd
        .status()
        .with_context(|| format!("{what} : commande introuvable"))?;
    if !st.success() {
        bail!("{what} a échoué");
    }
    Ok(())
}

fn install(release: &Release) -> Result<()> {
    let bundle = can_install().map_err(|e| anyhow::anyhow!(e))?;
    let url = release
        .zip_url
        .as_deref()
        .context("cette version n'a pas d'archive pour Mac")?;
    let parent = bundle
        .parent()
        .context("dossier de l'application introuvable")?;
    // Dossier de travail sur le même disque que l'application, pour pouvoir la remplacer
    // par un simple renommage.
    let work = parent.join(format!(".mpc-sampler-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work)
        .with_context(|| format!("impossible d'écrire dans {}", parent.display()))?;
    let result = (|| -> Result<()> {
        let zip = work.join(ASSET_NAME);
        run(
            Command::new("curl")
                .args(["-fsSL", "--max-time", "600", "-o"])
                .arg(&zip)
                .arg(url),
            "le téléchargement",
        )?;
        let unpacked = work.join("unpacked");
        run(
            Command::new("ditto")
                .arg("-x")
                .arg("-k")
                .arg(&zip)
                .arg(&unpacked),
            "la décompression",
        )?;
        let new_app = find_app(&unpacked).context("archive sans application")?;
        // Pas de quarantaine : la nouvelle version s'ouvre sans l'alerte Gatekeeper.
        let _ = Command::new("xattr")
            .args(["-dr", "com.apple.quarantine"])
            .arg(&new_app)
            .status();
        let old = work.join("ancienne.app");
        std::fs::rename(&bundle, &old).context("impossible de déplacer l'ancienne version")?;
        if let Err(e) = std::fs::rename(&new_app, &bundle) {
            let _ = std::fs::rename(&old, &bundle);
            return Err(e).context("impossible d'installer la nouvelle version");
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

fn find_app(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "app"))
}

/// Relance l'application (une fois ce processus terminé) ; l'appelant ferme ensuite la fenêtre.
pub fn relaunch() -> Result<()> {
    let bundle = current_bundle().context("application introuvable")?;
    let script = format!(
        "while kill -0 {} 2>/dev/null; do sleep 0.2; done; open \"$0\"",
        std::process::id()
    );
    Command::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .arg(&bundle)
        .spawn()
        .context("relance impossible")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_versions() {
        assert!(is_newer("0.1.1", "0.1.0"));
        assert!(is_newer("v0.2.0", "0.1.9"));
        assert!(is_newer("0.1.10", "0.1.9"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("v0.1.0", "0.1.3"));
    }

    #[test]
    fn reads_github_release() {
        let json = br#"{"tag_name":"v0.1.4","body":"Notes","html_url":"https://github.com/x",
            "assets":[{"name":"MPC-Sampler-0.1.4.dmg","browser_download_url":"https://a/dmg"},
                      {"name":"MPC-Sampler-mac.zip","browser_download_url":"https://a/zip"}]}"#;
        let r = parse_release(json).unwrap();
        assert_eq!(r.version, "0.1.4");
        assert_eq!(r.zip_url.as_deref(), Some("https://a/zip"));
        let notes = clean_notes("## What's Changed\n* Molette by @HnaoAI in https://x/pull/7\n\n\n**Full Changelog**: https://x");
        assert_eq!(notes, "Nouveautés :\n• Molette");
    }
}
