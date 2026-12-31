use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use egui_glow::glow::HasContext;
use egui_glow::{glow, EguiGlow};
use euclid::Scale;
use servo::{
    Code, DevicePoint, EventLoopWaker, InputEvent, Key, KeyState, KeyboardEvent, LoadStatus,
    Location, Modifiers, MouseButton, MouseButtonAction, MouseButtonEvent, MouseMoveEvent,
    NamedKey, RenderingContext, Servo, ServoBuilder, WebView, WebViewBuilder, WebViewDelegate,
    WheelDelta, WheelEvent, WheelMode, WindowRenderingContext,
};
use url::Url;
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton as WinitMouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{
    Key as WinitKey, KeyCode, KeyLocation, ModifiersState, NamedKey as WinitNamedKey, PhysicalKey,
};
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::{CursorIcon, ResizeDirection, Window};

use crate::adblock::{AdBlockDelegate, AdBlockList};
use crate::ui::{self, UiAction};

/// Intervalle minimal entre deux images. Sans régulateur (le contexte de rendu
/// n'a pas de vsync), le moteur redemande une image dès qu'il a fini de peindre :
/// la boucle tournait à près de 900 images par seconde sur une page immobile.
pub const INTERVALLE_IMAGE: std::time::Duration = std::time::Duration::from_millis(16);

/// Cadence de repos : passé une seconde sans entrée ni chargement, le moteur
/// redemande encore une image soixante fois par seconde alors que rien ne
/// bouge. On descend à cinq images par seconde pour ne pas chauffer pour rien :
/// toute entrée remet la pleine cadence avant que l'image suivante ne serve.
pub const INTERVALLE_REPOS: std::time::Duration = std::time::Duration::from_millis(200);

/// Durée pendant laquelle une entrée garde la cadence pleine.
const DUREE_ACTIVITE: std::time::Duration = std::time::Duration::from_secs(1);

/// Horloge d'images fournie à Servo. Sans régulateur, le moteur redemande une
/// image dès qu'il a fini de peindre : la boucle tournait à près de 900 images
/// par seconde sur une page immobile et saturait un cœur. C'est cette horloge
/// qui décide quand commence l'image suivante, et donc la charge.
struct Cadence {
    attentes: Arc<Mutex<Vec<Box<dyn Fn() + Send + 'static>>>>,
    intervalle: Arc<AtomicU64>,
}

impl Cadence {
    fn new() -> Self {
        let attentes: Arc<Mutex<Vec<Box<dyn Fn() + Send + 'static>>>> =
            Arc::new(Mutex::new(Vec::new()));
        let intervalle = Arc::new(AtomicU64::new(INTERVALLE_IMAGE.as_millis() as u64));
        let attentes_thread = attentes.clone();
        let intervalle_thread = intervalle.clone();
        std::thread::spawn(move || loop {
            let millis = intervalle_thread.load(Ordering::Relaxed).max(1);
            std::thread::sleep(std::time::Duration::from_millis(millis));
            let callbacks: Vec<Box<dyn Fn() + Send + 'static>> = {
                let mut attentes = attentes_thread.lock().expect("horloge d'images");
                std::mem::take(&mut *attentes)
            };
            for callback in callbacks {
                callback();
            }
        });
        Self {
            attentes,
            intervalle,
        }
    }

    fn regler(&self, intervalle: std::time::Duration) {
        self.intervalle
            .store(intervalle.as_millis().max(1) as u64, Ordering::Relaxed);
    }
}

impl servo::RefreshDriver for Cadence {
    fn observe_next_frame(&self, callback: Box<dyn Fn() + Send + 'static>) {
        let mut attentes = self.attentes.lock().expect("horloge d'images");
        attentes.push(callback);
    }
}

pub const HOME_URL: &str = "https://duckduckgo.com/";
pub const SEARCH_URL: &str = "https://duckduckgo.com/?q=";

pub fn parse_location(input: &str) -> Url {
    let input = input.trim();
    if input.is_empty() {
        return Url::parse(HOME_URL).expect("home URL is valid");
    }
    if let Ok(url) = Url::parse(input) {
        if url.has_host() {
            return url;
        }
    }
    if input.contains(' ') || !input.contains('.') {
        let query = url::form_urlencoded::byte_serialize(input.as_bytes()).collect::<String>();
        return Url::parse(&format!("{SEARCH_URL}{query}")).expect("search URL is valid");
    }
    Url::parse(&format!("https://{input}")).unwrap_or_else(|_| Url::parse(HOME_URL).unwrap())
}

/// IBM Plex, la typographie d'alonestars.com, embarquée dans le binaire
/// (licence OFL, voir `assets/fonts/OFL.txt`). egui n'apporte que ses polices
/// par défaut : on les remplace tout en gardant les leurs en secours pour les
/// glyphes que Plex ne couvre pas (pictogrammes, emoji).
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "IBM Plex Sans".to_owned(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/fonts/IBMPlexSans-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "IBM Plex Mono".to_owned(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/fonts/IBMPlexMono-Regular.ttf"
        ))),
    );
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "IBM Plex Sans".to_owned());
    fonts
        .families
        .entry(egui::FontFamily::Monospace)
        .or_default()
        .insert(0, "IBM Plex Mono".to_owned());
    ctx.set_fonts(fonts);

    ctx.all_styles_mut(|style| {
        style.visuals.selection.bg_fill = egui::Color32::from_rgb(0x2c, 0x2c, 0x33);
        style.visuals.selection.stroke = egui::Stroke::new(1.0, egui::Color32::WHITE);
    });
}

#[derive(Clone)]
pub struct Waker(pub EventLoopProxy<WakerEvent>);

#[derive(Debug)]
pub struct WakerEvent;

impl EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> {
        Box::new(self.clone())
    }

    fn wake(&self) {
        if let Err(error) = self.0.send_event(WakerEvent) {
            log::warn!("échec du réveil de la boucle d'événements : {error:?}");
        }
    }
}

/// Tout ce que l'interface affiche d'un onglet, entretenu par les
/// notifications de Servo plutôt que relu à chaque image : `page_title()` et
/// `url()` renvoyaient une copie par image et par onglet.
pub struct TabState {
    pub title: RefCell<String>,
    pub url: RefCell<String>,
    pub loading: Cell<bool>,
    /// Instant où le chargement en cours a commencé : sert à repérer un moteur
    /// qui ne rend plus rien, pour le dire au lieu de laisser une page blanche.
    pub debut_chargement: Cell<Option<std::time::Instant>>,
    pub can_back: Cell<bool>,
    pub can_forward: Cell<bool>,
}

impl TabState {
    fn new(url: String) -> Rc<Self> {
        Rc::new(Self {
            title: RefCell::new(String::new()),
            url: RefCell::new(url),
            loading: Cell::new(false),
            debut_chargement: Cell::new(None),
            can_back: Cell::new(false),
            can_forward: Cell::new(false),
        })
    }
}

impl TabState {
    /// Durée du chargement en cours, si l'onglet charge encore.
    pub fn attente(&self) -> Option<std::time::Duration> {
        if !self.loading.get() {
            return None;
        }
        self.debut_chargement.get().map(|debut| debut.elapsed())
    }
}

/// Un délégué par vue : les notifications arrivent avec le `WebView` concerné,
/// inutile de comparer les vues entre elles pour retrouver l'onglet.
struct TabDelegate {
    state: Rc<TabState>,
    waker: Waker,
    /// Une image est prête : le moteur l'a annoncé, on la dessinera.
    image_due: Rc<Cell<bool>>,
}

impl TabDelegate {
    fn touch(&self) {
        self.waker.wake();
    }
}

impl WebViewDelegate for TabDelegate {
    fn notify_new_frame_ready(&self, _: WebView) {
        self.image_due.set(true);
        self.touch();
    }

    fn notify_url_changed(&self, _: WebView, url: Url) {
        *self.state.url.borrow_mut() = url.to_string();
        self.touch();
    }

    fn notify_page_title_changed(&self, _: WebView, title: Option<String>) {
        *self.state.title.borrow_mut() = title.unwrap_or_default();
        self.touch();
    }

    fn notify_load_status_changed(&self, _: WebView, status: LoadStatus) {
        let en_cours = matches!(status, LoadStatus::Started | LoadStatus::HeadParsed);
        self.state.loading.set(en_cours);
        if en_cours {
            if self.state.debut_chargement.get().is_none() {
                self.state
                    .debut_chargement
                    .set(Some(std::time::Instant::now()));
            }
        } else {
            self.state.debut_chargement.set(None);
        }
        self.touch();
    }

    fn notify_history_changed(&self, _: WebView, entries: Vec<Url>, current: usize) {
        self.state.can_back.set(current > 0);
        self.state.can_forward.set(current + 1 < entries.len());
        self.touch();
    }

    fn notify_crashed(&self, _: WebView, reason: String, backtrace: Option<String>) {
        log::error!(
            "le moteur a signalé une panique de la vue : {reason}
{}",
            backtrace.unwrap_or_default()
        );
        self.touch();
    }
}

pub struct Tab {
    pub webview: WebView,
    pub state: Rc<TabState>,
    /// Contenu éditable de la barre d'adresse : suit l'URL tant que le champ
    /// n'a pas le focus, sinon il garde la saisie en cours.
    pub edit: String,
}

pub struct AppState {
    pub window: Window,
    pub servo: Servo,
    pub rendering_context: Rc<WindowRenderingContext>,
    pub egui: RefCell<EguiGlow>,
    pub tabs: RefCell<Vec<Tab>>,
    pub active: RefCell<usize>,
    pub chrome_height: RefCell<f32>,
    pub modifiers: RefCell<ModifiersState>,
    pub last_cursor: RefCell<Option<(f64, f64)>>,
    pub quit: Cell<bool>,
    /// Requêtes interceptées par le bloqueur, affichées dans la barre d'onglets.
    pub blocked: Rc<Cell<u64>>,
    /// Vrai quand un raccourci demande le focus sur la barre d'adresse.
    pub focus_address: Cell<bool>,
    pub menu_open: Cell<bool>,
    title_shown: RefCell<String>,
    waker: Waker,
    /// Le contexte OpenGL de la surface, gardé pour les diagnostics.
    gl: Arc<glow::Context>,
    /// `--temoin` : aplat magenta avant présentation.
    temoin: bool,
    /// Vrai pendant l'exécution du gestionnaire de peinture.
    peinture: Cell<bool>,
    /// Une image est due : la boucle la dessinera elle-même.
    besoin: Cell<bool>,
    /// Une image neuve attend d'être dessinée (annoncée par le moteur).
    image_due: Rc<Cell<bool>>,
    /// Date de la dernière image, pour respecter l’intervalle minimal.
    derniere_image: Cell<Option<std::time::Instant>>,
    /// L'interface a changé : il faut la remettre en page avant de la dessiner.
    ui_change: Cell<bool>,
    /// Horloge d'images partagée avec le moteur.
    cadence: Rc<Cadence>,
    /// Compteurs de diagnostic (appels par seconde de chaque chemin).
    compteurs: [Cell<u64>; 4],
    dernier_compte: Cell<std::time::Instant>,
    /// Dernière activité (entrée, navigation, redimensionnement).
    derniere_activite: Cell<std::time::Instant>,
}

impl AppState {
    /// Demande une image. On ne compte pas sur `WM_PAINT` : sous Windows le
    /// message de redessin demandé par winit reste au fond de la file, car le
    /// moteur réveille la boucle sans interruption. La boucle d'événements
    /// appelle donc `peindre` elle-même dès qu'une image est due.
    /// Note une activité qui mérite la pleine cadence (entrée, navigation).
    pub fn activite(&self) {
        self.derniere_activite.set(std::time::Instant::now());
    }

    /// Note qu'une entrée utilisateur vient d'arriver (mesure du délai).
    pub fn entree_recue(&self) {
        self.derniere_activite.set(std::time::Instant::now());
        // Une entrée passe devant le plafond : l'image qui la reflète ne doit
        // pas attendre le prochain créneau.
        self.derniere_image.set(None);
    }

    /// Délai à respecter avant de dessiner, si la dernière image est trop
    /// récente.
    pub fn attente_image(&self) -> Option<std::time::Duration> {
        let en_cours = self.tabs.borrow().iter().any(|tab| tab.state.loading.get());
        let actif = en_cours || self.derniere_activite.get().elapsed() < DUREE_ACTIVITE;
        let intervalle = if actif {
            INTERVALLE_IMAGE
        } else {
            INTERVALLE_REPOS
        };
        self.cadence.regler(intervalle);
        self.derniere_image
            .get()
            .and_then(|date| intervalle.checked_sub(date.elapsed()))
    }

    /// Compte un appel de la boucle et publie la cadence toutes les cinq
    /// secondes : fenêtre, réveil, attente, peinture.
    pub fn compter(&self, quoi: usize) {
        self.compteurs[quoi].set(self.compteurs[quoi].get() + 1);
        let ecoule = self.dernier_compte.get().elapsed();
        if ecoule.as_secs() >= 5 {
            self.dernier_compte.set(std::time::Instant::now());
            let n: Vec<u64> = self.compteurs.iter().map(|c| c.get()).collect();
            for c in &self.compteurs {
                c.set(0);
            }
            log::info!(
                "par seconde : evenements {:.0}, reveils {:.0}, attentes {:.0}, images {:.0}",
                n[0] as f64 / ecoule.as_secs_f64(),
                n[1] as f64 / ecoule.as_secs_f64(),
                n[2] as f64 / ecoule.as_secs_f64(),
                n[3] as f64 / ecoule.as_secs_f64()
            );
        }
    }

    pub fn demander_redessin(&self) {
        self.ui_change.set(true);
        self.besoin.set(true);
        // Pas de `request_redraw` : la peinture est faite par la boucle. Sous
        // Windows cet appel génère un `WM_PAINT` par demande, et la boucle se
        // réveillait des dizaines de milliers de fois par seconde.
    }

    /// Dessine une image : la page, puis l'interface par-dessus, puis
    /// présentation à l'écran.
    pub fn peindre(self: &Rc<Self>) {
        if self.peinture.get() {
            return;
        }
        self.peinture.set(true);
        self.besoin.set(false);
        self.image_due.set(false);
        self.derniere_image.set(Some(std::time::Instant::now()));
        self.compter(3);
        {
            let tabs = self.tabs.borrow();
            let active = *self.active.borrow();
            if let Some(tab) = tabs.get(active) {
                tab.webview.paint();
            }
        }
        {
            let mut egui = self.egui.borrow_mut();
            // La mise en page d'egui coûte cher : on ne la refait que lorsque
            // l'interface a changé, sinon on redessine les formes déjà prêtes.
            if self.ui_change.get() {
                egui.run(&self.window, |ui| {
                    let chrome = ui::chrome(self, ui);
                    *self.chrome_height.borrow_mut() = chrome;
                });
                self.ui_change.set(false);
            }
            egui.paint(&self.window);
        }
        if self.temoin {
            // Diagnostic : un aplat couvre tout ; s'il n'apparaît pas à
            // l'écran, le chemin OpenGL -> fenêtre est en cause, pas le
            // moteur ni l'interface.
            unsafe {
                self.gl.clear_color(1.0, 0.0, 0.5, 1.0);
                self.gl.clear(glow::COLOR_BUFFER_BIT);
            }
            let erreur = unsafe { self.gl.get_error() };
            log::info!("temoin, erreur gl 0x{erreur:04x}");
        }
        self.rendering_context.present();
        // Le redimensionnement se fait pour la trame suivante : la taille du
        // chrome n'est connue qu'après la mise en page d'egui.
        let size = self.content_size();
        {
            let tabs = self.tabs.borrow();
            let active = *self.active.borrow();
            if let Some(tab) = tabs.get(active) {
                tab.webview.resize(size);
            }
        }
        self.update_window_title();
        self.peinture.set(false);
    }

    pub fn content_size(&self) -> PhysicalSize<u32> {
        let size = self.window.inner_size();
        let chrome = *self.chrome_height.borrow();
        let height = (size.height as f32 - chrome).max(1.0) as u32;
        PhysicalSize::new(size.width, height)
    }

    pub fn new_tab(self: &Rc<Self>, location: &str) {
        let url = parse_location(location);
        let state = TabState::new(url.to_string());
        let webview = WebViewBuilder::new(&self.servo, self.rendering_context.clone())
            .url(url.clone())
            .hidpi_scale_factor(Scale::new(self.window.scale_factor() as f32))
            .delegate(Rc::new(TabDelegate {
                state: state.clone(),
                waker: self.waker.clone(),
                image_due: self.image_due.clone(),
            }))
            .build();
        webview.resize(self.content_size());
        webview.set_focused(true);
        self.tabs.borrow_mut().push(Tab {
            webview,
            state,
            edit: url.to_string(),
        });
        let last = self.tabs.borrow().len() - 1;
        *self.active.borrow_mut() = last;
        self.sync_focus();
        self.activite();
        self.demander_redessin();
    }

    pub fn close_tab(self: &Rc<Self>, index: usize) {
        {
            let mut tabs = self.tabs.borrow_mut();
            if index >= tabs.len() {
                return;
            }
            tabs.remove(index);
        }
        let count = self.tabs.borrow().len();
        if count == 0 {
            self.new_tab(HOME_URL);
            return;
        }
        let active = *self.active.borrow();
        *self.active.borrow_mut() = active.min(count - 1);
        self.sync_focus();
        self.demander_redessin();
    }

    pub fn sync_focus(&self) {
        let active = *self.active.borrow();
        for (i, tab) in self.tabs.borrow().iter().enumerate() {
            tab.webview.set_focused(i == active);
        }
    }

    pub fn apply_actions(self: &Rc<Self>, actions: Vec<UiAction>) {
        for action in actions {
            match action {
                UiAction::NewTab => self.new_tab(HOME_URL),
                UiAction::CloseTab(i) => self.close_tab(i),
                UiAction::SelectTab(i) => {
                    let count = self.tabs.borrow().len();
                    if i < count {
                        *self.active.borrow_mut() = i;
                        self.sync_focus();
                        self.demander_redessin();
                    }
                }
                UiAction::Navigate(location) => {
                    self.activite();
                    let url = parse_location(&location);
                    let active = *self.active.borrow();
                    let mut tabs = self.tabs.borrow_mut();
                    if let Some(tab) = tabs.get_mut(active) {
                        tab.webview.load(url.clone());
                        tab.edit = url.to_string();
                    }
                }
                UiAction::Back => {
                    self.activite();
                    self.with_active_tab(|tab| {
                        if tab.webview.can_go_back() {
                            tab.webview.go_back(1);
                        }
                    });
                }
                UiAction::Forward => {
                    self.activite();
                    self.with_active_tab(|tab| {
                        if tab.webview.can_go_forward() {
                            tab.webview.go_forward(1);
                        }
                    });
                }
                UiAction::Reload => {
                    self.activite();
                    self.with_active_tab(|tab| tab.webview.reload());
                }
                UiAction::Zoom(delta) => {
                    self.with_active_tab(|tab| {
                        let zoom = (tab.webview.page_zoom() + delta).clamp(0.5, 3.0);
                        tab.webview.set_page_zoom(zoom);
                    });
                }
                UiAction::ZoomReset => {
                    self.with_active_tab(|tab| tab.webview.set_page_zoom(1.0));
                }
                UiAction::Quit => self.quit.set(true),
            }
        }
        self.demander_redessin();
    }

    fn with_active_tab(&self, apply: impl FnOnce(&Tab)) {
        let active = *self.active.borrow();
        if let Some(tab) = self.tabs.borrow().get(active) {
            apply(tab);
        }
    }

    fn update_window_title(&self) {
        let active = *self.active.borrow();
        let title = {
            let tabs = self.tabs.borrow();
            let Some(tab) = tabs.get(active) else {
                return;
            };
            let raw = tab.state.title.borrow().clone();
            if raw.trim().is_empty() {
                "servo-nav".to_string()
            } else {
                format!("{raw} — servo-nav")
            }
        };
        if *self.title_shown.borrow() != title {
            self.window.set_title(&title);
            *self.title_shown.borrow_mut() = title;
        }
    }
}

pub enum App {
    Initial {
        waker: Waker,
        start_url: Option<String>,
        temoin: bool,
    },
    Running(Rc<AppState>),
}

pub fn run(options: crate::Options) -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = EventLoop::with_user_event().build()?;
    let mut app = App::Initial {
        waker: Waker(event_loop.create_proxy()),
        start_url: options.start_url,
        temoin: options.temoin,
    };
    Ok(event_loop.run_app(&mut app)?)
}

impl ApplicationHandler<WakerEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Self::Initial {
            waker,
            start_url,
            temoin,
        } = self
        {
            let display_handle = event_loop.display_handle().expect("display handle");
            let window = event_loop
                // Sans décoration : la rangée d'onglets porte le titre et les
                // boutons réduire / agrandir / fermer, dessinés par l'interface.
                .create_window(
                    Window::default_attributes()
                        .with_title("servo-nav")
                        .with_decorations(false)
                        .with_resizable(true),
                )
                .expect("window");
            let window_handle = window.window_handle().expect("window handle");

            let cadence = Rc::new(Cadence::new());
            let rendering_context = Rc::new(
                WindowRenderingContext::new_with_refresh_driver(
                    display_handle,
                    window_handle,
                    window.inner_size(),
                    cadence.clone(),
                )
                .expect("rendering context"),
            );
            let _ = rendering_context.make_current();

            // Sans dossier de configuration, Servo range son stockage dans un
            // dossier temporaire et n'arrive pas à ouvrir sa base : le stockage
            // local des sites est alors perdu. On lui donne un vrai dossier.
            let config_dir = crate::state_dir();
            if let Err(error) = std::fs::create_dir_all(&config_dir) {
                log::warn!("impossible de créer {} : {error}", config_dir.display());
            }
            let servo = ServoBuilder::default()
                .event_loop_waker(Box::new(waker.clone()))
                .opts(servo::Opts {
                    config_dir: Some(config_dir),
                    ..Default::default()
                })
                .build();
            servo.setup_logging();
            let blocklist = AdBlockList::load();
            log::info!("liste de blocage chargée : {} domaines", blocklist.len());
            let blocked = Rc::new(Cell::new(0));
            servo.set_delegate(Rc::new(AdBlockDelegate {
                list: blocklist,
                counter: blocked.clone(),
            }));

            let gl = rendering_context.glow_gl_api();
            let egui = EguiGlow::new(
                event_loop,
                rendering_context.glow_gl_api(),
                None,
                None,
                false,
            );
            install_fonts(&egui.egui_ctx);

            let state = Rc::new(AppState {
                window,
                servo,
                rendering_context,
                egui: RefCell::new(egui),
                tabs: RefCell::new(Vec::new()),
                active: RefCell::new(0),
                chrome_height: RefCell::new(ui::CHROME_HEIGHT),
                modifiers: RefCell::new(ModifiersState::default()),
                last_cursor: RefCell::new(None),
                quit: Cell::new(false),
                blocked,
                focus_address: Cell::new(false),
                menu_open: Cell::new(false),
                title_shown: RefCell::new(String::new()),
                waker: waker.clone(),
                gl,
                temoin: *temoin,
                peinture: Cell::new(false),
                besoin: Cell::new(false),
                image_due: Rc::new(Cell::new(false)),
                derniere_image: Cell::new(None),
                ui_change: Cell::new(true),
                cadence,
                compteurs: [Cell::new(0), Cell::new(0), Cell::new(0), Cell::new(0)],
                dernier_compte: Cell::new(std::time::Instant::now()),
                derniere_activite: Cell::new(std::time::Instant::now()),
            });
            // `--url` décide de la page de départ ; à défaut, l'accueil.
            let start = start_url.clone().unwrap_or_else(|| HOME_URL.to_string());
            state.new_tab(&start);
            *self = Self::Running(state);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Self::Running(state) = self {
            state.compter(2);
            if state.image_due.get() || state.besoin.get() {
                match state.attente_image() {
                    // Trop tôt : on redonne la main jusqu'à l'échéance.
                    Some(delai) => event_loop.set_control_flow(ControlFlow::WaitUntil(
                        std::time::Instant::now() + delai,
                    )),
                    None => {
                        event_loop.set_control_flow(ControlFlow::Wait);
                        state.peindre();
                        if state.quit.get() {
                            event_loop.exit();
                        }
                    }
                }
            } else {
                event_loop.set_control_flow(ControlFlow::Wait);
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, _event: WakerEvent) {
        if let Self::Running(state) = self {
            state.compter(1);
            state.servo.spin_event_loop();
            // `about_to_wait` n'est pas appelé tant que des réveils du moteur
            // sont en attente : on dessine donc aussi ici, avec le même plafond.
            if state.image_due.get() || state.besoin.get() {
                match state.attente_image() {
                    Some(delai) => event_loop.set_control_flow(ControlFlow::WaitUntil(
                        std::time::Instant::now() + delai,
                    )),
                    None => state.peindre(),
                }
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: winit::window::WindowId,
        event: WindowEvent,
    ) {
        let Self::Running(state) = self else {
            return;
        };
        state.compter(0);
        let response = state
            .egui
            .borrow_mut()
            .on_window_event(&state.window, &event);
        // egui signale qu'un événement demande un rafraîchissement (survol,
        // frappe au clavier, clic). Sans cela, aucune image n'était demandée
        // et le chrome ne réagissait qu'au prochain événement de Servo.
        if response.repaint {
            state.demander_redessin();
        }
        if matches!(
            event,
            WindowEvent::MouseInput { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::KeyboardInput { .. }
        ) {
            state.entree_recue();
        }
        // Fenêtre sans décoration : les bords restent redimensionnables, et le
        // curseur l'annonce. Un appui près d'un bord lance le redimensionnement
        // au lieu d'aller au moteur.
        match &event {
            WindowEvent::CursorMoved { position, .. } => {
                state
                    .window
                    .set_cursor(match resize_direction(&state.window, *position) {
                        Some(direction) => CursorIcon::from(direction),
                        None => CursorIcon::Default,
                    });
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: WinitMouseButton::Left,
                ..
            } => {
                if let Some((x, y)) = *state.last_cursor.borrow() {
                    let position = PhysicalPosition::new(x, y);
                    if let Some(direction) = resize_direction(&state.window, position) {
                        let _ = state.window.drag_resize_window(direction);
                        return;
                    }
                }
            }
            _ => (),
        }

        state.servo.spin_event_loop();

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => {
                match state.attente_image() {
                    Some(delai) => event_loop.set_control_flow(ControlFlow::WaitUntil(
                        std::time::Instant::now() + delai,
                    )),
                    None => {
                        state.peindre();
                        if state.quit.get() {
                            event_loop.exit();
                        }
                    }
                }
            }
            WindowEvent::Resized(_) => {
                let size = state.content_size();
                {
                    let tabs = state.tabs.borrow();
                    let active = *state.active.borrow();
                    if let Some(tab) = tabs.get(active) {
                        tab.webview.resize(size);
                    }
                }
                state.demander_redessin();
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                *state.modifiers.borrow_mut() = modifiers.state();
            }
            WindowEvent::MouseWheel { delta, .. } if !response.consumed => {
                let Some((cursor_x, cursor_y)) = *state.last_cursor.borrow() else {
                    return;
                };
                let (delta_x, delta_y, mode) = match delta {
                    MouseScrollDelta::LineDelta(dx, dy) => {
                        ((dx * 76.0) as f64, (dy * 76.0) as f64, WheelMode::DeltaLine)
                    }
                    MouseScrollDelta::PixelDelta(d) => (d.x, d.y, WheelMode::DeltaPixel),
                };
                let chrome = *state.chrome_height.borrow();
                let point = DevicePoint::new(cursor_x as f32, (cursor_y - chrome as f64) as f32);
                let active = *state.active.borrow();
                if let Some(tab) = state.tabs.borrow().get(active) {
                    tab.webview
                        .notify_input_event(InputEvent::Wheel(WheelEvent::new(
                            WheelDelta {
                                x: delta_x,
                                y: delta_y,
                                z: 0.0,
                                mode,
                            },
                            point.into(),
                            to_servo_modifiers(&state.modifiers.borrow()),
                        )));
                }
            }
            WindowEvent::CursorMoved { position, .. } if !response.consumed => {
                *state.last_cursor.borrow_mut() = Some((position.x, position.y));
                let chrome = *state.chrome_height.borrow();
                if position.y < chrome as f64 {
                    return;
                }
                let point =
                    DevicePoint::new(position.x as f32, (position.y - chrome as f64) as f32);
                let active = *state.active.borrow();
                if let Some(tab) = state.tabs.borrow().get(active) {
                    tab.webview
                        .notify_input_event(InputEvent::MouseMove(MouseMoveEvent::new(
                            point.into(),
                        )));
                }
            }
            WindowEvent::MouseInput {
                state: button_state,
                button,
                ..
            } if !response.consumed => {
                let Some((cursor_x, cursor_y)) = *state.last_cursor.borrow() else {
                    return;
                };
                let chrome = *state.chrome_height.borrow();
                if cursor_y < chrome as f64 {
                    return;
                }
                let point = DevicePoint::new(cursor_x as f32, (cursor_y - chrome as f64) as f32);
                let button = match button {
                    WinitMouseButton::Left => MouseButton::Primary,
                    WinitMouseButton::Right => MouseButton::Secondary,
                    WinitMouseButton::Middle => MouseButton::Auxiliary,
                    WinitMouseButton::Other(code) => MouseButton::Other(code),
                    _ => return,
                };
                let action = match button_state {
                    ElementState::Pressed => MouseButtonAction::Down,
                    ElementState::Released => MouseButtonAction::Up,
                };
                let active = *state.active.borrow();
                if let Some(tab) = state.tabs.borrow().get(active) {
                    tab.webview
                        .notify_input_event(InputEvent::MouseButton(MouseButtonEvent::new(
                            action,
                            button,
                            point.into(),
                        )));
                }
            }
            WindowEvent::KeyboardInput { event, .. }
                if !response.consumed
                    && !state.egui.borrow().egui_ctx.egui_wants_keyboard_input() =>
            {
                let Some((key, code)) = to_servo_key(&event.logical_key, &event.physical_key)
                else {
                    return;
                };
                let key_state = match event.state {
                    ElementState::Pressed => KeyState::Down,
                    ElementState::Released => KeyState::Up,
                };
                let location = match event.location {
                    KeyLocation::Standard => Location::Standard,
                    KeyLocation::Left => Location::Left,
                    KeyLocation::Right => Location::Right,
                    KeyLocation::Numpad => Location::Numpad,
                };
                let active = *state.active.borrow();
                if let Some(tab) = state.tabs.borrow().get(active) {
                    tab.webview.notify_input_event(InputEvent::Keyboard(
                        KeyboardEvent::new_without_event(
                            key_state,
                            key,
                            code,
                            location,
                            to_servo_modifiers(&state.modifiers.borrow()),
                            event.repeat,
                            false,
                        ),
                    ));
                }
            }
            _ => (),
        }
    }
}

fn to_servo_modifiers(modifiers: &ModifiersState) -> Modifiers {
    let mut result = Modifiers::default();
    if modifiers.shift_key() {
        result |= Modifiers::SHIFT;
    }
    if modifiers.control_key() {
        result |= Modifiers::CONTROL;
    }
    if modifiers.alt_key() {
        result |= Modifiers::ALT;
    }
    if modifiers.super_key() {
        result |= Modifiers::META;
    }
    result
}

fn to_servo_key(key: &WinitKey, physical: &PhysicalKey) -> Option<(Key, Code)> {
    let code = match physical {
        PhysicalKey::Code(code) => match code {
            KeyCode::Enter => Code::Enter,
            KeyCode::Backspace => Code::Backspace,
            KeyCode::Tab => Code::Tab,
            KeyCode::Escape => Code::Escape,
            KeyCode::Space => Code::Space,
            KeyCode::Delete => Code::Delete,
            KeyCode::Home => Code::Home,
            KeyCode::End => Code::End,
            KeyCode::PageUp => Code::PageUp,
            KeyCode::PageDown => Code::PageDown,
            KeyCode::ArrowLeft => Code::ArrowLeft,
            KeyCode::ArrowRight => Code::ArrowRight,
            KeyCode::ArrowUp => Code::ArrowUp,
            KeyCode::ArrowDown => Code::ArrowDown,
            _ => Code::Unidentified,
        },
        PhysicalKey::Unidentified(_) => Code::Unidentified,
    };
    let key = match key {
        WinitKey::Named(named) => match named {
            WinitNamedKey::Enter => Key::Named(NamedKey::Enter),
            WinitNamedKey::Backspace => Key::Named(NamedKey::Backspace),
            WinitNamedKey::Tab => Key::Named(NamedKey::Tab),
            WinitNamedKey::Escape => Key::Named(NamedKey::Escape),
            WinitNamedKey::Delete => Key::Named(NamedKey::Delete),
            WinitNamedKey::Home => Key::Named(NamedKey::Home),
            WinitNamedKey::End => Key::Named(NamedKey::End),
            WinitNamedKey::PageUp => Key::Named(NamedKey::PageUp),
            WinitNamedKey::PageDown => Key::Named(NamedKey::PageDown),
            WinitNamedKey::ArrowLeft => Key::Named(NamedKey::ArrowLeft),
            WinitNamedKey::ArrowRight => Key::Named(NamedKey::ArrowRight),
            WinitNamedKey::ArrowUp => Key::Named(NamedKey::ArrowUp),
            WinitNamedKey::ArrowDown => Key::Named(NamedKey::ArrowDown),
            _ => return None,
        },
        WinitKey::Character(c) => Key::Character(c.to_string()),
        _ => return None,
    };
    Some((key, code))
}

/// Bord de fenêtre sous le curseur, pour une fenêtre sans décoration.
fn resize_direction(window: &Window, position: PhysicalPosition<f64>) -> Option<ResizeDirection> {
    const BORDER: f64 = 6.0;
    if window.is_maximized() {
        return None;
    }
    let size = window.inner_size();
    let (width, height) = (size.width as f64, size.height as f64);
    if width == 0.0 || height == 0.0 {
        return None;
    }
    let left = position.x <= BORDER;
    let right = position.x >= width - BORDER;
    let top = position.y <= BORDER;
    let bottom = position.y >= height - BORDER;
    match (left, right, top, bottom) {
        (true, _, true, _) => Some(ResizeDirection::NorthWest),
        (_, true, true, _) => Some(ResizeDirection::NorthEast),
        (true, _, _, true) => Some(ResizeDirection::SouthWest),
        (_, true, _, true) => Some(ResizeDirection::SouthEast),
        (true, _, _, _) => Some(ResizeDirection::West),
        (_, true, _, _) => Some(ResizeDirection::East),
        (_, _, true, _) => Some(ResizeDirection::North),
        (_, _, _, true) => Some(ResizeDirection::South),
        _ => None,
    }
}
