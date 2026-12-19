use palettier_i18n::ErrorText;
use crate::actions::settings::{self as actions, ImportFailure};
use crate::state::{AppServices, AppState, ThemeMode};
use crate::theme::SectionHeader;
use dioxus::prelude::*;
use palettier_ai::{
    AiProvider, AiSettings, AiSpecialization, ComfyWorkflowProfile, ImageGenBackend,
    ImageGenSettings, ModelOption, create_specialized_in_ollama,
};
use palettier_ai::native_weights::{
    NativeModelPreset, WeightDownloadProgress, device_summary,
    download_preset_weights_with_progress, effective_models_dir, inspect_preset_weights,
};
use palettier_domain::i18n::Locale;
use std::str::FromStr;

#[component]
pub fn SettingsView() -> Element {
    let state = use_context::<AppState>();
    let locale = *state.locale.read();

    rsx! {
        div {
            SectionHeader {
                title: locale.tr("Paramètres & Sauvegardes", "Settings & Backups").to_string(),
                subtitle: locale.tr(
                    "Apparence de l'atelier (Jour / Nuit), langue de l'interface (FR / EN), moteur d'IA (trousseau OS sécurisé) et archivage ZIP.",
                    "Studio appearance (Day / Night), interface language (FR / EN), AI engine (secure OS Keychain), and ZIP backups."
                ).to_string(),
                actions: None,
            }

            // Appearance & Language card
            AppearanceCard {}

            div { class: "grid-2",
                AiEngineCard {}
                BackupCard {}
            }

            ImageGenSettingsCard {}
        }
    }
}

/// Day / night theme and interface language.
#[component]
fn AppearanceCard() -> Element {
    let services = use_context::<AppServices>();
    let mut state = use_context::<AppState>();
    let locale = *state.locale.read();
    let theme = *state.theme.read();

    let choose_locale = {
        let svc = services.clone();
        move |l: Locale| {
            state.locale.set(l);
            let svc = svc.clone();
            spawn(async move {
                if let Err(e) = actions::save_locale(&svc, l).await {
                    tracing::warn!("Failed to persist locale setting: {e}");
                }
            });
        }
    };

    rsx! {
        div { class: "card",
            h3 { class: "card-title", {locale.tr("Apparence & Langue de l'atelier", "Studio Appearance & Language")} }
            div { class: "grid-2",
                div { class: "card-subtle",
                    div {
                        div { class: "u-fw-600", {locale.tr("Thème d'éclairage de l'atelier", "Studio Lighting Theme")} }
                        div { class: "muted u-fs-12", {locale.tr("Choisissez entre Nuit, Jour ou Gris neutre D65 pour juger vos mélanges sans biais de couleur.", "Choose Night, Day, or D65 Neutral Grey to judge colour mixes without ambient cast.")} }
                    }
                    div { class: "theme-picker-grid",
                        for mode in ThemeMode::ALL {
                            {
                                let is_active = theme == mode;
                                let preview_cls = match mode {
                                    ThemeMode::Dark => "theme-swatch-preview swatch-dark",
                                    ThemeMode::Light => "theme-swatch-preview swatch-light",
                                    ThemeMode::Neutral => "theme-swatch-preview swatch-neutral",
                                };
                                let svc = services.clone();
                                rsx! {
                                    button {
                                        class: if is_active { "theme-swatch-card active" } else { "theme-swatch-card" },
                                        onclick: move |_| {
                                            state.theme.set(mode);
                                            let svc = svc.clone();
                                            spawn(async move {
                                                if let Err(e) = actions::save_theme(&svc, mode).await {
                                                    tracing::warn!("Failed to persist theme setting: {e}");
                                                }
                                            });
                                        },
                                        div { class: "{preview_cls}",
                                            div { class: "theme-swatch-card-chip" }
                                            div { class: "theme-swatch-accent-dot" }
                                        }
                                        div { class: "u-fw-650 u-fs-12p5", "{mode.button_label(locale)}" }
                                        div { class: "muted u-fs-11", "{mode.description(locale)}" }
                                    }
                                }
                            }
                        }
                    }
                }

                div { class: "card-subtle row-between",
                    div {
                        div { class: "u-fw-600", {locale.tr("Langue de l'application (i18n)", "Application Language (i18n)")} }
                        div { class: "muted u-fs-12", {locale.tr("Traduit instantanément toute l'interface, les guides de mélanges et les prompts IA.", "Instantly translates the entire UI, mixing guides, and AI prompts.")} }
                    }
                    div { class: "row",
                        for l in Locale::ALL {
                            button {
                                class: if locale == l { "btn-primary" } else { "btn" },
                                onclick: {
                                    let mut choose = choose_locale.clone();
                                    move |_| choose(l)
                                },
                                "{l.display_name()} ({l.badge()})"
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The AI provider, its server, key and model.
#[component]
fn AiEngineCard() -> Element {
    let services = use_context::<AppServices>();
    let mut state = use_context::<AppState>();
    let locale = *state.locale.read();
    let current_ai = state.ai_settings.read().clone();

    let mut provider = use_signal(|| current_ai.provider);
    let mut base_url = use_signal(|| current_ai.base_url.clone());
    let mut model = use_signal(|| current_ai.model.clone());
    let mut api_key = use_signal(|| current_ai.api_key_str().to_string());
    let mut available_models = use_signal(Vec::<ModelOption>::new);
    let mut loading_models = use_signal(|| false);

    let list_available_models = {
        let services = services.clone();
        move |_: Event<MouseData>| {
            let temp = AiSettings::new(
                *provider.read(),
                base_url.read().clone(),
                model.read().clone(),
                api_key.read().clone(),
            );
            let services = services.clone();
            spawn(async move {
                loading_models.set(true);
                let listed = actions::list_models(&services, &temp).await;
                let msg = match listed {
                    Ok(list) => {
                        if let Some(first) = list.first()
                            && model.read().trim().is_empty()
                        {
                            model.set(first.id.clone());
                        }
                        let count = list.len();
                        available_models.set(list);
                        match *state.locale.read() {
                            Locale::Fr => format!("{count} modèle(s) disponible(s) détecté(s)."),
                            Locale::En => format!("{count} available model(s) detected."),
                        }
                    }
                    Err(e) => match *state.locale.read() {
                        Locale::Fr => format!("Impossible de lister les modèles : {e}"),
                        Locale::En => format!("Unable to list models: {e}"),
                    },
                };
                state.notify(msg);
                loading_models.set(false);
            });
        }
    };

    rsx! {
        div { class: "card",
            h3 { class: "card-title", {locale.tr("Moteur d'Intelligence Artificielle", "Artificial Intelligence Engine")} }
            p { class: "muted u-mb-14 u-fs-12p5",
                {locale.tr("Utilisé par l'Assistant de plan de peinture et la reconnaissance de tubes sur photo. Les clés API sont protégées par le trousseau système (macOS Keychain / Secret Service).", "Used by the Painting Plan Assistant and photo tube recognition. API keys are stored securely in the OS keyring (macOS Keychain / Secret Service).")}
            }

            div { class: "u-mb-12",
                label { class: "field-label", {locale.tr("Fournisseur IA", "AI Provider")} }
                select {
                    class: "u-w-100pct",
                    onchange: {
                        let services = services.clone();
                        move |e: Event<FormData>| {
                            if let Ok(p) = AiProvider::from_str(&e.value()) {
                                provider.set(p);
                                let services = services.clone();
                                spawn(async move {
                                    let loaded = actions::provider_settings(&services, p).await;
                                    base_url.set(loaded.base_url.clone());
                                    model.set(loaded.model.clone());
                                    api_key.set(loaded.api_key_str().to_string());
                                    available_models.set(Vec::new());
                                });
                            }
                        }
                    },
                    for p in AiProvider::ALL {
                        option {
                            value: "{p.as_str()}",
                            selected: *provider.read() == p,
                            "{p.label()}"
                        }
                    }
                }
            }

            div { class: "u-mb-12",
                label { class: "field-label",
                    if *provider.read() == AiProvider::Agy {
                        {locale.tr("Commande agy (nom ou chemin ; connexion : votre compte Antigravity)", "agy command (name or path; signs in with your Antigravity account)")}
                    } else {
                        {locale.tr("URL du serveur (http / https)", "Server URL (http / https)")}
                    }
                }
                input {
                    r#type: "text",
                    class: "u-w-100pct",
                    value: "{base_url}",
                    oninput: move |e| base_url.set(e.value()),
                }
            }

            if provider.read().needs_api_key() {
                div { class: "u-mb-12",
                    label { class: "field-label", {locale.tr("Clé API (stockée dans le trousseau OS)", "API Key (stored in OS Keychain)")} }
                    input {
                        r#type: "password",
                        class: "u-w-100pct",
                        placeholder: "sk-... / AIza...",
                        value: "{api_key}",
                        oninput: move |e| api_key.set(e.value()),
                    }
                }
            }

            div { class: "u-mb-14",
                label { class: "field-label", {locale.tr("Modèle multimodal", "Multimodal Model")} }
                div { class: "row",
                    input {
                        r#type: "text",
                        class: "u-flex-1",
                        value: "{model}",
                        oninput: move |e| model.set(e.value()),
                    }
                    button {
                        class: "btn",
                        disabled: *loading_models.read(),
                        onclick: list_available_models,
                        if *loading_models.read() {
                            {locale.tr("Interrogation…", "Querying…")}
                        } else {
                            {locale.tr("Lister les modèles disponibles", "List available models")}
                        }
                    }
                }

                if !available_models.read().is_empty() {
                    div { class: "u-mt-8",
                        select {
                            class: "u-w-100pct",
                            onchange: move |e| model.set(e.value()),
                            for m in available_models.read().iter() {
                                option {
                                    value: "{m.id}",
                                    selected: *model.read() == m.id,
                                    "{m.label()}"
                                }
                            }
                        }
                    }
                }
            }

            button {
                class: "btn-primary",
                onclick: {
                    let services = services.clone();
                    move |_| {
                        let next = AiSettings::new(
                            *provider.read(),
                            base_url.read().trim().to_string(),
                            model.read().trim().to_string(),
                            api_key.read().trim().to_string(),
                        );
                        if let Err(e) = next.validated_base_url() {
                            state.notify(e.message(locale));
                            return;
                        }
                        let services = services.clone();
                        spawn(async move {
                            let loc = *state.locale.read();
                            match actions::save_ai_settings(&services, &next).await {
                                Ok(()) => {
                                    state.ai_settings.set(next);
                                    state.notify(loc.tr("Configuration IA enregistrée.", "AI settings saved."));
                                }
                                Err(e) => state.notify(format!("{}: {e}", loc.tr("Erreur de sauvegarde IA", "AI save error"))),
                            }
                        });
                    }
                }, {locale.tr("Enregistrer les réglages IA", "Save AI settings")} }

            if *provider.read() == AiProvider::Ollama {
                SpecializedModelsBox { base_url, model, available_models }
            }
        }
    }
}

#[component]
fn SpecializedModelsBox(
    base_url: Signal<String>,
    model: Signal<String>,
    available_models: Signal<Vec<ModelOption>>,
) -> Element {
    let mut state = use_context::<AppState>();
    let services = use_context::<AppServices>();
    let locale = *state.locale.read();
    let mut building = use_signal(|| false);

    let create_all = move |_| {
        if *building.read() {
            return;
        }
        let cfg = AiSettings::new(
            AiProvider::Ollama,
            base_url.read().trim().to_string(),
            model.read().trim().to_string(),
            String::new(),
        );
        let base_model = model.read().trim().to_string();
        let svc = services.clone();
        building.set(true);

        spawn(async move {
            let loc = *state.locale.read();
            let total = AiSpecialization::ALL.len();
            state.start_busy(
                loc.tr(
                    "Création des modèles spécialisés Ollama",
                    "Creating specialized Ollama models",
                ),
                loc.tr("Préparation…", "Preparing…"),
                Some(0),
            );
            let mut created = Vec::new();
            for (idx, spec) in AiSpecialization::ALL.iter().copied().enumerate() {
                let pct = ((idx as f64 / total.max(1) as f64) * 100.0).round() as u8;
                state.update_busy(
                    format!("({}/{total}) {}…", idx + 1, spec.model_name()),
                    Some(pct),
                );
                match create_specialized_in_ollama(&cfg, spec, &base_model).await {
                    Ok(name) => created.push(name),
                    Err(e) => {
                        building.set(false);
                        state.stop_busy();
                        state.notify_error(e.message(loc));
                        return;
                    }
                }
            }
            if let Ok(list) = svc.model_catalog.available_for(&cfg).await {
                available_models.set(list);
            }
            building.set(false);
            state.stop_busy();
            state.notify(format!(
                "{} {}",
                loc.tr("Modèles spécialisés créés dans Ollama :", "Specialized models created in Ollama:"),
                created.join(", ")
            ));
        });
    };

    let installed = available_models.read();

    rsx! {
        div { class: "card-subtle u-mt-14",
            div { class: "row-between u-ai-center u-gap-8 u-fwrap-wrap u-mb-8",
                strong { class: "u-fs-12p5",
                    {locale.tr("Modèles locaux spécialisés (Figs & Mixs)", "Specialized Local Models (Miniatures & Mixes)")}
                }
                button {
                    class: "btn",
                    disabled: *building.read(),
                    onclick: create_all,
                    if *building.read() {
                        {locale.tr("Création Ollama…", "Creating in Ollama…")}
                    } else {
                        {locale.tr("⚡ Spécialiser dans Ollama", "⚡ Build specialized models")}
                    }
                }
            }
            div { class: "u-d-flex u-fd-column u-gap-6 u-fs-11p5",
                for spec in AiSpecialization::ALL {
                    {
                        let is_installed = installed.iter().any(|m| spec.matches_tag(&m.id));
                        rsx! {
                            div { class: "u-d-flex u-ai-center u-jc-between u-gap-8",
                                div {
                                    div { class: "u-fw-600", "{spec.title(locale)}" }
                                    div { class: "muted", "{spec.summary(locale)}" }
                                }
                                if is_installed {
                                    span { class: "pill pill-ok",
                                        {locale.tr("Installé", "Installed")}
                                    }
                                } else {
                                    span { class: "pill",
                                        {locale.tr("Prêt", "Ready")}
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Exporting and restoring the studio as a ZIP archive.
#[component]
fn BackupCard() -> Element {
    let services = use_context::<AppServices>();
    let mut state = use_context::<AppState>();
    let locale = *state.locale.read();

    let export = {
        let services = services.clone();
        move |_: Event<MouseData>| {
            let services = services.clone();
            spawn(async move {
                let loc = *state.locale.read();
                let file = rfd::AsyncFileDialog::new()
                    .set_file_name(loc.tr("sauvegarde-palettier.zip", "palettier-backup.zip"))
                    .add_filter("Palettier ZIP", &["zip"])
                    .save_file()
                    .await;
                let Some(handle) = file else { return };
                let msg = match actions::export_backup(&services, handle.path()).await {
                    Ok(rep) => match loc {
                        Locale::Fr => format!(
                            "Sauvegarde exportée ({} palettes, {} projets, {} recettes, {} photos).",
                            rep.palettes, rep.projects, rep.recipes, rep.photos
                        ),
                        Locale::En => format!(
                            "Backup exported ({} palettes, {} projects, {} recipes, {} photos).",
                            rep.palettes, rep.projects, rep.recipes, rep.photos
                        ),
                    },
                    Err(e) => format!("{}: {e}", loc.tr("Erreur d'export", "Export error")),
                };
                state.notify(msg);
            });
        }
    };

    let import = {
        let services = services.clone();
        move |_: Event<MouseData>| {
            let services = services.clone();
            spawn(async move {
                let loc = *state.locale.read();
                let file = rfd::AsyncFileDialog::new()
                    .add_filter("Palettier ZIP", &["zip"])
                    .pick_file()
                    .await;
                let Some(handle) = file else { return };
                let msg = match actions::import_backup(&services, handle.path(), loc).await {
                    Ok(rep) => {
                        state.reload_all(&services).await;
                        match loc {
                            Locale::Fr => format!(
                                "Import réussi : {} tubes mis à jour, +{} palettes, +{} projets ({} photos), +{} recettes.",
                                rep.paints_updated, rep.palettes_added, rep.projects_added, rep.photos, rep.recipes_added
                            ),
                            Locale::En => format!(
                                "Import complete: {} tubes updated, +{} palettes, +{} projects ({} photos), +{} recipes.",
                                rep.paints_updated, rep.palettes_added, rep.projects_added, rep.photos, rep.recipes_added
                            ),
                        }
                    }
                    Err(ImportFailure::Import(e)) => format!("{}: {e}", loc.tr("Erreur d'import", "Import error")),
                    Err(ImportFailure::InvalidArchive(e)) => {
                        format!("{}: {e}", loc.tr("Archive invalide", "Invalid archive"))
                    }
                };
                state.notify(msg);
            });
        }
    };

    rsx! {
        div { class: "card",
            h3 { class: "card-title", {locale.tr("Sauvegarde & Restauration de l'atelier", "Studio Backup & Restore")} }
            p { class: "muted u-mb-14 u-fs-12p5", {locale.tr("Exportez ou restaurez une archive ZIP comprenant votre tiroir de tubes calibrés, vos palettes, vos recettes, vos projets et leurs photos.", "Export or restore a ZIP archive containing your calibrated paint drawer, palettes, recipes, projects, and photos.")} }

            div { class: "card-subtle u-mb-14",
                div { class: "muted", {locale.tr("Emplacement de la base SQLite (WAL activé)", "SQLite database path (WAL enabled)")} }
                div { class: "mono u-mt-4", "{services.db_dir.display()}/palettier.db" }
            }

            div { class: "row",
                button {
                    class: "btn-primary",
                    onclick: export,
                    {locale.tr("Exporter une sauvegarde (.zip)…", "Export backup (.zip)…")}
                }

                button {
                    class: "btn",
                    onclick: import,
                    {locale.tr("Importer une sauvegarde (.zip)…", "Import backup (.zip)…")}
                }
            }
        }
    }
}

/// Hybrid photorealistic miniature renderer settings (ComfyUI local / Docker & Gemini Image).
#[component]
fn ImageGenSettingsCard() -> Element {
    let mut state = use_context::<AppState>();
    let services = use_context::<AppServices>();
    let locale = *state.locale.read();
    let current = state.image_gen_settings.read().clone();

    let mut backend = use_signal(|| current.backend);
    let mut native_preset = use_signal(|| current.native_preset);
    let mut native_models_dir = use_signal(|| current.native_models_dir.clone());
    let mut hf_token = use_signal(|| current.hf_token.clone());
    let mut downloading_weights = use_signal(|| false);
    let mut weight_refresh = use_signal(|| 0u64);
    let mut comfy_url = use_signal(|| current.comfy_url.clone());
    let mut comfy_profile = use_signal(|| current.comfy_profile);
    let mut custom_workflow = use_signal(|| current.custom_workflow_json.clone());
    let mut gemini_model = use_signal(|| current.gemini_model.clone());
    let mut testing_comfy = use_signal(|| false);
    let mut comfy_status = use_signal(|| None::<String>);

    let pick_models_dir = move |_| {
        spawn(async move {
            let loc = *state.locale.read();
            if let Some(dir) = rfd::AsyncFileDialog::new().pick_folder().await {
                native_models_dir.set(dir.path().to_string_lossy().to_string());
                weight_refresh.set(weight_refresh() + 1);
                state.notify(loc.tr("Dossier modèles sélectionné.", "Models folder selected."));
            }
        });
    };

    let start_download = move |_| {
        if *downloading_weights.read() {
            return;
        }
        let dir = effective_models_dir(&native_models_dir.read());
        let preset = *native_preset.read();
        let tok = hf_token.read().clone();
        downloading_weights.set(true);
        spawn(async move {
            let loc = *state.locale.read();
            state.start_busy(
                loc.tr(
                    "Téléchargement des poids FLUX.1-Kontext",
                    "Downloading FLUX.1-Kontext weights",
                ),
                loc.tr(
                    "Initialisation de la session HuggingFace…",
                    "Initializing HuggingFace download session…",
                ),
                Some(0),
            );
            let (tx, mut rx) = tokio::sync::watch::channel(WeightDownloadProgress::default());
            let fut = download_preset_weights_with_progress(&dir, preset, Some(&tok), Some(tx));
            tokio::pin!(fut);
            let res = loop {
                tokio::select! {
                    r = &mut fut => break r,
                    changed = rx.changed() => {
                        if changed.is_ok() {
                            let p = rx.borrow().clone();
                            if !p.message.is_empty() {
                                state.update_busy(p.message, p.pct);
                            }
                        }
                    }
                }
            };
            downloading_weights.set(false);
            weight_refresh.set(weight_refresh() + 1);
            state.stop_busy();
            match res {
                Ok(_) => state.notify(loc.tr(
                    "Poids FLUX.1-Kontext téléchargés et prêts.",
                    "FLUX.1-Kontext weights downloaded and ready.",
                )),
                Err(e) => state.notify_error(e.message(loc)),
            }
        });
    };

    let pick_workflow = move |_| {
        spawn(async move {
            let loc = *state.locale.read();
            if let Some(file) = rfd::AsyncFileDialog::new()
                .add_filter("ComfyUI API JSON", &["json"])
                .pick_file()
                .await
            {
                match std::fs::read_to_string(file.path()) {
                    Ok(txt) => {
                        custom_workflow.set(txt);
                        comfy_profile.set(ComfyWorkflowProfile::Custom);
                        state.notify(loc.tr("Workflow ComfyUI chargé.", "ComfyUI workflow loaded."));
                    }
                    Err(e) => state.notify_error(format!("{}: {e}", loc.tr("Lecture impossible", "Read error"))),
                }
            }
        });
    };

    let test_comfy = {
        let svc = services.clone();
        move |_| {
            if *testing_comfy.read() {
                return;
            }
            let url = comfy_url.read().clone();
            let svc = svc.clone();
            testing_comfy.set(true);
            spawn(async move {
                let loc = *state.locale.read();
                state.start_busy(
                    loc.tr("Test de connexion ComfyUI", "Testing ComfyUI connection"),
                    url.clone(),
                    None,
                );
                match svc.image_gen_service.check_comfy_status(&url, loc).await {
                    Ok(info) => comfy_status.set(Some(info)),
                    Err(e) => {
                        comfy_status.set(None);
                        state.notify_error(e.message(loc));
                    }
                }
                testing_comfy.set(false);
                state.stop_busy();
            });
        }
    };

    let save_img_gen = {
        let svc = services.clone();
        move |_| {
            let next = ImageGenSettings {
                backend: *backend.read(),
                native_preset: *native_preset.read(),
                native_models_dir: native_models_dir.read().trim().to_string(),
                hf_token: hf_token.read().trim().to_string(),
                comfy_url: comfy_url.read().trim().to_string(),
                comfy_profile: *comfy_profile.read(),
                custom_workflow_json: custom_workflow.read().clone(),
                gemini_model: gemini_model.read().trim().to_string(),
            };
            if let Err(e) = next.validated_comfy_url() {
                let loc = *state.locale.read();
                state.notify_error(e.message(loc));
                return;
            }
            let svc = svc.clone();
            spawn(async move {
                let loc = *state.locale.read();
                match svc.img_gen_store.save(&next).await {
                    Ok(()) => {
                        state.image_gen_settings.set(next);
                        state.notify(loc.tr(
                            "Moteur de rendu figurine enregistré.",
                            "Miniature renderer settings saved.",
                        ));
                    }
                    Err(e) => state.notify_error(e.message(loc)),
                }
            });
        }
    };

    rsx! {
        div { class: "card u-mt-12",
            h3 { class: "card-title",
                {locale.tr("Rendu photoréaliste sur figurine (Rust candle / ComfyUI / Gemini)", "Photorealistic Miniature Rendering (Rust candle / ComfyUI / Gemini)")}
            }
            p { class: "muted u-mb-12 u-fs-12p5",
                {locale.tr("Utilisé par le bouton « ✨ Aperçu réaliste » : 100 % pur Rust (candle + Metal GPU sans Docker), ComfyUI (Docker/LAN), ou Google Gemini Image.", "Used by “✨ Realistic render”: 100% pure Rust (candle + Metal GPU without Docker), ComfyUI (Docker/LAN), or Google Gemini Image.")}
            }

            div { class: "grid-2 u-gap-14",
                div {
                    label { class: "field-label", {locale.tr("Moteur de génération d'image", "Image generation backend")} }
                    select {
                        class: "u-w-100pct u-mb-10",
                        onchange: move |e: Event<FormData>| {
                            if let Ok(b) = ImageGenBackend::from_str(&e.value()) {
                                backend.set(b);
                            }
                        },
                        for b in ImageGenBackend::ALL {
                            option {
                                value: "{b.as_str()}",
                                selected: *backend.read() == b,
                                "{b.label(locale)}"
                            }
                        }
                    }

                    match *backend.read() {
                        ImageGenBackend::NativeRust => rsx! {
                            div { class: "pill pill-ok u-mb-10", "{device_summary(locale)}" }
                            label { class: "field-label", {locale.tr("Profil de poids FLUX.1-Kontext", "FLUX.1-Kontext Weights Preset")} }
                            select {
                                class: "u-w-100pct u-mb-10",
                                onchange: move |e: Event<FormData>| {
                                    if let Ok(p) = NativeModelPreset::from_str(&e.value()) {
                                        native_preset.set(p);
                                        weight_refresh.set(weight_refresh() + 1);
                                    }
                                },
                                for p in NativeModelPreset::ALL {
                                    option {
                                        value: "{p.as_str()}",
                                        selected: *native_preset.read() == p,
                                        "{p.label(locale)}"
                                    }
                                }
                            }
                            label { class: "field-label", {locale.tr("Dossier local des poids (vide = cache système)", "Local weights folder (empty = system cache)")} }
                            div { class: "row u-gap-6 u-mb-10",
                                input {
                                    r#type: "text",
                                    class: "u-flex-1",
                                    value: "{native_models_dir}",
                                    placeholder: "{effective_models_dir(&native_models_dir.read()).display()}",
                                    oninput: move |e| native_models_dir.set(e.value()),
                                }
                                button {
                                    class: "btn",
                                    onclick: pick_models_dir,
                                    {locale.tr("Dossier…", "Browse…")}
                                }
                            }
                            label { class: "field-label", {locale.tr("Jeton HuggingFace (optionnel si dépôt protégé)", "HuggingFace token (optional)")} }
                            input {
                                r#type: "password",
                                class: "u-w-100pct u-mb-8",
                                value: "{hf_token}",
                                placeholder: "hf_...",
                                oninput: move |e| hf_token.set(e.value()),
                            }
                        },
                        ImageGenBackend::ComfyUi => rsx! {
                            label { class: "field-label", {locale.tr("URL du serveur ComfyUI", "ComfyUI Server URL")} }
                            div { class: "row u-gap-6 u-mb-10",
                                input {
                                    r#type: "text",
                                    class: "u-flex-1",
                                    value: "{comfy_url}",
                                    oninput: move |e| comfy_url.set(e.value()),
                                }
                                button {
                                    class: "btn",
                                    disabled: *testing_comfy.read(),
                                    onclick: test_comfy,
                                    if *testing_comfy.read() {
                                        {locale.tr("Test…", "Testing…")}
                                    } else {
                                        {locale.tr("Tester ComfyUI", "Test ComfyUI")}
                                    }
                                }
                            }
                            if let Some(ref st) = *comfy_status.read() {
                                div { class: "pill pill-ok u-mb-8", "ComfyUI : {st}" }
                            }
                        },
                        ImageGenBackend::GeminiImage => rsx! {
                            label { class: "field-label", {locale.tr("Modèle Gemini Image", "Gemini Image Model")} }
                            input {
                                r#type: "text",
                                class: "u-w-100pct u-mb-8",
                                value: "{gemini_model}",
                                placeholder: "gemini-2.5-flash-image",
                                oninput: move |e| gemini_model.set(e.value()),
                            }
                            p { class: "muted u-fs-11p5",
                                {locale.tr("Réutilise la clé API Google Gemini renseignée dans la carte Moteur d'IA ci-dessus.", "Reuses the Google Gemini API key configured in the AI Engine card above.")}
                            }
                        },
                    }
                }

                div {
                    match *backend.read() {
                        ImageGenBackend::NativeRust => {
                            let _tick = *weight_refresh.read();
                            let dir = effective_models_dir(&native_models_dir.read());
                            let status = inspect_preset_weights(&dir, *native_preset.read());
                            let all_ready = status.all_present();
                            rsx! {
                                div { class: "card-subtle u-fs-12",
                                    div { class: "row-between u-ai-center u-mb-8 u-gap-8",
                                        strong { {locale.tr("Poids locaux GGUF / Safetensors", "Local GGUF / Safetensors Weights")} }
                                        button {
                                            class: "btn",
                                            disabled: *downloading_weights.read() || all_ready,
                                            onclick: start_download,
                                            if *downloading_weights.read() {
                                                {locale.tr("Téléchargement HF…", "Downloading HF…")}
                                            } else if all_ready {
                                                {locale.tr("Tous présents", "All ready")}
                                            } else {
                                                {locale.tr("📥 Télécharger (HuggingFace)", "📥 Download (HuggingFace)")}
                                            }
                                        }
                                    }
                                    div { class: "u-d-flex u-fd-column u-gap-4",
                                        for f in status.files {
                                            div { class: "u-d-flex u-ai-center u-jc-between u-gap-6",
                                                span { class: "mono u-fs-11", "{f.spec.local_name} ({f.spec.size_hint})" }
                                                if f.present {
                                                    span { class: "pill pill-ok u-fs-10p5", {locale.tr("Présent", "Cached")} }
                                                } else {
                                                    span { class: "pill u-fs-10p5", {locale.tr("Manquant", "Missing")} }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        ImageGenBackend::ComfyUi => rsx! {
                            label { class: "field-label", {locale.tr("Workflow ComfyUI", "ComfyUI Workflow")} }
                            div { class: "row u-gap-6 u-mb-8",
                                select {
                                    class: "u-flex-1",
                                    onchange: move |e: Event<FormData>| {
                                        if let Ok(p) = ComfyWorkflowProfile::from_str(&e.value()) {
                                            comfy_profile.set(p);
                                        }
                                    },
                                    for p in ComfyWorkflowProfile::ALL {
                                        option {
                                            value: "{p.as_str()}",
                                            selected: *comfy_profile.read() == p,
                                            "{p.label(locale)}"
                                        }
                                    }
                                }
                                button {
                                    class: "btn",
                                    onclick: pick_workflow,
                                    {locale.tr("Workflow JSON…", "Load JSON…")}
                                }
                            }
                            p { class: "muted u-fs-11p5",
                                {locale.tr("Docker sans installation locale : dossier packaging/comfyui/ (docker compose up -d). Attention : sous macOS Docker tourne sur CPU (plus lent que natif Metal ou qu'un PC GPU sur le réseau).", "Docker without bare-metal install: packaging/comfyui/ (docker compose up -d). Note: macOS Docker runs on CPU.")}
                            }
                        },
                        ImageGenBackend::GeminiImage => rsx! {
                            div { class: "card-subtle u-fs-12",
                                strong { {locale.tr("Conseil Gemini Image", "Gemini Image tip")} }
                                p { class: "muted u-mt-4",
                                    {locale.tr("Modèles compatibles : gemini-2.5-flash-image (rapide) ou gemini-3-pro-image-preview. La sculpture d'origine et vos images de référence sont envoyées ensemble.", "Compatible models: gemini-2.5-flash-image or gemini-3-pro-image-preview. Both unpainted sculpt and references are sent together.")}
                                }
                            }
                        },
                    }
                }
            }

            div { class: "u-mt-10",
                button {
                    class: "btn-primary",
                    onclick: save_img_gen,
                    {locale.tr("Enregistrer le moteur d'aperçu", "Save renderer settings")}
                }
            }
        }
    }
}
