//! Recipes: the saved ones, a new one, and the selected one in detail.

use super::recipe_detail::{RecipeDetail, StepDraft};
use crate::actions::recipes::{create_recipe, delete_recipe};
use crate::state::{AppServices, AppState};
use crate::theme::SectionHeader;
use dioxus::prelude::*;
use palettier_domain::paint::{PaintSystem, Technique};
use palettier_domain::recipe::Recipe;

#[component]
pub fn RecipesView() -> Element {
    let state = use_context::<AppState>();

    let locale = *state.locale.read();

    let selected_idx = use_signal(|| 0usize);
    let new_name = use_signal(String::new);
    let new_subject = use_signal(String::new);
    let draft = StepDraft {
        technique: use_signal(|| Technique::Glaze),
        mix: use_signal(String::new),
        notes: use_signal(String::new),
    };

    let recipes = state.recipes.read().clone();
    let current = recipes.get(*selected_idx.read()).cloned();
    let mut show_new = use_signal(|| recipes.is_empty());

    rsx! {
        div {
            SectionHeader {
                title: locale.tr("Recettes", "Recipes").to_string(),
                subtitle: match *state.paint_system.read() {
                    PaintSystem::Oil => locale.tr(
                        "Construisez vos enchaînements de couches à l'huile, vérifiez la règle du gras sur maigre et déroulez le calendrier jusqu'au vernis.",
                        "Build multi-step oil sequences, validate the fat-over-lean rule, and preview the timeline through final varnish.",
                    ),
                    PaintSystem::Acrylic => locale.tr(
                        "Construisez vos enchaînements de couches acryliques, avec ou sans finition à l'huile, et déroulez le calendrier jusqu'au vernis.",
                        "Build acrylic layer sequences, with or without an oil finish, and preview the timeline through final varnish.",
                    ),
                }
                .to_string(),
                actions: rsx! {
                    button {
                        class: if show_new() { "btn" } else { "btn-primary" },
                        onclick: move |_| show_new.set(!show_new()),
                        if show_new() {
                            {locale.tr("Fermer", "Close")}
                        } else {
                            {locale.tr("+ Nouvelle recette", "+ New recipe")}
                        }
                    }
                }
            }

            div { class: "grid-2 u-gtc-1fr-2fr",
                div {
                    if show_new() {
                        NewRecipeCard { new_name, new_subject, selected_idx, show_new }
                    }
                    div { class: "card",
                        h3 { class: "card-title", {locale.tr("Mes recettes", "My recipes")}, " ({recipes.len()})" }
                        for (idx, rec) in recipes.into_iter().enumerate() {
                            RecipeItem { idx, recipe: rec, selected_idx }
                        }
                    }

                }

                div {
                    if let Some(recipe) = current {
                        RecipeDetail { recipe, draft }
                    } else {
                        div { class: "card",
                            p { class: "muted", {locale.tr("Choisissez une recette dans la liste, ou créez-en une avec « + Nouvelle recette ».", "Pick a recipe in the list, or create one with “+ New recipe”.")} }
                        }
                    }

                }
            }
        }
    }
}

/// One saved recipe: clicking selects it, its button deletes it.
#[component]
fn RecipeItem(idx: usize, recipe: Recipe, selected_idx: Signal<usize>) -> Element {
    let services = use_context::<AppServices>();
    let mut state = use_context::<AppState>();
    let locale = *state.locale.read();

    let is_sel = *selected_idx.read() == idx;
    let delete = move |id: i64, e: Event<MouseData>| {
        e.stop_propagation();
        let services = services.clone();
        spawn(async move {
            let loc = *state.locale.read();
            if delete_recipe(&services, id).await.is_ok() {
                selected_idx.set(0);
                state.refresh_recipes(&services).await;
                state.notify(loc.tr("Recette supprimée.", "Recipe deleted."));
            }
        });
    };

    rsx! {
        div {
            class: "card-subtle row-between",
            style: if is_sel { "margin-bottom: 8px; border-color: var(--accent); cursor: pointer;" } else { "margin-bottom: 8px; cursor: pointer;" },
            onclick: move |_| selected_idx.set(idx),
            div {
                div { class: "u-fw-600", "{recipe.name}" }
                div { class: "muted u-fs-11p5", "{recipe.subject} · {recipe.steps.len()} ", {locale.tr("étape(s)", "step(s)")} }
            }
            if let (true, Some(id)) = (is_sel, recipe.id) {
                button {
                    class: "btn-danger u-p-3-7 u-fs-11",
                    onclick: move |e| delete(id, e),
                    {locale.tr("Supprimer", "Delete")}
                }
            }
        }
    }
}

#[component]
fn NewRecipeCard(
    new_name: Signal<String>,
    new_subject: Signal<String>,
    selected_idx: Signal<usize>,
    show_new: Signal<bool>,
) -> Element {
    let services = use_context::<AppServices>();
    let mut state = use_context::<AppState>();
    let locale = *state.locale.read();

    let create = move |_| {
        let name = new_name.read().clone();
        let subject = new_subject.read().clone();
        let services = services.clone();
        spawn(async move {
            let loc = *state.locale.read();
            if let Ok(Some(saved)) = create_recipe(&services, &name, &subject).await {
                new_name.set(String::new());
                new_subject.set(String::new());
                state.refresh_recipes(&services).await;
                // Open the new recipe, so the next step lands in it.
                let position = state.recipes.peek().iter().position(|r| r.id == saved.id);
                if let Some(idx) = position {
                    selected_idx.set(idx);
                }
                show_new.set(false);
                state.notify(loc.tr("Recette créée.", "Recipe created."));
            }
        });
    };

    rsx! {
        div { class: "card",
            h3 { class: "card-title", {locale.tr("Nouvelle recette", "New recipe")} }
            div { class: "u-mb-8",
                label { class: "field-label", {locale.tr("Nom de la recette", "Recipe Name")} }
                input {
                    r#type: "text",
                    class: "u-w-100pct",
                    placeholder: locale.tr("Ex: Carnation chaude en 4 étapes", "e.g. Warm Skin Tone in 4 Steps"),
                    value: "{new_name}",
                    oninput: move |e| new_name.set(e.value()),
                }
            }
            div { class: "u-mb-12",
                label { class: "field-label", {locale.tr("Sujet / Matière", "Subject / Material")} }
                input {
                    r#type: "text",
                    class: "u-w-100pct",
                    placeholder: locale.tr("Ex: Visage, Cuir usé, Drapé rouge…", "e.g. Face, Worn Leather, Red Cloak…"),
                    value: "{new_subject}",
                    oninput: move |e| new_subject.set(e.value()),
                }
            }
            button {
                class: "btn-primary",
                onclick: create,
                {locale.tr("Créer la recette", "Create recipe")}
            }
        }
    }
}
