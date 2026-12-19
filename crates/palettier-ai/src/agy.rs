//! Google Antigravity CLI (`agy`) as a [`ChatEngine`].
//!
//! Each request runs `agy` once in print mode, inside a private temporary folder that holds the
//! attached images: the agent reads them with its own file tools. Structured answers use
//! `--json-schema`, and the reply is taken from the JSON envelope printed by
//! `--output-format json`. Authentication is the user's own `agy` login: no API key here.

use crate::engine::{ChatEngine, ImageAttachment, ModelOption};
use crate::settings::AiSettings;
use async_trait::async_trait;
use palettier_domain::error::{DomainError, DomainResult};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::process::Command;

/// Time `agy` may spend on one answer (reading images makes it an agentic turn).
const PRINT_TIMEOUT_SECS: u64 = 300;

/// Chat engine backed by the `agy` command-line agent.
pub struct AgyEngine {
    settings: AiSettings,
}

impl AgyEngine {
    pub fn new(settings: AiSettings) -> Self {
        Self { settings }
    }
}

#[async_trait]
impl ChatEngine for AgyEngine {
    async fn complete(
        &self,
        system: &str,
        user: &str,
        images: &[ImageAttachment],
        schema: Option<&Value>,
    ) -> DomainResult<String> {
        let program = resolve_command(&self.settings.validated_base_url()?);
        let workdir = Workdir::create()?;
        let mut files = Vec::with_capacity(images.len());
        for (i, image) in images.iter().enumerate() {
            let name = format!("image-{}.{}", i + 1, extension_for(&image.mime_type));
            tokio::fs::write(workdir.path().join(&name), &image.bytes)
                .await
                .map_err(|e| DomainError::Service(format!("agy : image non écrite ({e})")))?;
            files.push(name);
        }

        let mut cmd = Command::new(&program);
        cmd.current_dir(workdir.path())
            .arg("--output-format")
            .arg("json")
            .arg("--print-timeout")
            .arg(format!("{PRINT_TIMEOUT_SECS}s"))
            .arg("--sandbox")
            .arg("--disable-slash-commands");
        let model = self.settings.model.trim();
        if !model.is_empty() {
            cmd.arg("--model").arg(model);
        }
        if let Some(schema) = schema {
            cmd.arg("--json-schema").arg(schema.to_string());
        }
        // `--print=<prompt>` keeps a prompt that starts with '-' from being read as a flag.
        cmd.arg(format!("--print={}", build_prompt(system, user, &files)))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let run = tokio::time::timeout(Duration::from_secs(PRINT_TIMEOUT_SECS + 30), cmd.output());
        let output = run
            .await
            .map_err(|_| DomainError::Service("agy : délai de réponse dépassé.".to_string()))?
            .map_err(|e| {
                DomainError::Service(format!(
                    "agy introuvable ou non exécutable ({}) : {e}",
                    program.display()
                ))
            })?;

        let stdout = String::from_utf8_lossy(&output.stdout);
        match parse_output(&stdout) {
            Ok(answer) => Ok(answer),
            Err(e) if output.status.success() => Err(e),
            Err(_) => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let detail = stderr.trim().lines().last().unwrap_or("").trim();
                Err(DomainError::Service(format!(
                    "agy a échoué ({}) : {detail}",
                    output.status
                )))
            }
        }
    }
}

/// Models offered by `agy models` (`id<TAB>label` per line).
pub async fn list_models(settings: &AiSettings) -> DomainResult<Vec<ModelOption>> {
    let program = resolve_command(&settings.validated_base_url()?);
    let output = tokio::time::timeout(
        Duration::from_secs(60),
        Command::new(&program)
            .arg("models")
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| DomainError::Service("agy models : délai dépassé.".to_string()))?
    .map_err(|e| DomainError::Service(format!("agy introuvable ({}) : {e}", program.display())))?;
    if !output.status.success() {
        return Err(DomainError::Service(format!(
            "agy models a échoué : {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(parse_models(&String::from_utf8_lossy(&output.stdout)))
}

fn parse_models(stdout: &str) -> Vec<ModelOption> {
    stdout
        .lines()
        .filter_map(|line| {
            let (id, label) = line.split_once('\t')?;
            let id = id.trim();
            (!id.is_empty() && !id.contains(' ')).then(|| ModelOption::new(id, label.trim()))
        })
        .collect()
}

fn build_prompt(system: &str, user: &str, files: &[String]) -> String {
    let mut prompt = String::new();
    if !system.trim().is_empty() {
        prompt.push_str(system.trim());
        prompt.push_str("\n\n---\n\n");
    }
    prompt.push_str(user.trim());
    if !files.is_empty() {
        let list: Vec<String> = files.iter().map(|f| format!("./{f}")).collect();
        prompt.push_str(&format!(
            "\n\n---\nAttached images, in this order (current folder): {}. Look at each of them \
             with your image/file viewing tool before answering.",
            list.join(", ")
        ));
    }
    prompt.push_str(
        "\nDo not create or modify files and do not run commands: answer directly from what you see.",
    );
    prompt
}

/// Extracts the answer from the JSON envelope of `agy --output-format json`.
fn parse_output(stdout: &str) -> DomainResult<String> {
    let envelope = std::iter::once(stdout.trim())
        .chain(stdout.lines().rev().map(str::trim))
        .filter(|l| l.starts_with('{'))
        .find_map(|l| serde_json::from_str::<Value>(l).ok())
        .ok_or_else(|| DomainError::Service("agy : réponse illisible.".to_string()))?;

    let status = envelope.get("status").and_then(Value::as_str).unwrap_or("");
    if status != "SUCCESS" {
        let detail = envelope
            .get("error")
            .or_else(|| envelope.get("response"))
            .map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()))
            .unwrap_or_default();
        return Err(DomainError::Service(format!("agy ({status}) : {}", detail.trim())));
    }
    if let Some(structured) = envelope.get("structured_output").filter(|v| !v.is_null()) {
        return Ok(structured.to_string());
    }
    let text = envelope.get("response").and_then(Value::as_str).unwrap_or("").trim();
    if text.is_empty() {
        return Err(DomainError::Service("agy a répondu, mais sans contenu.".to_string()));
    }
    Ok(text.to_string())
}

fn extension_for(mime: &str) -> &'static str {
    match mime {
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        _ => "jpg",
    }
}

/// Resolves the `agy` command. A desktop app started from the Finder does not inherit the shell
/// `PATH`, so the usual install folders are searched too.
fn resolve_command(command: &str) -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if let Some(rest) = command.strip_prefix("~/")
        && let Some(home) = &home
    {
        return home.join(rest);
    }
    if command.contains(std::path::MAIN_SEPARATOR) || command.contains('/') {
        return PathBuf::from(command);
    }
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if let Some(home) = &home {
        dirs.push(home.join(".local/bin"));
    }
    dirs.push(PathBuf::from("/opt/homebrew/bin"));
    dirs.push(PathBuf::from("/usr/local/bin"));
    let names = [command.to_string(), format!("{command}.exe")];
    dirs.iter()
        .flat_map(|d| names.iter().map(move |n| d.join(n)))
        .find(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from(command))
}

/// A private temporary folder removed when the request ends.
struct Workdir(PathBuf);

impl Workdir {
    fn create() -> DomainResult<Self> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        let dir = std::env::temp_dir().join(format!(
            "palettier-agy-{}-{nanos}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir)
            .map_err(|e| DomainError::Service(format!("agy : dossier temporaire impossible ({e})")))?;
        Ok(Self(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Workdir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structured_output_wins_over_the_text_reply() {
        let out = r#"{"status":"SUCCESS","response":"{\"a\":1}\n","structured_output":{"a":2}}"#;
        assert_eq!(parse_output(out).unwrap(), r#"{"a":2}"#);
    }

    #[test]
    fn the_text_reply_is_used_without_a_schema() {
        let out = "log line\n{\"status\":\"SUCCESS\",\"response\":\"  bleu \\n\"}\n";
        assert_eq!(parse_output(out).unwrap(), "bleu");
    }

    #[test]
    fn a_failed_turn_is_a_service_error() {
        let out = r#"{"status":"ERROR","error":"quota exceeded"}"#;
        let err = parse_output(out).unwrap_err();
        assert!(matches!(&err, DomainError::Service(m) if m.contains("quota exceeded")), "{err:?}");
        assert!(parse_output("not json").is_err());
    }

    #[test]
    fn models_are_read_from_the_tab_separated_listing() {
        let models = parse_models(
            "Fetching available models...\ngemini-4-carbon-low\tGemini Carbon (Low)\nclaude-opus-5-5-high\tClaude Opus 5.5 (High)\n",
        );
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["gemini-4-carbon-low", "claude-opus-5-5-high"]);
    }

    #[test]
    fn the_prompt_lists_the_attached_images() {
        let prompt = build_prompt("Tu es peintre.", "Analyse.", &["image-1.jpg".into()]);
        assert!(prompt.starts_with("Tu es peintre."));
        assert!(prompt.contains("./image-1.jpg"));
        assert!(!build_prompt("", "x", &[]).contains("Attached images"));
    }

    #[test]
    fn the_workdir_is_removed_after_use() {
        let dir = Workdir::create().unwrap();
        let path = dir.path().to_path_buf();
        std::fs::write(path.join("f"), b"x").unwrap();
        drop(dir);
        assert!(!path.exists());
    }
}
