use std::cell::{Cell, RefCell};
use std::rc::Rc;

use egui_glow::EguiGlow;
use euclid::Scale;
use servo::{
    Code, DevicePoint, EventLoopWaker, InputEvent, Key, KeyState, KeyboardEvent, Location,
    Modifiers, MouseButton, MouseButtonAction, MouseButtonEvent, MouseMoveEvent, NamedKey,
    RenderingContext, Servo, ServoBuilder, WebView, WebViewBuilder, WebViewDelegate, WheelDelta,
    WheelEvent, WheelMode, WindowRenderingContext,
};
use url::Url;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton as WinitMouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::{
    Key as WinitKey, KeyCode, KeyLocation, ModifiersState, NamedKey as WinitNamedKey, PhysicalKey,
};
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::Window;

use crate::adblock::{AdBlockDelegate, AdBlockList};
use crate::ui::{self, UiAction};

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
            tracing::warn!(?error, "failed to wake event loop");
        }
    }
}

pub struct Tab {
    pub webview: WebView,
    pub address: String,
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
}

impl AppState {
    pub fn content_size(&self) -> PhysicalSize<u32> {
        let size = self.window.inner_size();
        let chrome = *self.chrome_height.borrow();
        let height = (size.height as f32 - chrome).max(1.0) as u32;
        PhysicalSize::new(size.width, height)
    }

    pub fn new_tab(self: &Rc<Self>, location: &str) {
        let url = parse_location(location);
        let webview = WebViewBuilder::new(&self.servo, self.rendering_context.clone())
            .url(url.clone())
            .hidpi_scale_factor(Scale::new(self.window.scale_factor() as f32))
            .delegate(self.clone())
            .build();
        webview.resize(self.content_size());
        webview.set_focused(true);
        self.tabs.borrow_mut().push(Tab {
            webview,
            address: url.to_string(),
        });
        let last = self.tabs.borrow().len() - 1;
        *self.active.borrow_mut() = last;
        self.window.request_redraw();
    }

    pub fn close_tab(self: &Rc<Self>, index: usize) {
        self.tabs.borrow_mut().remove(index);
        let count = self.tabs.borrow().len();
        if count == 0 {
            self.new_tab(HOME_URL);
            return;
        }
        let active = *self.active.borrow();
        *self.active.borrow_mut() = active.min(count - 1);
        self.sync_focus();
        self.window.request_redraw();
    }

    fn sync_focus(&self) {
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
                    *self.active.borrow_mut() = i;
                    self.sync_focus();
                    self.window.request_redraw();
                }
                UiAction::Navigate(location) => {
                    let url = parse_location(&location);
                    let active = *self.active.borrow();
                    if let Some(tab) = self.tabs.borrow().get(active) {
                        tab.webview.load(url);
                    }
                    if let Some(tab) = self.tabs.borrow_mut().get_mut(active) {
                        tab.address = location;
                    }
                    self.window.request_redraw();
                }
                UiAction::Back => {
                    let active = *self.active.borrow();
                    if let Some(tab) = self.tabs.borrow().get(active) {
                        if tab.webview.can_go_back() {
                            tab.webview.go_back(1);
                        }
                    }
                }
                UiAction::Forward => {
                    let active = *self.active.borrow();
                    if let Some(tab) = self.tabs.borrow().get(active) {
                        if tab.webview.can_go_forward() {
                            tab.webview.go_forward(1);
                        }
                    }
                }
                UiAction::Reload => {
                    let active = *self.active.borrow();
                    if let Some(tab) = self.tabs.borrow().get(active) {
                        tab.webview.reload();
                    }
                }
                UiAction::Zoom(delta) => {
                    let active = *self.active.borrow();
                    if let Some(tab) = self.tabs.borrow().get(active) {
                        let zoom = (tab.webview.page_zoom() + delta).clamp(0.5, 3.0);
                        tab.webview.set_page_zoom(zoom);
                    }
                }
                UiAction::ZoomReset => {
                    let active = *self.active.borrow();
                    if let Some(tab) = self.tabs.borrow().get(active) {
                        tab.webview.set_page_zoom(1.0);
                    }
                }
                UiAction::Quit => self.quit.set(true),
            }
        }
    }
}

impl WebViewDelegate for AppState {
    fn notify_new_frame_ready(&self, _: WebView) {
        self.window.request_redraw();
    }
}

pub enum App {
    Initial(Waker),
    Running(Rc<AppState>),
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = EventLoop::with_user_event().build()?;
    let mut app = App::Initial(Waker(event_loop.create_proxy()));
    Ok(event_loop.run_app(&mut app)?)
}

impl ApplicationHandler<WakerEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Self::Initial(waker) = self {
            let display_handle = event_loop.display_handle().expect("display handle");
            let window = event_loop
                .create_window(Window::default_attributes().with_title("servo-nav"))
                .expect("window");
            let window_handle = window.window_handle().expect("window handle");

            let rendering_context = Rc::new(
                WindowRenderingContext::new(display_handle, window_handle, window.inner_size())
                    .expect("rendering context"),
            );
            let _ = rendering_context.make_current();

            let servo = ServoBuilder::default()
                .event_loop_waker(Box::new(waker.clone()))
                .build();
            servo.setup_logging();
            let blocklist = AdBlockList::load();
            tracing::info!(count = blocklist.len(), "adblock list loaded");
            servo.set_delegate(Rc::new(AdBlockDelegate { list: blocklist }));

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
                chrome_height: RefCell::new(64.0),
                modifiers: RefCell::new(ModifiersState::default()),
                last_cursor: RefCell::new(None),
                quit: Cell::new(false),
            });
            state.new_tab(HOME_URL);
            *self = Self::Running(state);
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, _event: WakerEvent) {
        if let Self::Running(state) = self {
            state.servo.spin_event_loop();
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
        let response = state
            .egui
            .borrow_mut()
            .on_window_event(&state.window, &event);
        state.servo.spin_event_loop();

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => {
                {
                    let tabs = state.tabs.borrow();
                    let active = *state.active.borrow();
                    if let Some(tab) = tabs.get(active) {
                        tab.webview.paint();
                    }
                }
                {
                    let mut egui = state.egui.borrow_mut();
                    egui.run(&state.window, |ui| {
                        let chrome = ui::chrome(state, ui);
                        *state.chrome_height.borrow_mut() = chrome;
                    });
                    egui.paint(&state.window);
                }
                state.rendering_context.present();
                let active = *state.active.borrow();
                if let Some(tab) = state.tabs.borrow().get(active) {
                    tab.webview.resize(state.content_size());
                    let title = tab
                        .webview
                        .page_title()
                        .unwrap_or_else(|| "servo-nav".to_string());
                    state.window.set_title(&format!("{title} — servo-nav"));
                }
                if state.quit.get() {
                    event_loop.exit();
                }
            }
            WindowEvent::Resized(_) => {
                let active = *state.active.borrow();
                if let Some(tab) = state.tabs.borrow().get(active) {
                    tab.webview.resize(state.content_size());
                }
                state.window.request_redraw();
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
