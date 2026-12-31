//! Chrome du navigateur, peint à la main.
//!
//! Presque tout passe par le `Painter` — rectangles arrondis, icônes
//! vectorielles, textes — plutôt que par des widgets d'egui : le rendu reste
//! monochrome, aligné sur alonestars.com, et ne dépend pas du thème d'egui.
//! Seul le champ d'adresse est un vrai widget, parce qu'il lui faut un curseur,
//! une sélection et la saisie clavier.

use std::rc::Rc;

use egui::{
    pos2, vec2, Align, Align2, Color32, FontId, Frame, Margin, Painter, Pos2, Rect, Sense, Shape,
    Stroke, StrokeKind, Ui, UiBuilder,
};

use crate::app::AppState;

pub const TAB_H: f32 = 36.0;
pub const NAV_H: f32 = 46.0;
/// Hauteur du chrome en points, convertie en pixels physiques par l'appelant.
pub const CHROME_HEIGHT: f32 = TAB_H + NAV_H;

const TAB_W: f32 = 210.0;
const TAB_MIN_W: f32 = 112.0;
const BTN: f32 = 30.0;
const RADIUS: u8 = 7;
const META_W: f32 = 168.0;
/// Largeur d'un contrôle de fenêtre (réduire, agrandir, fermer), dans la
/// rangée d'onglets puisque la fenêtre n'a plus de barre de titre.
const CTRL_W: f32 = 44.0;
const MENU_W: f32 = 218.0;
const ROW_H: f32 = 30.0;

// Palette relevée sur alonestars.com : noir, filets fins, gris.
const BG: Color32 = Color32::from_rgb(0, 0, 0);
const SURFACE: Color32 = Color32::from_rgb(13, 13, 15);
const HOVER: Color32 = Color32::from_rgb(23, 23, 26);
const FIELD: Color32 = Color32::from_rgb(11, 11, 13);
const LINE: Color32 = Color32::from_rgb(38, 38, 42);
const LINE_SOFT: Color32 = Color32::from_rgb(28, 28, 31);
const LINE_FOCUS: Color32 = Color32::from_rgb(74, 74, 82);
const TEXT: Color32 = Color32::from_rgb(232, 232, 234);
const TEXT2: Color32 = Color32::from_rgb(163, 163, 171);
const TEXT3: Color32 = Color32::from_rgb(99, 99, 108);
const OFF: Color32 = Color32::from_rgb(58, 58, 64);

#[derive(Debug)]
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

/// Point d'entrée : peint les deux rangées du chrome, applique les actions
/// demandées et renvoie la hauteur occupée (en points).
/// Un chargement qui n'en finit pas se dit au lieu de laisser une page blanche :
/// au-delà de quinze secondes sans rien de rendu, une bande explique l'attente.
fn banniere_attente(state: &Rc<AppState>, painter: &Painter, nav: Rect) {
    let attente = {
        let tabs = state.tabs.borrow();
        tabs.get(*state.active.borrow())
            .and_then(|tab| tab.state.attente())
    };
    let Some(attente) = attente else {
        return;
    };
    if attente < std::time::Duration::from_secs(15) {
        return;
    }
    let rect = Rect::from_min_size(
        pos2(nav.left() + 8.0, nav.bottom() + 8.0),
        vec2((nav.width() - 16.0).max(0.0), 24.0),
    );
    painter.rect_filled(rect, 5, Color32::from_rgb(0x2a, 0x14, 0x12));
    painter.rect_stroke(
        rect,
        5,
        Stroke::new(1.0, Color32::from_rgb(0x6b, 0x27, 0x1f)),
        StrokeKind::Inside,
    );
    painter.text(
        pos2(rect.left() + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        format!(
            "Le moteur n'a rien rendu depuis {} s — la page ne répond pas",
            attente.as_secs()
        ),
        FontId::proportional(11.5),
        Color32::from_rgb(0xe8, 0xc8, 0xc4),
    );
}

pub fn chrome(state: &Rc<AppState>, ui: &mut Ui) -> f32 {
    let scale = state.window.scale_factor() as f32;
    let rect = ui.max_rect();
    let painter = ui.painter().clone();
    let mut actions: Vec<UiAction> = Vec::new();

    let strip = Rect::from_min_size(rect.min, vec2(rect.width(), TAB_H));
    let nav = Rect::from_min_size(
        pos2(rect.left(), rect.top() + TAB_H),
        vec2(rect.width(), NAV_H),
    );
    painter.rect_filled(Rect::from_min_max(rect.min, nav.max), 0, BG);

    // Les contrôles de fenêtre occupent la droite de la rangée d'onglets :
    // la fenêtre est sans décoration, titre et boutons système intégrés.
    let tabs_width = (strip.width() - 3.0 * CTRL_W).max(0.0);
    let tabs_area = Rect::from_min_size(strip.min, vec2(tabs_width, TAB_H));

    shortcuts(state, ui, &mut actions);
    tab_strip(state, ui, &painter, tabs_area, &mut actions);
    window_controls(state, ui, &painter, strip);
    nav_bar(state, ui, &painter, nav, &mut actions);
    menu(state, ui, &painter, nav, &mut actions);
    banniere_attente(state, &painter, nav);

    state.apply_actions(actions);
    CHROME_HEIGHT * scale
}

fn shortcuts(state: &Rc<AppState>, ui: &Ui, actions: &mut Vec<UiAction>) {
    let cmd = ui.input(|i| i.modifiers.command);
    let alt = ui.input(|i| i.modifiers.alt);
    let pressed = |key: egui::Key| ui.input(|i| i.key_pressed(key));

    if cmd && pressed(egui::Key::T) {
        actions.push(UiAction::NewTab);
    }
    if cmd && pressed(egui::Key::W) {
        actions.push(UiAction::CloseTab(*state.active.borrow()));
    }
    if cmd && pressed(egui::Key::L) {
        state.focus_address.set(true);
    }
    if (cmd && pressed(egui::Key::R)) || pressed(egui::Key::F5) {
        actions.push(UiAction::Reload);
    }
    if alt && pressed(egui::Key::ArrowLeft) {
        actions.push(UiAction::Back);
    }
    if alt && pressed(egui::Key::ArrowRight) {
        actions.push(UiAction::Forward);
    }
    if cmd && (pressed(egui::Key::Plus) || pressed(egui::Key::Equals)) {
        actions.push(UiAction::Zoom(0.1));
    }
    if cmd && pressed(egui::Key::Minus) {
        actions.push(UiAction::Zoom(-0.1));
    }
    if cmd && pressed(egui::Key::Num0) {
        actions.push(UiAction::ZoomReset);
    }
    if pressed(egui::Key::Escape) {
        state.menu_open.set(false);
    }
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

fn tab_strip(
    state: &Rc<AppState>,
    ui: &Ui,
    painter: &Painter,
    strip: Rect,
    actions: &mut Vec<UiAction>,
) {
    let active = *state.active.borrow();
    let tabs = state.tabs.borrow();
    let count = tabs.len();

    // La partie défilante réserve la marge gauche, le bouton « + » et son
    // écart, la méta à droite : les onglets ne peuvent pas empiéter dessus.
    let usable = (strip.width() - 8.0 - BTN - META_W - 6.0).max(80.0);
    // Chaque onglet occupe `tab_w` plus deux points de gouttière : sans les
    // déduire ici, la rangée déborderait déjà de deux points par onglet.
    let tab_w = if count == 0 {
        TAB_W
    } else {
        (usable / count as f32 - 2.0).clamp(TAB_MIN_W, TAB_W)
    };
    let top = strip.top() + 4.0;
    let height = TAB_H - 8.0;

    // Partie visible de la rangée : au-delà, les onglets défilent.
    let track = Rect::from_min_size(pos2(strip.left() + 8.0, top), vec2(usable, height));
    let total = count as f32 * (tab_w + 2.0);
    let max_scroll = (total - track.width()).max(0.0);

    // Molette au-dessus de la rangée : elle la fait défiler au lieu de la page.
    let survole = ui
        .input(|i| i.pointer.latest_pos())
        .is_some_and(|p| track.contains(p));
    if survole {
        let delta = ui.input(|i| i.smooth_scroll_delta);
        let pas = if delta.x.abs() > delta.y.abs() {
            delta.x
        } else {
            delta.y
        };
        if pas != 0.0 {
            state
                .tab_scroll
                .set((state.tab_scroll.get() - pas).clamp(0.0, max_scroll));
        }
    }

    // Un onglet qu'on vient d'ouvrir, de fermer ou de choisir ne doit pas
    // rester hors champ : la rangée se décale juste ce qu'il faut.
    if state.reveal_tab.get() {
        let left = active as f32 * (tab_w + 2.0);
        let right = left + tab_w;
        let mut scroll = state.tab_scroll.get();
        if left < scroll {
            scroll = left;
        } else if right > scroll + track.width() {
            scroll = right - track.width();
        }
        state.tab_scroll.set(scroll.clamp(0.0, max_scroll));
        state.reveal_tab.set(false);
    }
    let scroll = state.tab_scroll.get().clamp(0.0, max_scroll);
    state.tab_scroll.set(scroll);
    let clipped = painter.with_clip_rect(track);

    for i in 0..count {
        let tab_rect = Rect::from_min_size(
            pos2(track.left() + i as f32 * (tab_w + 2.0) - scroll, top),
            vec2(tab_w, height),
        );
        if tab_rect.right() < track.left() || tab_rect.left() >= track.right() {
            continue;
        }
        // Le dessin et le clic s'arrêtent au bord de la partie visible.
        let hit = tab_rect.intersect(track);

        let tab = &tabs[i];
        let is_active = i == active;
        let id = ui.scope_id().with(("tab", i));
        let response = ui.interact(hit, id, Sense::click());
        let hovered = response.hovered();

        if is_active {
            clipped.rect_filled(tab_rect, RADIUS, HOVER);
            clipped.rect_stroke(tab_rect, RADIUS, Stroke::new(1.0, LINE), StrokeKind::Inside);
        } else if hovered {
            clipped.rect_filled(tab_rect, RADIUS, SURFACE);
        }

        let close_zone = Rect::from_center_size(
            pos2(tab_rect.right() - 14.0, tab_rect.center().y),
            vec2(18.0, 18.0),
        );
        let show_close = is_active || hovered;
        let label_left = tab_rect.left() + 11.0;
        let label_right = tab_rect.right() - if show_close { 28.0 } else { 11.0 };

        if tab.state.loading.get() {
            clipped.circle_filled(pos2(tab_rect.left() + 6.0, tab_rect.center().y), 1.8, TEXT2);
        }

        let title = tab.state.title.borrow().clone();
        let title = if title.trim().is_empty() {
            "Nouvel onglet".to_string()
        } else {
            title
        };
        let room = (label_right - label_left).max(8.0);
        let max_chars = (room / 6.1) as usize;
        let color = if is_active {
            TEXT
        } else if hovered {
            TEXT2
        } else {
            TEXT3
        };
        clipped.text(
            pos2(label_left, tab_rect.center().y),
            Align2::LEFT_CENTER,
            truncate(&title, max_chars),
            FontId::proportional(12.0),
            color,
        );

        if show_close {
            let close_hit = close_zone.intersect(track);
            let close = ui.interact(close_hit, id.with("close"), Sense::click());
            if close.hovered() {
                clipped.rect_filled(close_hit, 4, LINE);
            }
            icon_close(
                &clipped,
                close_zone.center(),
                9.0,
                if close.hovered() { TEXT } else { TEXT2 },
            );
            if close.clicked() {
                actions.push(UiAction::CloseTab(i));
            }
        }

        let in_close = response
            .interact_pointer_pos()
            .is_some_and(|p| close_zone.contains(p));
        if response.clicked() && !(show_close && in_close) {
            actions.push(UiAction::SelectTab(i));
        }
        if response.middle_clicked() {
            actions.push(UiAction::CloseTab(i));
        }
    }

    // « + » : il suit les onglets tant qu'ils tiennent, puis reste collé au bord
    // droit de la partie visible — la rangée défile sous lui.
    let plus_x = track.left() + (total - scroll).min(track.width()) + 4.0;
    let plus_rect = Rect::from_min_size(pos2(plus_x, top), vec2(height, height));
    let plus = ui.interact(plus_rect, ui.scope_id().with("tab-new"), Sense::click());
    if plus.hovered() {
        painter.rect_filled(plus_rect, RADIUS, SURFACE);
    }
    icon_plus(
        painter,
        plus_rect.center(),
        11.0,
        if plus.hovered() { TEXT } else { TEXT2 },
    );
    if plus.clicked() {
        actions.push(UiAction::NewTab);
    }
    plus.on_hover_text("Nouvel onglet (Ctrl+T)");

    // Bords en dégradé : ils disent que la rangée continue au-delà.
    if scroll > 0.0 {
        fondu(&clipped, track, true);
    }
    if scroll < max_scroll {
        fondu(&clipped, track, false);
    }

    // Zone vide de la rangée : glisser déplace la fenêtre, double-clic
    // l'agrandit — le rôle de la barre de titre qui n'existe plus.
    let drag_from = (plus_rect.right() + 2.0).max(strip.left());
    let drag_rect = Rect::from_min_max(pos2(drag_from, strip.top()), strip.max);
    if drag_rect.width() > 8.0 {
        let drag = ui.interact(
            drag_rect,
            ui.scope_id().with("window-drag"),
            Sense::click_and_drag(),
        );
        if drag.drag_started() {
            let _ = state.window.drag_window();
        }
        if drag.double_clicked() {
            state.window.set_maximized(!state.window.is_maximized());
        }
    }

    meta(state, painter, strip);
}

/// Voile en dégradé sur un bord de la rangée d'onglets : opaque au bord,
/// transparent vers l'intérieur. Fait de quelques bandes — le rendu reste
/// monochrome et ne demande pas de maillage.
fn fondu(painter: &Painter, track: Rect, gauche: bool) {
    const BANDES: usize = 6;
    const LARGEUR: f32 = 16.0;
    let w = LARGEUR / BANDES as f32;
    for i in 0..BANDES {
        let alpha = (205.0 * (1.0 - i as f32 / BANDES as f32)) as u8;
        let x = if gauche {
            track.left() + i as f32 * w
        } else {
            track.right() - (i as f32 + 1.0) * w
        };
        let bande = Rect::from_min_size(pos2(x, track.top()), vec2(w, track.height()));
        painter.rect_filled(bande, 0, Color32::from_rgba_unmultiplied(0, 0, 0, alpha));
    }
}

/// Rappel discret, en monospace, de l'état du bloqueur et du moteur.
fn meta(state: &Rc<AppState>, painter: &Painter, strip: Rect) {
    let blocked = state.blocked.get();
    let label = if blocked > 0 {
        format!("{blocked} BLOQUÉES · SERVO 0.9")
    } else {
        "SERVO 0.9".to_string()
    };
    painter.text(
        pos2(strip.right() - 12.0, strip.center().y),
        Align2::RIGHT_CENTER,
        label,
        FontId::monospace(9.5),
        TEXT3,
    );
}

/// Réduire, agrandir/restaurer et fermer, dessinés dans la rangée d'onglets
/// puisque la fenêtre n'a pas de barre de titre.
fn window_controls(state: &Rc<AppState>, ui: &Ui, painter: &Painter, strip: Rect) {
    let cell = vec2(CTRL_W, TAB_H);
    let minimize_rect = Rect::from_min_size(pos2(strip.right() - 3.0 * CTRL_W, strip.top()), cell);
    let maximize_rect = Rect::from_min_size(pos2(strip.right() - 2.0 * CTRL_W, strip.top()), cell);
    let close_rect = Rect::from_min_size(pos2(strip.right() - CTRL_W, strip.top()), cell);

    let minimize = ui.interact(minimize_rect, ui.scope_id().with("win-min"), Sense::click());
    if minimize.hovered() {
        painter.rect_filled(minimize_rect, 0, SURFACE);
    }
    icon_minimize(
        painter,
        minimize_rect.center(),
        10.0,
        if minimize.hovered() { TEXT } else { TEXT2 },
    );
    if minimize.clicked() {
        state.window.set_minimized(true);
    }
    minimize.on_hover_text("Réduire");

    let maximize = ui.interact(maximize_rect, ui.scope_id().with("win-max"), Sense::click());
    if maximize.hovered() {
        painter.rect_filled(maximize_rect, 0, SURFACE);
    }
    let tint = if maximize.hovered() { TEXT } else { TEXT2 };
    if state.window.is_maximized() {
        icon_restore(painter, maximize_rect.center(), 9.0, tint);
    } else {
        icon_maximize(painter, maximize_rect.center(), 9.0, tint);
    }
    if maximize.clicked() {
        state.window.set_maximized(!state.window.is_maximized());
    }
    maximize.on_hover_text("Agrandir ou restaurer");

    let close = ui.interact(close_rect, ui.scope_id().with("win-close"), Sense::click());
    if close.hovered() {
        painter.rect_filled(close_rect, 0, Color32::from_rgb(0xc4, 0x2b, 0x1c));
    }
    icon_close(
        painter,
        close_rect.center(),
        10.0,
        if close.hovered() {
            Color32::WHITE
        } else {
            TEXT2
        },
    );
    if close.clicked() {
        state.quit.set(true);
    }
    close.on_hover_text("Fermer");
}

fn nav_bar(
    state: &Rc<AppState>,
    ui: &mut Ui,
    painter: &Painter,
    nav: Rect,
    actions: &mut Vec<UiAction>,
) {
    painter.line_segment(
        [
            pos2(nav.left(), nav.bottom() - 0.5),
            pos2(nav.right(), nav.bottom() - 0.5),
        ],
        Stroke::new(1.0, LINE_SOFT),
    );

    let (can_back, can_forward, loading, url) = {
        let tabs = state.tabs.borrow();
        match tabs.get(*state.active.borrow()) {
            Some(tab) => (
                tab.state.can_back.get(),
                tab.state.can_forward.get(),
                tab.state.loading.get(),
                tab.state.url.borrow().clone(),
            ),
            None => (false, false, false, String::new()),
        }
    };

    let cy = nav.center().y;
    let mut x = nav.left() + 8.0;
    let back_rect = Rect::from_center_size(pos2(x + BTN / 2.0, cy), vec2(BTN, BTN));
    x += BTN + 2.0;
    let forward_rect = Rect::from_center_size(pos2(x + BTN / 2.0, cy), vec2(BTN, BTN));
    x += BTN + 2.0;
    let reload_rect = Rect::from_center_size(pos2(x + BTN / 2.0, cy), vec2(BTN, BTN));
    x += BTN + 8.0;

    let back = IconButton {
        rect: back_rect,
        id: ui.scope_id().with("back"),
        enabled: can_back,
        tooltip: "Précédent (Alt+←)",
        icon: icon_back,
    };
    if icon_button(ui, painter, back) {
        actions.push(UiAction::Back);
    }
    let forward = IconButton {
        rect: forward_rect,
        id: ui.scope_id().with("forward"),
        enabled: can_forward,
        tooltip: "Suivant (Alt+→)",
        icon: icon_forward,
    };
    if icon_button(ui, painter, forward) {
        actions.push(UiAction::Forward);
    }
    let reload = IconButton {
        rect: reload_rect,
        id: ui.scope_id().with("reload"),
        enabled: true,
        tooltip: "Recharger (Ctrl+R)",
        icon: icon_reload,
    };
    if icon_button(ui, painter, reload) {
        actions.push(UiAction::Reload);
    }

    let menu_rect = Rect::from_center_size(pos2(nav.right() - 8.0 - BTN / 2.0, cy), vec2(BTN, BTN));
    let field = Rect::from_min_max(pos2(x, cy - 15.0), pos2(menu_rect.left() - 8.0, cy + 15.0));

    let field_id = ui.scope_id().with("address");
    if state.focus_address.get() {
        ui.memory_mut(|memory| memory.request_focus(field_id));
        state.focus_address.set(false);
    }
    let focused = ui.memory(|memory| memory.has_focus(field_id));

    painter.rect_filled(field, RADIUS, if focused { SURFACE } else { FIELD });
    painter.rect_stroke(
        field,
        RADIUS,
        Stroke::new(1.0, if focused { LINE_FOCUS } else { LINE }),
        StrokeKind::Inside,
    );

    let inner = Rect::from_min_max(
        pos2(field.left() + 10.0, field.top() + 2.0),
        pos2(field.right() - 10.0, field.bottom() - 2.0),
    );
    let active = *state.active.borrow();
    let mut submitted: Option<String> = None;
    {
        let mut tabs = state.tabs.borrow_mut();
        if let Some(tab) = tabs.get_mut(active) {
            if !focused && tab.edit != url {
                tab.edit = url;
            }
            let response = ui
                .scope_builder(
                    UiBuilder::new()
                        .max_rect(inner)
                        .layout(egui::Layout::left_to_right(Align::Center)),
                    |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut tab.edit)
                                .id(field_id)
                                .frame(Frame::NONE)
                                .margin(Margin::ZERO)
                                .font(FontId::proportional(12.5))
                                .text_color(if focused { TEXT } else { TEXT2 })
                                .hint_text("Rechercher ou saisir une adresse")
                                .desired_width(f32::INFINITY)
                                .align(Align2::LEFT_CENTER),
                        )
                    },
                )
                .inner;
            if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                submitted = Some(tab.edit.clone());
            }
        }
    }
    if let Some(location) = submitted {
        actions.push(UiAction::Navigate(location));
    }

    let menu_open = state.menu_open.get();
    let menu_response = ui.interact(menu_rect, ui.scope_id().with("menu"), Sense::click());
    if menu_open || menu_response.hovered() {
        painter.rect_filled(menu_rect, RADIUS, SURFACE);
    }
    icon_menu(
        painter,
        menu_rect.center(),
        14.0,
        if menu_open || menu_response.hovered() {
            TEXT
        } else {
            TEXT2
        },
    );
    if menu_response.clicked() {
        state.menu_open.set(!menu_open);
    }
    menu_response.on_hover_text("Menu");

    if loading {
        let clip = painter.with_clip_rect(nav);
        let width = (nav.width() * 0.3).min(260.0);
        let travel = nav.width() + width;
        let phase = (ui.input(|i| i.time) as f32 * 0.42).rem_euclid(1.0);
        let left = nav.left() - width + phase * travel;
        clip.rect_filled(
            Rect::from_min_size(pos2(left, nav.bottom() - 2.0), vec2(width, 2.0)),
            1,
            TEXT2,
        );
    }
}

fn menu(state: &Rc<AppState>, ui: &Ui, painter: &Painter, nav: Rect, actions: &mut Vec<UiAction>) {
    if !state.menu_open.get() {
        return;
    }
    let items = [
        ("Nouvel onglet", "Ctrl+T", UiAction::NewTab),
        ("Recharger", "Ctrl+R", UiAction::Reload),
        ("Zoom avant", "Ctrl++", UiAction::Zoom(0.1)),
        ("Zoom arrière", "Ctrl+-", UiAction::Zoom(-0.1)),
        ("Zoom à 100 %", "Ctrl+0", UiAction::ZoomReset),
        ("Quitter", "", UiAction::Quit),
    ];
    let rows = items.len();
    let height = 8.0 + ROW_H * rows as f32;
    let panel = Rect::from_min_size(
        pos2(nav.right() - 8.0 - MENU_W, nav.bottom() + 6.0),
        vec2(MENU_W, height),
    );
    painter.rect_filled(panel, RADIUS, SURFACE);
    painter.rect_stroke(panel, RADIUS, Stroke::new(1.0, LINE), StrokeKind::Inside);

    for (i, (label, shortcut, action)) in items.into_iter().enumerate() {
        let row = Rect::from_min_size(
            pos2(panel.left() + 4.0, panel.top() + 4.0 + ROW_H * i as f32),
            vec2(MENU_W - 8.0, ROW_H),
        );
        if i + 1 == rows {
            painter.line_segment(
                [
                    pos2(row.left() + 6.0, row.top() - 2.0),
                    pos2(row.right() - 6.0, row.top() - 2.0),
                ],
                Stroke::new(1.0, LINE_SOFT),
            );
        }
        let response = ui.interact(row, ui.scope_id().with(("menu-item", i)), Sense::click());
        if response.hovered() {
            painter.rect_filled(row, 5, HOVER);
        }
        painter.text(
            pos2(row.left() + 10.0, row.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(12.0),
            if response.hovered() { TEXT } else { TEXT2 },
        );
        if !shortcut.is_empty() {
            painter.text(
                pos2(row.right() - 10.0, row.center().y),
                Align2::RIGHT_CENTER,
                shortcut,
                FontId::monospace(9.5),
                TEXT3,
            );
        }
        if response.clicked() {
            actions.push(action);
            state.menu_open.set(false);
            break;
        }
    }

    if ui.input(|i| i.pointer.any_click()) {
        if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
            if !panel.contains(pos) && !nav.contains(pos) {
                state.menu_open.set(false);
            }
        }
    }
}

/// Bouton d'icône du chrome : un rect, une action, une infobulle.
struct IconButton {
    rect: Rect,
    id: egui::Id,
    enabled: bool,
    tooltip: &'static str,
    icon: fn(&Painter, Pos2, f32, Color32),
}

fn icon_button(ui: &Ui, painter: &Painter, button: IconButton) -> bool {
    let response = ui.interact(button.rect, button.id, Sense::click());
    let hovered = button.enabled && response.hovered();
    if hovered {
        painter.rect_filled(button.rect, RADIUS, SURFACE);
    }
    let tint = if !button.enabled {
        OFF
    } else if hovered {
        TEXT
    } else {
        TEXT2
    };
    (button.icon)(painter, button.rect.center(), 16.0, tint);
    let clicked = button.enabled && response.clicked();
    if button.enabled {
        response.on_hover_text(button.tooltip);
    }
    clicked
}

// ── Icônes ────────────────────────────────────────────────────────────────
// Dessinées au trait plutôt qu'écrites en caractères : aucune dépendance à la
// couverture d'une police, et un rendu identique partout.

fn icon_back(painter: &Painter, c: Pos2, s: f32, color: Color32) {
    let stroke = Stroke::new(1.5, color);
    let left = c.x - s * 0.3;
    let right = c.x + s * 0.24;
    painter.line_segment([pos2(right, c.y), pos2(left, c.y)], stroke);
    painter.line_segment(
        [pos2(left + s * 0.16, c.y - s * 0.22), pos2(left, c.y)],
        stroke,
    );
    painter.line_segment(
        [pos2(left, c.y), pos2(left + s * 0.16, c.y + s * 0.22)],
        stroke,
    );
}

fn icon_forward(painter: &Painter, c: Pos2, s: f32, color: Color32) {
    let stroke = Stroke::new(1.5, color);
    let left = c.x - s * 0.24;
    let right = c.x + s * 0.3;
    painter.line_segment([pos2(left, c.y), pos2(right, c.y)], stroke);
    painter.line_segment(
        [pos2(right - s * 0.16, c.y - s * 0.22), pos2(right, c.y)],
        stroke,
    );
    painter.line_segment(
        [pos2(right, c.y), pos2(right - s * 0.16, c.y + s * 0.22)],
        stroke,
    );
}

fn icon_reload(painter: &Painter, c: Pos2, s: f32, color: Color32) {
    let radius = s * 0.3;
    let start = 0.9_f32;
    let sweep = std::f32::consts::TAU - 1.3;
    let mut points = Vec::with_capacity(25);
    for i in 0..=24 {
        let angle = start + sweep * (i as f32 / 24.0);
        points.push(pos2(c.x + radius * angle.cos(), c.y + radius * angle.sin()));
    }
    let stroke = Stroke::new(1.5, color);
    painter.add(Shape::line(points, stroke));

    let angle = start + sweep;
    let tip = pos2(c.x + radius * angle.cos(), c.y + radius * angle.sin());
    let tangent = vec2(-angle.sin(), angle.cos());
    let normal = vec2(tangent.y, -tangent.x);
    let head = tip - tangent * (s * 0.26);
    painter.add(Shape::convex_polygon(
        vec![tip, head + normal * (s * 0.15), head - normal * (s * 0.15)],
        color,
        Stroke::NONE,
    ));
}

fn icon_menu(painter: &Painter, c: Pos2, s: f32, color: Color32) {
    let stroke = Stroke::new(1.4, color);
    for offset in [-0.32_f32, 0.0, 0.32] {
        let y = c.y + s * offset;
        painter.line_segment([pos2(c.x - s * 0.36, y), pos2(c.x + s * 0.36, y)], stroke);
    }
}

fn icon_close(painter: &Painter, c: Pos2, s: f32, color: Color32) {
    let stroke = Stroke::new(1.3, color);
    painter.line_segment(
        [
            pos2(c.x - s * 0.5, c.y - s * 0.5),
            pos2(c.x + s * 0.5, c.y + s * 0.5),
        ],
        stroke,
    );
    painter.line_segment(
        [
            pos2(c.x + s * 0.5, c.y - s * 0.5),
            pos2(c.x - s * 0.5, c.y + s * 0.5),
        ],
        stroke,
    );
}

fn icon_plus(painter: &Painter, c: Pos2, s: f32, color: Color32) {
    let stroke = Stroke::new(1.4, color);
    painter.line_segment([pos2(c.x - s * 0.6, c.y), pos2(c.x + s * 0.6, c.y)], stroke);
    painter.line_segment([pos2(c.x, c.y - s * 0.6), pos2(c.x, c.y + s * 0.6)], stroke);
}

fn icon_minimize(painter: &Painter, c: Pos2, s: f32, color: Color32) {
    let stroke = Stroke::new(1.1, color);
    painter.line_segment([pos2(c.x - s * 0.5, c.y), pos2(c.x + s * 0.5, c.y)], stroke);
}

fn icon_maximize(painter: &Painter, c: Pos2, s: f32, color: Color32) {
    let stroke = Stroke::new(1.1, color);
    painter.rect_stroke(
        Rect::from_center_size(c, vec2(s, s)),
        1,
        stroke,
        StrokeKind::Inside,
    );
}

fn icon_restore(painter: &Painter, c: Pos2, s: f32, color: Color32) {
    let stroke = Stroke::new(1.1, color);
    let back = Rect::from_center_size(c + vec2(s * 0.18, -s * 0.18), vec2(s * 0.8, s * 0.8));
    let front = Rect::from_center_size(c - vec2(s * 0.18, -s * 0.18), vec2(s * 0.8, s * 0.8));
    painter.rect_stroke(front, 1, stroke, StrokeKind::Inside);
    painter.line_segment([back.left_top(), back.right_top()], stroke);
    painter.line_segment([back.right_top(), back.right_bottom()], stroke);
}
