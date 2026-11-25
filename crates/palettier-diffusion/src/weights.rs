use hf_hub::HFClient;
use hf_hub::progress::{DownloadEvent, Progress, ProgressEvent, ProgressHandler};
use palettier_domain::error::{DomainError, DomainResult};
use palettier_domain::i18n::Locale;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NativeModelPreset {
    #[default]
    FluxKontextQ4,
    FluxKontextQ8,
}

impl NativeModelPreset {
    pub const ALL: [Self; 2] = [Self::FluxKontextQ4, Self::FluxKontextQ8];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::FluxKontextQ4 => "FLUX_KONTEXT_Q4",
            Self::FluxKontextQ8 => "FLUX_KONTEXT_Q8",
        }
    }

    pub fn label(self, locale: Locale) -> &'static str {
        match (self, locale) {
            (Self::FluxKontextQ4, Locale::Fr) => "FLUX.1-Kontext Q4_K_M (~10 Go · Mac 24–32 Go)",
            (Self::FluxKontextQ4, Locale::En) => "FLUX.1-Kontext Q4_K_M (~10 GB · 24–32 GB Mac)",
            (Self::FluxKontextQ8, Locale::Fr) => "FLUX.1-Kontext Q8_0 (~16 Go · Mac 32 Go)",
            (Self::FluxKontextQ8, Locale::En) => "FLUX.1-Kontext Q8_0 (~16 GB · 32 GB Mac)",
        }
    }

    pub fn specs(self) -> Vec<WeightSpec> {
        let (dit_file, dit_size) = match self {
            Self::FluxKontextQ4 => ("flux1-kontext-dev-Q4_K_M.gguf", "6.8 Go"),
            Self::FluxKontextQ8 => ("flux1-kontext-dev-Q8_0.gguf", "12.7 Go"),
        };
        let (t5_file, t5_size) = match self {
            Self::FluxKontextQ4 => ("t5-v1_1-xxl-encoder-Q4_K_M.gguf", "2.9 Go"),
            Self::FluxKontextQ8 => ("t5-v1_1-xxl-encoder-Q8_0.gguf", "5.1 Go"),
        };
        vec![
            WeightSpec {
                role: WeightRole::Dit,
                local_name: dit_file,
                repo_owner: "QuantStack",
                repo_name: "FLUX.1-Kontext-dev-GGUF",
                remote_path: dit_file,
                size_hint: dit_size,
            },
            WeightSpec {
                role: WeightRole::Vae,
                local_name: "ae.safetensors",
                repo_owner: "Comfy-Org",
                repo_name: "Lumina_Image_2.0_Repackaged",
                remote_path: "split_files/vae/ae.safetensors",
                size_hint: "335 Mo",
            },
            WeightSpec {
                role: WeightRole::ClipWeights,
                local_name: "clip_l.safetensors",
                repo_owner: "comfyanonymous",
                repo_name: "flux_text_encoders",
                remote_path: "clip_l.safetensors",
                size_hint: "246 Mo",
            },
            WeightSpec {
                role: WeightRole::ClipTokenizer,
                local_name: "clip_tokenizer.json",
                repo_owner: "openai",
                repo_name: "clip-vit-large-patch14",
                remote_path: "tokenizer.json",
                size_hint: "2.2 Mo",
            },
            WeightSpec {
                role: WeightRole::T5Weights,
                local_name: t5_file,
                repo_owner: "city96",
                repo_name: "t5-v1_1-xxl-encoder-gguf",
                remote_path: t5_file,
                size_hint: t5_size,
            },
            WeightSpec {
                role: WeightRole::T5Tokenizer,
                local_name: "t5_tokenizer.json",
                repo_owner: "google-t5",
                repo_name: "t5-base",
                remote_path: "tokenizer.json",
                size_hint: "1.4 Mo",
            },
        ]
    }
}

impl FromStr for NativeModelPreset {
    type Err = DomainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim() {
            "FLUX_KONTEXT_Q4" => Ok(Self::FluxKontextQ4),
            "FLUX_KONTEXT_Q8" => Ok(Self::FluxKontextQ8),
            other => Err(DomainError::InvalidArgument(format!(
                "Profil de modèle natif inconnu: {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeightRole {
    Dit,
    Vae,
    ClipWeights,
    ClipTokenizer,
    T5Weights,
    T5Tokenizer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeightSpec {
    pub role: WeightRole,
    pub local_name: &'static str,
    pub repo_owner: &'static str,
    pub repo_name: &'static str,
    pub remote_path: &'static str,
    pub size_hint: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedWeights {
    pub dit: PathBuf,
    pub vae: PathBuf,
    pub clip_weights: PathBuf,
    pub clip_tokenizer: PathBuf,
    pub t5_weights: PathBuf,
    pub t5_tokenizer: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeightFileStatus {
    pub spec: WeightSpec,
    pub local_path: PathBuf,
    pub present: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetWeightStatus {
    pub preset: NativeModelPreset,
    pub dir: PathBuf,
    pub files: Vec<WeightFileStatus>,
}

impl PresetWeightStatus {
    pub fn all_present(&self) -> bool {
        self.files.iter().all(|f| f.present)
    }

    pub fn missing_names(&self) -> Vec<&'static str> {
        self.files
            .iter()
            .filter(|f| !f.present)
            .map(|f| f.spec.local_name)
            .collect()
    }
}

pub fn default_models_dir() -> PathBuf {
    dirs::cache_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("palettier")
        .join("models")
}

pub fn effective_models_dir(configured: &str) -> PathBuf {
    let trimmed = configured.trim();
    if trimmed.is_empty() {
        default_models_dir()
    } else {
        PathBuf::from(trimmed)
    }
}

pub fn inspect_preset_weights(models_dir: &Path, preset: NativeModelPreset) -> PresetWeightStatus {
    let files = preset
        .specs()
        .into_iter()
        .map(|spec| {
            let direct = models_dir.join(spec.local_name);
            let alt = models_dir.join(spec.remote_path);
            let chosen = if direct.is_file() {
                direct
            } else if alt.is_file() {
                alt
            } else {
                direct
            };
            let present = chosen.is_file()
                && chosen.metadata().map(|m| m.len() > 1024).unwrap_or(false);
            WeightFileStatus {
                spec,
                local_path: chosen,
                present,
            }
        })
        .collect();

    PresetWeightStatus {
        preset,
        dir: models_dir.to_path_buf(),
        files,
    }
}

pub fn resolve_weights(models_dir: &Path, preset: NativeModelPreset) -> DomainResult<ResolvedWeights> {
    let status = inspect_preset_weights(models_dir, preset);
    if !status.all_present() {
        let missing = status.missing_names().join(", ");
        return Err(DomainError::InvalidArgument(format!(
            "Poids manquants dans {} : {missing}. Téléchargez-les depuis Paramètres → Moteur Rust natif.",
            models_dir.display()
        )));
    }
    let find = |role: WeightRole| -> DomainResult<PathBuf> {
        status
            .files
            .iter()
            .find(|f| f.spec.role == role)
            .map(|f| f.local_path.clone())
            .ok_or_else(|| DomainError::Service("Rôle de fichier poids manquant".to_string()))
    };
    Ok(ResolvedWeights {
        dit: find(WeightRole::Dit)?,
        vae: find(WeightRole::Vae)?,
        clip_weights: find(WeightRole::ClipWeights)?,
        clip_tokenizer: find(WeightRole::ClipTokenizer)?,
        t5_weights: find(WeightRole::T5Weights)?,
        t5_tokenizer: find(WeightRole::T5Tokenizer)?,
    })
}

/// Live progress update emitted while downloading HuggingFace weights.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WeightDownloadProgress {
    pub file_name: String,
    pub file_index: usize,
    pub total_files: usize,
    pub bytes_completed: u64,
    pub total_bytes: Option<u64>,
    pub pct: Option<u8>,
    pub message: String,
}

struct HfWatchProgress {
    tx: tokio::sync::watch::Sender<WeightDownloadProgress>,
    file_name: String,
    file_index: usize,
    total_files: usize,
}

impl HfWatchProgress {
    fn compute_pct(&self, bytes_completed: u64, total_bytes: Option<u64>) -> u8 {
        let total_f = self.total_files.max(1) as f64;
        let base = self.file_index.saturating_sub(1) as f64;
        let file_frac = match total_bytes {
            Some(tot) if tot > 0 => (bytes_completed as f64 / tot as f64).clamp(0.0, 1.0),
            _ => 0.0,
        };
        (((base + file_frac) / total_f) * 100.0).round().clamp(0.0, 99.0) as u8
    }

    fn emit(&self, bytes_completed: u64, total_bytes: Option<u64>) {
        let mb_done = bytes_completed as f64 / (1024.0 * 1024.0);
        let size_text = match total_bytes {
            Some(tot) if tot > 0 => {
                let mb_tot = tot as f64 / (1024.0 * 1024.0);
                format!("{mb_done:.0} / {mb_tot:.0} Mo")
            }
            _ => format!("{mb_done:.0} Mo"),
        };
        let pct = self.compute_pct(bytes_completed, total_bytes);
        let message = format!(
            "({}/{}) {} — {size_text}",
            self.file_index, self.total_files, self.file_name
        );
        let _ = self.tx.send(WeightDownloadProgress {
            file_name: self.file_name.clone(),
            file_index: self.file_index,
            total_files: self.total_files,
            bytes_completed,
            total_bytes,
            pct: Some(pct),
            message,
        });
    }
}

impl ProgressHandler for HfWatchProgress {
    fn on_progress(&self, event: &ProgressEvent) {
        if let ProgressEvent::Download(ev) = event {
            match ev {
                DownloadEvent::Start { total_bytes, .. } => {
                    self.emit(0, (*total_bytes > 0).then_some(*total_bytes));
                }
                DownloadEvent::AggregateProgress {
                    bytes_completed,
                    total_bytes,
                    ..
                } => {
                    self.emit(*bytes_completed, (*total_bytes > 0).then_some(*total_bytes));
                }
                DownloadEvent::Progress { files } => {
                    if let Some(first) = files.first() {
                        self.emit(
                            first.bytes_completed,
                            (first.total_bytes > 0).then_some(first.total_bytes),
                        );
                    }
                }
                DownloadEvent::Complete => {
                    let pct = (((self.file_index as f64) / self.total_files.max(1) as f64) * 100.0)
                        .round()
                        .clamp(0.0, 100.0) as u8;
                    let _ = self.tx.send(WeightDownloadProgress {
                        file_name: self.file_name.clone(),
                        file_index: self.file_index,
                        total_files: self.total_files,
                        bytes_completed: 0,
                        total_bytes: None,
                        pct: Some(pct),
                        message: format!(
                            "({}/{}) {} — finalisation…",
                            self.file_index, self.total_files, self.file_name
                        ),
                    });
                }
            }
        }
    }
}

/// Downloads missing weights for `preset` into `models_dir` using `hf-hub`.
pub async fn download_preset_weights(
    models_dir: &Path,
    preset: NativeModelPreset,
    hf_token: Option<&str>,
) -> DomainResult<PresetWeightStatus> {
    download_preset_weights_with_progress(models_dir, preset, hf_token, None).await
}

/// Downloads missing weights for `preset` into `models_dir`, streaming progress over `progress_tx`.
pub async fn download_preset_weights_with_progress(
    models_dir: &Path,
    preset: NativeModelPreset,
    hf_token: Option<&str>,
    progress_tx: Option<tokio::sync::watch::Sender<WeightDownloadProgress>>,
) -> DomainResult<PresetWeightStatus> {
    std::fs::create_dir_all(models_dir).map_err(|e| {
        DomainError::Service(format!(
            "Impossible de créer le dossier modèles ({}): {e}",
            models_dir.display()
        ))
    })?;

    let stage_dir = models_dir.join(".staging");
    std::fs::create_dir_all(&stage_dir).map_err(|e| {
        DomainError::Service(format!(
            "Impossible de créer le dossier temporaire ({}): {e}",
            stage_dir.display()
        ))
    })?;

    let mut builder = HFClient::builder();
    if let Some(tok) = hf_token.map(str::trim).filter(|t| !t.is_empty()) {
        builder = builder.token(tok.to_string());
    }
    let client = builder.build().map_err(|e| {
        DomainError::Service(format!("Impossible d'initialiser le client HuggingFace: {e}"))
    })?;

    let specs = preset.specs();
    let total_files = specs.len();

    for (idx, spec) in specs.iter().enumerate() {
        let file_index = idx + 1;
        let target = models_dir.join(spec.local_name);
        if target.is_file() && target.metadata().map(|m| m.len() > 1024).unwrap_or(false) {
            if let Some(ref tx) = progress_tx {
                let pct = ((file_index as f64 / total_files.max(1) as f64) * 100.0)
                    .round()
                    .clamp(0.0, 99.0) as u8;
                let _ = tx.send(WeightDownloadProgress {
                    file_name: spec.local_name.to_string(),
                    file_index,
                    total_files,
                    bytes_completed: 0,
                    total_bytes: None,
                    pct: Some(pct),
                    message: format!(
                        "({file_index}/{total_files}) {} déjà présent",
                        spec.local_name
                    ),
                });
            }
            continue;
        }
        // Clear any broken symlink or partial file before downloading into regular storage.
        let _ = std::fs::remove_file(&target);

        let handler = progress_tx.as_ref().map(|tx| {
            let pct = (((idx as f64) / total_files.max(1) as f64) * 100.0)
                .round()
                .clamp(0.0, 99.0) as u8;
            let _ = tx.send(WeightDownloadProgress {
                file_name: spec.local_name.to_string(),
                file_index,
                total_files,
                bytes_completed: 0,
                total_bytes: None,
                pct: Some(pct),
                message: format!(
                    "({file_index}/{total_files}) Connexion à HuggingFace pour {}…",
                    spec.local_name
                ),
            });
            Progress::from(Arc::new(HfWatchProgress {
                tx: tx.clone(),
                file_name: spec.local_name.to_string(),
                file_index,
                total_files,
            }) as Arc<dyn ProgressHandler>)
        });

        let downloaded = client
            .model(spec.repo_owner, spec.repo_name)
            .download_file()
            .filename(spec.remote_path)
            .local_dir(stage_dir.clone())
            .maybe_progress(handler)
            .send()
            .await
            .map_err(|e| {
                DomainError::Service(format!(
                    "Échec téléchargement {}/{}/{}: {e}",
                    spec.repo_owner, spec.repo_name, spec.remote_path
                ))
            })?;

        let real_src = if downloaded.is_file() {
            downloaded
        } else {
            stage_dir.join(spec.remote_path)
        };
        if std::fs::rename(&real_src, &target).is_err() {
            std::fs::copy(&real_src, &target).map_err(|e| {
                DomainError::Service(format!(
                    "Copie poids impossible vers {} (depuis {}): {e}",
                    target.display(),
                    real_src.display()
                ))
            })?;
            let _ = std::fs::remove_file(&real_src);
        }
    }
    let _ = std::fs::remove_dir_all(&stage_dir);

    if let Some(ref tx) = progress_tx {
        let _ = tx.send(WeightDownloadProgress {
            file_name: String::new(),
            file_index: total_files,
            total_files,
            bytes_completed: 0,
            total_bytes: None,
            pct: Some(100),
            message: "Poids prêts sur disque".to_string(),
        });
    }

    Ok(inspect_preset_weights(models_dir, preset))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weight_status_reports_missing_and_present_files() {
        let tmp = std::env::temp_dir().join(format!(
            "palettier_weights_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).expect("mkdir");

        let st = inspect_preset_weights(&tmp, NativeModelPreset::FluxKontextQ4);
        assert!(!st.all_present());
        assert_eq!(st.files.len(), 6);

        std::fs::write(tmp.join("ae.safetensors"), vec![1u8; 4096]).expect("write vae");
        let st2 = inspect_preset_weights(&tmp, NativeModelPreset::FluxKontextQ4);
        assert!(!st2.all_present());
        assert!(st2.files.iter().any(|f| f.spec.role == WeightRole::Vae && f.present));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
