//! Shared reactive state, dependency container, theme mode, and navigation sections for the desktop UI.

use dioxus::prelude::*;
use palettier_ai::{
    AiSettings, AiSettingsStore, ChatEngines, ImageGenService, ImageGenSettings,
    ImageGenSettingsStore, MixAdvisorService, ModelCatalog, PaintingPlanService, SampledZone,
    SchemeAdvisorService, TubeRecognitionService,
};
use palettier_data::{
    BackupExporter, BackupImporter, CatalogSeeder, Database, SeaOrmPaintCatalogRepository,
    SeaOrmPaletteMixRepository, SeaOrmPaletteRepository, SeaOrmProjectRepository,
    SeaOrmRecipeRepository, SeaOrmSettingsRepository,
};
use palettier_domain::drying::{DryingTimeService, Workshop};
use palettier_domain::error::DomainResult;
use palettier_domain::i18n::Locale;
use palettier_domain::paint::{Paint, PaintSystem};
use palettier_domain::palette::{Palette, PaletteMix, PaletteMixService};
use palettier_domain::port::{
    PaintCatalogRepository, PaletteMixRepository, PaletteRepository, ProjectRepository,
    RecipeRepository, SettingsRepository,
};
use palettier_domain::project::Project;
use palettier_domain::recipe::{Recipe, RecipeTimelineService};
use palettier_domain::workbench::WorkbenchService;
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_SERVICES_ID: AtomicU64 = AtomicU64::new(1);

/// Visual theme mode (Night studio, Day studio, or Neutral D65 color-grading grey).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    Neutral,
}

impl ThemeMode {
    pub const ALL: [Self; 3] = [Self::Dark, Self::Light, Self::Neutral];

    pub fn css_class(&self) -> &'static str {
        match self {
            Self::Dark => "theme-dark",
            Self::Light => "theme-light",
            Self::Neutral => "theme-neutral",
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::Neutral => "neutral",
        }
    }

    pub fn toggle(&self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Neutral,
            Self::Neutral => Self::Dark,
        }
    }

    pub fn button_label(&self, locale: Locale) -> &'static str {
        match (self, locale) {
            (Self::Dark, Locale::Fr) => "🌙 Mode Nuit",
            (Self::Dark, Locale::En) => "🌙 Night Mode",
            (Self::Light, Locale::Fr) => "☀️ Mode Jour",
            (Self::Light, Locale::En) => "☀️ Day Mode",
            (Self::Neutral, Locale::Fr) => "⚖️ Gris neutre",
            (Self::Neutral, Locale::En) => "⚖️ Neutral Grey",
        }
    }

    pub fn next_button_label(&self, locale: Locale) -> &'static str {
        self.toggle().button_label(locale)
    }

    pub fn description(&self, locale: Locale) -> &'static str {
        match (self, locale) {
            (Self::Dark, Locale::Fr) => "Atelier sombre chaleureux",
            (Self::Dark, Locale::En) => "Warm dark studio",
            (Self::Light, Locale::Fr) => "Lumière du jour contrastée",
            (Self::Light, Locale::En) => "High-contrast daylight",
            (Self::Neutral, Locale::Fr) => "Gris achromatique sans biais couleur",
            (Self::Neutral, Locale::En) => "Achromatic grey for colour accuracy",
        }
    }

    pub fn status_label(&self, locale: Locale) -> &'static str {
        match (self, locale) {
            (Self::Dark, Locale::Fr) => "Nuit",
            (Self::Dark, Locale::En) => "Night",
            (Self::Light, Locale::Fr) => "Jour",
            (Self::Light, Locale::En) => "Day",
            (Self::Neutral, Locale::Fr) => "Neutre",
            (Self::Neutral, Locale::En) => "Neutral",
        }
    }
}

impl FromStr for ThemeMode {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_lowercase().as_str() {
            "light" | "day" | "jour" => Ok(Self::Light),
            "dark" | "night" | "nuit" => Ok(Self::Dark),
            "neutral" | "neutre" | "grey" | "gray" | "gris" => Ok(Self::Neutral),
            _ => Err(()),
        }
    }
}

/// Top-level navigation sections in the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    Today,
    Projects,
    Palettes,
    Mixer,
    Eyedropper,
    Assistant,
    Effects,
    Drying,
    Recipes,
    Catalog,
    Guides,
    Settings,
}

impl Section {
    /// Every section, in sidebar order.
    pub const ALL: [Self; 12] = [
        Self::Today,
        Self::Projects,
        Self::Palettes,
        Self::Mixer,
        Self::Eyedropper,
        Self::Assistant,
        Self::Effects,
        Self::Drying,
        Self::Recipes,
        Self::Catalog,
        Self::Guides,
        Self::Settings,
    ];
    pub const WORKSHOP: [Self; 3] = [Self::Today, Self::Projects, Self::Palettes];
    pub const COLOR: [Self; 3] = [Self::Mixer, Self::Eyedropper, Self::Assistant];
    pub const TECHNIQUES: [Self; 3] = [Self::Effects, Self::Drying, Self::Recipes];
    pub const REFERENCE: [Self; 2] = [Self::Catalog, Self::Guides];

    pub fn label(&self, locale: Locale) -> &'static str {
        match self {
            Self::Today => locale.tr("Aujourd'hui", "Today"),
            Self::Projects => locale.tr("Projets", "Projects"),
            Self::Palettes => locale.tr("Palettes", "Palettes"),
            Self::Mixer => locale.tr("Mélangeur", "Mixer"),
            Self::Eyedropper => locale.tr("Pipette", "Eyedropper"),
            Self::Assistant => locale.tr("Assistant IA", "AI Assistant"),
            Self::Effects => locale.tr("Effets", "Effects"),
            Self::Drying => locale.tr("Séchage & médiums", "Drying & mediums"),
            Self::Recipes => locale.tr("Recettes", "Recipes"),
            Self::Catalog => locale.tr("Catalogue", "Catalog"),
            Self::Guides => locale.tr("Guides", "Guides"),
            Self::Settings => locale.tr("Paramètres", "Settings"),
        }
    }

    pub fn shortcut(&self) -> &'static str {
        match self {
            Self::Today => "⌘1",
            Self::Projects => "⌘2",
            Self::Palettes => "⌘3",
            Self::Mixer => "⌘4",
            Self::Eyedropper => "⌘5",
            Self::Assistant => "⌘6",
            Self::Effects => "⌘7",
            Self::Drying => "⌘8",
            Self::Recipes => "⌘9",
            Self::Catalog => "⌘0",
            Self::Guides => "⌘G",
            Self::Settings => "⌘,",
        }
    }

    /// The section a ⌘ shortcut key opens.
    pub fn from_shortcut_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| {
            s.shortcut()
                .strip_prefix('⌘')
                .is_some_and(|k| k.eq_ignore_ascii_case(key))
        })
    }
}

/// Application services and repositories shared across views via Dioxus context.
#[derive(Clone)]
pub struct AppServices {
    instance_id: u64,
    pub db_dir: PathBuf,
    pub _database: Database,
    pub catalog: Arc<dyn PaintCatalogRepository>,
    pub palettes: Arc<dyn PaletteRepository>,
    pub projects: Arc<dyn ProjectRepository>,
    pub recipes: Arc<dyn RecipeRepository>,
    pub mixes: Arc<dyn PaletteMixRepository>,
    pub settings: Arc<dyn SettingsRepository>,
    pub ai_store: Arc<AiSettingsStore>,
    pub chat_engines: Arc<ChatEngines>,
    pub plan_service: Arc<PaintingPlanService>,
    pub recognition_service: Arc<TubeRecognitionService>,
    pub scheme_advisor: Arc<SchemeAdvisorService>,
    pub mix_advisor: Arc<MixAdvisorService>,
    pub img_gen_store: Arc<ImageGenSettingsStore>,
    pub image_gen_service: Arc<ImageGenService>,
    pub model_catalog: Arc<ModelCatalog>,
    pub drying_service: DryingTimeService,
    pub palette_mix_service: PaletteMixService,
    pub recipe_timeline: RecipeTimelineService,
    pub workbench: WorkbenchService,
}

impl PartialEq for AppServices {
    fn eq(&self, other: &Self) -> bool {
        self.instance_id == other.instance_id && self.db_dir == other.db_dir
    }
}

impl AppServices {
    pub async fn init(db_dir: PathBuf) -> DomainResult<Self> {
        let database = Database::open(&db_dir).await?;
        let settings: Arc<dyn SettingsRepository> =
            Arc::new(SeaOrmSettingsRepository::with_keyring(&database));
        Self::assemble(db_dir, database, settings).await
    }

    /// Services on a fresh in-memory base, seeded with the catalog, for the action tests.
    /// The settings never touch the system keyring.
    #[cfg(test)]
    pub async fn in_memory() -> DomainResult<Self> {
        let database = Database::in_memory().await?;
        let settings: Arc<dyn SettingsRepository> =
            Arc::new(SeaOrmSettingsRepository::new(&database));
        Self::assemble(PathBuf::from(":memory:"), database, settings).await
    }

    async fn assemble(
        db_dir: PathBuf,
        database: Database,
        settings: Arc<dyn SettingsRepository>,
    ) -> DomainResult<Self> {
        let catalog: Arc<dyn PaintCatalogRepository> =
            Arc::new(SeaOrmPaintCatalogRepository::new(&database));
        let palettes: Arc<dyn PaletteRepository> =
            Arc::new(SeaOrmPaletteRepository::new(&database, catalog.clone()));
        let projects: Arc<dyn ProjectRepository> = Arc::new(SeaOrmProjectRepository::new(
            &database,
            catalog.clone(),
            palettes.clone(),
        ));
        let recipes: Arc<dyn RecipeRepository> =
            Arc::new(SeaOrmRecipeRepository::new(&database));
        let mixes: Arc<dyn PaletteMixRepository> =
            Arc::new(SeaOrmPaletteMixRepository::new(&database));

        let seeder = CatalogSeeder::new(catalog.clone(), palettes.clone(), recipes.clone());
        let _ = seeder.seed().await?;

        let ai_store = Arc::new(AiSettingsStore::new(settings.clone()));
        let initial_ai = ai_store.load().await.unwrap_or_default();
        let chat_engines = Arc::new(ChatEngines::new(initial_ai)?);
        let plan_service = Arc::new(PaintingPlanService::new(chat_engines.clone()));
        let recognition_service = Arc::new(TubeRecognitionService::new(chat_engines.clone()));
        let scheme_advisor = Arc::new(SchemeAdvisorService::new(chat_engines.clone()));
        let mix_advisor = Arc::new(MixAdvisorService::new(chat_engines.clone()));
        let img_gen_store = Arc::new(ImageGenSettingsStore::new(settings.clone()));
        let image_gen_service =
            Arc::new(ImageGenService::new(ai_store.clone(), img_gen_store.clone())?);
        let model_catalog = Arc::new(ModelCatalog::new());

        Ok(Self {
            instance_id: NEXT_SERVICES_ID.fetch_add(1, Ordering::Relaxed),
            db_dir,
            _database: database,
            catalog,
            palettes,
            projects,
            recipes,
            mixes,
            settings,
            ai_store,
            chat_engines,
            plan_service,
            recognition_service,
            scheme_advisor,
            mix_advisor,
            img_gen_store,
            image_gen_service,
            model_catalog,
            drying_service: DryingTimeService::default(),
            palette_mix_service: PaletteMixService::default(),
            recipe_timeline: RecipeTimelineService::default(),
            workbench: WorkbenchService::default(),
        })
    }

    pub fn importer(&self) -> BackupImporter {
        BackupImporter::new(
            self.catalog.clone(),
            self.palettes.clone(),
            self.projects.clone(),
            self.recipes.clone(),
        )
        .with_settings(self.settings.clone())
        .with_database(&self._database)
    }

    pub fn exporter(&self) -> BackupExporter {
        BackupExporter::new(
            self.catalog.clone(),
            self.palettes.clone(),
            self.projects.clone(),
            self.recipes.clone(),
        )
        .with_settings(self.settings.clone())
    }
}

/// Reactive application state stored in Dioxus signals.
/// Transient notification shown in the floating bottom-right toast banner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToastNotice {
    pub message: String,
    pub is_error: bool,
}

/// Active blocking heavy task shown as a global progress overlay across the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusyNotice {
    pub title: String,
    pub detail: String,
    pub progress_pct: Option<u8>,
}

#[derive(Clone, Copy)]
pub struct AppState {
    pub section: Signal<Section>,
    pub locale: Signal<Locale>,
    pub theme: Signal<ThemeMode>,
    pub paints: Signal<Vec<Paint>>,
    pub palettes: Signal<Vec<Palette>>,
    pub projects: Signal<Vec<Project>>,
    pub recipes: Signal<Vec<Recipe>>,
    pub mixes: Signal<Vec<PaletteMix>>,
    pub workshop: Signal<Workshop>,
    pub ai_settings: Signal<AiSettings>,
    pub image_gen_settings: Signal<ImageGenSettings>,
    pub toast: Signal<Option<ToastNotice>>,
    pub busy_task: Signal<Option<BusyNotice>>,
    pub sampled_zones: Signal<Vec<SampledZone>>,
    pub mixer_target_hex: Signal<String>,
    pub last_sampled_hex: Signal<Option<String>>,
    pub command_palette_open: Signal<bool>,
    /// The open tool of each section that gathers several (Effects, Drying, Guides...).
    pub tools: Signal<std::collections::HashMap<Section, crate::views::tools::Tool>>,
    /// Oil or acrylic for the screens not tied to a project (catalog, mixer, drying,
    /// recipes, technique tools). Opening a project switches it to the project's system.
    pub paint_system: Signal<PaintSystem>,
    /// True once the initial `reload_all` pass has populated state from the store.
    pub loaded: Signal<bool>,
    /// True when the navigation sidebar is collapsed to an icon rail.
    pub sidebar_collapsed: Signal<bool>,
}

impl AppState {
    /// The open tool of `section` (its first one until another is chosen).
    pub fn active_tool(&self, section: Section) -> Option<crate::views::tools::Tool> {
        let tools = crate::views::tools::Tool::of(section);
        let chosen = self.tools.read().get(&section).copied();
        chosen.filter(|t| tools.contains(t)).or_else(|| tools.first().copied())
    }

    /// Goes to `tool`, in its section.
    pub fn open_tool(&mut self, tool: crate::views::tools::Tool) {
        let section = tool.section();
        self.tools.write().insert(section, tool);
        self.section.set(section);
    }

    pub const KEY_LOCALE: &'static str = "ui.locale";
    pub const KEY_THEME: &'static str = "ui.theme";
    pub const KEY_PAINT_SYSTEM: &'static str = "ui.paint_system";
    pub const KEY_WORKSHOP: &'static str = "ui.workshop";
    pub const KEY_SIDEBAR_COLLAPSED: &'static str = "ui.sidebar_collapsed";

    /// Updates the workshop climate and remembers it for the next start.
    pub fn set_workshop(&mut self, services: &AppServices, workshop: Workshop) {
        if *self.workshop.peek() == workshop {
            return;
        }
        self.workshop.set(workshop);
        let svc = services.clone();
        spawn(async move {
            let _ = crate::actions::settings::save_workshop(&svc, workshop).await;
        });
    }

    /// Switches the working system and remembers it for the next start.
    pub fn set_paint_system(&mut self, services: &AppServices, system: PaintSystem) {
        if *self.paint_system.peek() == system {
            return;
        }
        self.paint_system.set(system);
        let svc = services.clone();
        spawn(async move {
            let _ = svc
                .settings
                .put(Self::KEY_PAINT_SYSTEM, system.as_db_str())
                .await;
        });
    }

    /// The catalog paints of the working system.
    pub fn paints_of_system(&self) -> Vec<Paint> {
        let system = *self.paint_system.read();
        self.paints
            .read()
            .iter()
            .filter(|p| p.system == system)
            .cloned()
            .collect()
    }

    pub async fn reload_all(&mut self, services: &AppServices) {
        if let Ok(Some(loc_str)) = services.settings.get(Self::KEY_LOCALE).await
            && let Ok(loc) = Locale::from_str(&loc_str)
        {
            self.locale.set(loc);
        }
        if let Ok(Some(th_str)) = services.settings.get(Self::KEY_THEME).await
            && let Ok(th) = ThemeMode::from_str(&th_str)
        {
            self.theme.set(th);
        }
        if let Ok(Some(collapsed)) = services.settings.get(Self::KEY_SIDEBAR_COLLAPSED).await {
            self.sidebar_collapsed.set(collapsed == "true");
        }
        if let Ok(Some(sys)) = services.settings.get(Self::KEY_PAINT_SYSTEM).await
            && let Ok(sys) = PaintSystem::from_str(&sys)
        {
            self.paint_system.set(sys);
        }
        if let Some(workshop) = crate::actions::settings::load_workshop(services).await {
            self.workshop.set(workshop);
        }
        if let Ok(p) = services.catalog.all().await {
            self.paints.set(p);
        }
        if let Ok(pal) = services.palettes.all().await {
            self.palettes.set(pal);
        }
        if let Ok(proj) = services.projects.all().await {
            self.projects.set(proj);
        }
        if let Ok(rec) = services.recipes.all().await {
            self.recipes.set(rec);
        }
        if let Ok(m) = services.mixes.all().await {
            self.mixes.set(m);
        }
        if let Ok(ai) = services.ai_store.load().await {
            services.chat_engines.configure(ai.clone());
            self.ai_settings.set(ai);
        }
        if let Ok(img_cfg) = services.img_gen_store.load().await {
            self.image_gen_settings.set(img_cfg);
        }
        self.loaded.set(true);
    }

    /// Reloads only the paint catalog after a tube calibration, creation or deletion.
    pub async fn refresh_paints(&mut self, services: &AppServices) {
        if let Ok(p) = services.catalog.all().await {
            self.paints.set(p);
        }
    }

    /// Reloads only the saved recipes list after creating, deleting or editing a recipe.
    pub async fn refresh_recipes(&mut self, services: &AppServices) {
        if let Ok(rec) = services.recipes.all().await {
            self.recipes.set(rec);
        }
    }

    /// Reloads only the projects list after creating a measured project.
    pub async fn refresh_projects(&mut self, services: &AppServices) {
        if let Ok(proj) = services.projects.all().await {
            self.projects.set(proj);
        }
    }

    /// Updates a single paint's drawer status in memory without re-querying all 2,000+ paints.
    pub fn set_paint_in_stock_local(&mut self, id: i64, in_stock: bool) {
        self.set_paints_in_stock_local(&[id], in_stock);
    }

    /// Updates several paints' drawer status in memory without re-querying all 2,000+ paints.
    pub fn set_paints_in_stock_local(&mut self, ids: &[i64], in_stock: bool) {
        if ids.is_empty() {
            return;
        }
        let targets: std::collections::HashSet<i64> = ids.iter().copied().collect();
        for p in self.paints.write().iter_mut() {
            if let Some(id) = p.id
                && targets.contains(&id)
            {
                p.in_stock = in_stock;
            }
        }
        for pal in self.palettes.write().iter_mut() {
            for p in &mut pal.paints {
                if let Some(id) = p.id
                    && targets.contains(&id)
                {
                    p.in_stock = in_stock;
                }
            }
        }
        for proj in self.projects.write().iter_mut() {
            for p in &mut proj.paints {
                if let Some(id) = p.id
                    && targets.contains(&id)
                {
                    p.in_stock = in_stock;
                }
            }
            if let Some(ref mut pal) = proj.palette {
                for p in &mut pal.paints {
                    if let Some(id) = p.id
                        && targets.contains(&id)
                    {
                        p.in_stock = in_stock;
                    }
                }
            }
        }
    }

    /// Shows a status toast and auto-dismisses it after 5 seconds unless replaced.
    pub fn notify(&mut self, msg: impl Into<String>) {
        self.push_toast(msg.into(), false);
    }

    /// Starts the global blocking progress overlay with a task title and initial status.
    pub fn start_busy(&mut self, title: impl Into<String>, detail: impl Into<String>, progress_pct: Option<u8>) {
        self.busy_task.set(Some(BusyNotice {
            title: title.into(),
            detail: detail.into(),
            progress_pct: progress_pct.map(|p| p.min(100)),
        }));
    }

    /// Updates the currently shown blocking task's detail text and optional progress %.
    pub fn update_busy(&mut self, detail: impl Into<String>, progress_pct: Option<u8>) {
        let current_title = self
            .busy_task
            .peek()
            .as_ref()
            .map(|b| b.title.clone())
            .unwrap_or_default();
        self.busy_task.set(Some(BusyNotice {
            title: current_title,
            detail: detail.into(),
            progress_pct: progress_pct.map(|p| p.min(100)),
        }));
    }

    /// Dismisses the global blocking progress overlay.
    pub fn stop_busy(&mut self) {
        self.busy_task.set(None);
    }

    /// Shows an error-styled status toast and auto-dismisses it after 5 seconds unless replaced.
    pub fn notify_error(&mut self, msg: impl Into<String>) {
        self.push_toast(msg.into(), true);
    }

    fn push_toast(&mut self, message: String, is_error: bool) {
        let notice = ToastNotice {
            message: message.clone(),
            is_error,
        };
        self.toast.set(Some(notice));
        let mut toast_sig = self.toast;
        spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            let matches = toast_sig
                .peek()
                .as_ref()
                .is_some_and(|t| t.message == message && t.is_error == is_error);
            if matches {
                toast_sig.set(None);
            }
        });
    }
}
