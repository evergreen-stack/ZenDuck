use std::rc::Rc;

use egui::{Context, RichText, TextEdit};

use crate::app::AppState;

pub enum UiAction {
    NewTab,
    CloseTab(usize),
    SelectTab(usize),
    Navigate(String),
    Back,
    Forward,
    Reload,
    Zoom(f32),
    ZoomReset,
    Quit,
}

fn truncate(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let truncated: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{truncated}…")
    } else {
        truncated
    }
}

fn tab_label(state: &AppState, index: usize) -> String {
    let tabs = state.tabs.borrow();
    let active = *state.active.borrow();
    match tabs.get(index) {
        Some(tab) => {
            let title = tab
                .webview
                .page_title()
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| "Nouvel onglet".to_string());
            let label = truncate(&title, 16);
            if index == active {
                label
            } else {
                format!("{label} ✕")
            }
        }
        None => "✕".to_string(),
    }
}

pub fn chrome(state: &Rc<AppState>, ctx: &Context) -> f32 {
    let scale = state.window.scale_factor() as f32;
    let mut actions: Vec<UiAction> = Vec::new();

    let tab_strip = egui::TopBottomPanel::top("tab_strip")
        .resizable(false)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(2.0);
                let count = state.tabs.borrow().len();
                for i in 0..count {
                    let label = tab_label(state, i);
                    let active = i == *state.active.borrow();
                    let fill = if active {
                        egui::Color32::from_gray(48)
                    } else {
                        egui::Color32::TRANSPARENT
                    };
                    let button = egui::Button::new(label).frame(false).fill(fill);
                    let response = ui.add(button);
                    if response.clicked() {
                        actions.push(UiAction::SelectTab(i));
                    }
                    if response.secondary_clicked() || (!active && response.middle_clicked()) {
                        actions.push(UiAction::CloseTab(i));
                    }
                }
                if ui.button("+").clicked() {
                    actions.push(UiAction::NewTab);
                }
            });
        });

    let nav_bar = egui::TopBottomPanel::top("nav_bar")
        .resizable(false)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                let (can_back, can_forward) = {
                    let tabs = state.tabs.borrow();
                    let active = *state.active.borrow();
                    tabs.get(active)
                        .map(|tab| (tab.webview.can_go_back(), tab.webview.can_go_forward()))
                        .unwrap_or((false, false))
                };
                if ui.add_enabled(can_back, egui::Button::new("←")).clicked() {
                    actions.push(UiAction::Back);
                }
                if ui
                    .add_enabled(can_forward, egui::Button::new("→"))
                    .clicked()
                {
                    actions.push(UiAction::Forward);
                }
                if ui.button("⟳").clicked() {
                    actions.push(UiAction::Reload);
                }

                let active = *state.active.borrow();
                let mut address = state
                    .tabs
                    .borrow()
                    .get(active)
                    .map(|tab| tab.address.clone())
                    .unwrap_or_default();
                let response = ui.add(
                    TextEdit::singleline(&mut address)
                        .desired_width(f32::INFINITY)
                        .hint_text("Rechercher ou saisir une adresse"),
                );
                if response.changed() {
                    if let Some(tab) = state.tabs.borrow_mut().get_mut(active) {
                        tab.address = address.clone();
                    }
                }
                if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    actions.push(UiAction::Navigate(address.clone()));
                }
                if !response.has_focus() {
                    if let Some(tab) = state.tabs.borrow().get(active) {
                        if let Some(url) = tab.webview.url() {
                            let url = url.to_string();
                            if url != tab.address {
                                if let Some(tab) = state.tabs.borrow_mut().get_mut(active) {
                                    tab.address = url;
                                }
                            }
                        }
                    }
                }

                egui::menu::menu_button(ui, RichText::new("☰").strong(), |ui| {
                    if ui.button("Nouvel onglet").clicked() {
                        actions.push(UiAction::NewTab);
                        ui.close();
                    }
                    if ui.button("Recharger la page").clicked() {
                        actions.push(UiAction::Reload);
                        ui.close();
                    }
                    if ui.button("Zoom avant").clicked() {
                        actions.push(UiAction::Zoom(0.1));
                        ui.close();
                    }
                    if ui.button("Zoom arrière").clicked() {
                        actions.push(UiAction::Zoom(-0.1));
                        ui.close();
                    }
                    if ui.button("Zoom à 100 %").clicked() {
                        actions.push(UiAction::ZoomReset);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Quitter").clicked() {
                        actions.push(UiAction::Quit);
                        ui.close();
                    }
                });
            });
        });

    state.apply_actions(actions);

    (tab_strip.response.rect.height() + nav_bar.response.rect.height()) * scale
}
