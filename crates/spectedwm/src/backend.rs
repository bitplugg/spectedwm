//! Wayland-бэкенд на базе Smithay: xdg_shell, shm, seat, буферы, рендеринг,
//! обработка ввода (клавиатура/мышь с hit-testing по геометрии окон)
//! и интеграция с ядром (spectedwm-core).

use std::{
    collections::HashMap,
    os::unix::io::OwnedFd,
    sync::{Arc, Mutex},
};

use spectedwm_core::window::{Rect, WindowId};
use spectedwm_core::workspace::WmState;

use smithay::{
    backend::{
        input::{AbsolutePositionEvent, ButtonState, InputEvent, KeyboardKeyEvent, PointerButtonEvent},
        renderer::{
            element::{
                surface::{render_elements_from_surface_tree, WaylandSurfaceRenderElement},
                Kind,
            },
            gles::GlesRenderer,
            utils::{draw_render_elements, on_commit_buffer_handler},
            Color32F, Frame, Renderer,
        },
        winit::{self, WinitEvent},
    },
    delegate_compositor,
    delegate_data_device,
    delegate_seat,
    delegate_shm,
    delegate_xdg_shell,
    input::{
        keyboard::{FilterResult, KeyboardHandle},
        Seat, SeatHandler, SeatState,
    },
    utils::{Rectangle, Serial, Transform},
    wayland::{
        buffer::BufferHandler,
        compositor::{
            with_states, with_surface_tree_downward, CompositorClientState, CompositorHandler,
            CompositorState, SurfaceAttributes, TraversalAction,
        },
        selection::{
            data_device::{ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler},
            SelectionHandler,
        },
        shell::xdg::{
            PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
            XdgToplevelSurfaceData,
        },
        shm::{ShmHandler, ShmState},
    },
};
use wayland_protocols::xdg::shell::server::xdg_toplevel;
use wayland_server::{
    backend::{ClientId, ClientData, DisconnectReason},
    protocol::{wl_buffer, wl_output, wl_seat, wl_surface::WlSurface},
    Client, Display, ListeningSocket, Resource,
};

struct App {
    compositor_state: CompositorState,
    xdg_shell_state: XdgShellState,
    shm_state: ShmState,
    seat_state: SeatState<Self>,
    data_device_state: DataDeviceState,
    #[allow(dead_code)]
    seat: Seat<Self>,
    /// Состояние ядра (окна, workspace'ы) — общий с IPC/REPL/баром.
    wm: Arc<Mutex<WmState>>,
    /// Окна ядра -> их wl_surface (для фокуса по геометрии).
    windows: HashMap<WindowId, WlSurface>,
    /// Счётчик toplevel-ов для генерации app_id.
    toplevel_count: u64,
    /// Текущая позиция указателя (физические координаты окна).
    pointer_pos: (f64, f64),
    /// Интерактивное перетаскивание: (окно, последняя позиция указателя).
    drag: Option<(WindowId, (f64, f64))>,
    /// Интерактивный ресайз: (окно, рёбра, стартовая позиция, стартовый rect).
    resize: Option<(WindowId, xdg_toplevel::ResizeEdge, (f64, f64), Rect)>,
    /// Прямоугольник output (обновляется каждый кадр).
    output_rect: Rect,
    /// rect до maximize/fullscreen — для восстановления.
    pre_max_rect: HashMap<WindowId, Rect>,
}

/// Title toplevel-а (xdg_toplevel.set_title), если клиент его задал.
fn toplevel_title(surface: &WlSurface) -> Option<String> {
    with_states(surface, |states| {
        states.data_map
            .get::<XdgToplevelSurfaceData>()
            .and_then(|m| m.lock().ok().and_then(|a| a.title.clone()))
    })
}

/// App id toplevel-а (xdg_toplevel.set_app_id), если клиент его задал.
fn toplevel_app_id(surface: &WlSurface) -> Option<String> {
    with_states(surface, |states| {
        states.data_map
            .get::<XdgToplevelSurfaceData>()
            .and_then(|m| m.lock().ok().and_then(|a| a.app_id.clone()))
    })
}

impl App {
    /// Окно ядра, соответствующее поверхности (если зарегистрировано).
    fn window_id_of(&self, surface: &WlSurface) -> Option<WindowId> {
        let key = surface.id();
        self.windows.iter().find(|(_, s)| s.id() == key).map(|(id, _)| *id)
    }

    /// Регистрация нового toplevel-окна в ядре (tiling-модель).
    fn register_toplevel(&mut self, surface: &ToplevelSurface) {
        let n = self.toplevel_count;
        self.toplevel_count += 1;
        let app_id = toplevel_app_id(surface.wl_surface())
            .unwrap_or_else(|| format!("toplevel-{n}"));
        let key = surface.wl_surface();
        let window_id = match self.wm.lock() {
            Ok(mut wm) => {
                let id = wm.spawn(app_id);
                if let Some(title) = toplevel_title(key) {
                    wm.set_window_title(id, title);
                }
                id
            }
            Err(_) => return,
        };
        self.windows.insert(window_id, key.clone());
    }

    /// Удаление toplevel-окна из ядра при уничтожении поверхности.
    fn unregister_toplevel(&mut self, surface: &ToplevelSurface) {
        let key = surface.wl_surface().id();
        let found = self
            .windows
            .iter()
            .find(|(_, s)| s.id() == key)
            .map(|(id, _)| *id);
        if let Some(window_id) = found {
            self.windows.remove(&window_id);
            self.pre_max_rect.remove(&window_id);
            if let Ok(mut wm) = self.wm.lock() {
                wm.remove_window(window_id);
            }
        }
    }

    /// Maximize: floating-окно занимает весь output; до — запоминаем rect.
    /// Тайловые окна игнорируются — их раскладкой управляет сплит.
    fn set_maximized(&mut self, surface: &ToplevelSurface, on: bool) {
        let Some(id) = self.window_id_of(surface.wl_surface()) else {
            return;
        };
        if on {
            let floating = self.wm.lock().map(|wm| wm.is_floating(id)).unwrap_or(false);
            if !floating {
                return;
            }
            if let Ok(mut wm) = self.wm.lock() {
                if let Some(r) = wm.floating_rect(id) {
                    if r.w > 0 && r.h > 0 {
                        self.pre_max_rect.insert(id, r);
                    }
                    wm.set_floating_rect(id, self.output_rect);
                }
            }
            let area = self.output_rect;
            surface.with_pending_state(|st| {
                st.states.set(xdg_toplevel::State::Maximized);
                st.size = Some((area.w, area.h).into());
            });
            surface.send_configure();
        } else {
            let restore = self.pre_max_rect.remove(&id).unwrap_or_default();
            if let Ok(mut wm) = self.wm.lock() {
                wm.set_floating_rect(id, restore);
            }
            surface.with_pending_state(|st| {
                st.states.unset(xdg_toplevel::State::Maximized);
            });
            surface.send_configure();
        }
    }

    /// Fullscreen: окно (при необходимости — сначала floating) на весь output.
    fn set_fullscreen(&mut self, surface: &ToplevelSurface, on: bool) {
        let Some(id) = self.window_id_of(surface.wl_surface()) else {
            return;
        };
        if on {
            if let Ok(mut wm) = self.wm.lock() {
                if !wm.is_floating(id) {
                    wm.float_window(id);
                }
                if let Some(r) = wm.floating_rect(id) {
                    if r.w > 0 && r.h > 0 && r != self.output_rect {
                        self.pre_max_rect.insert(id, r);
                    }
                }
                wm.set_floating_rect(id, self.output_rect);
            }
            let area = self.output_rect;
            surface.with_pending_state(|st| {
                st.states.set(xdg_toplevel::State::Fullscreen);
                st.size = Some((area.w, area.h).into());
            });
            surface.send_configure();
        } else {
            let restore = self.pre_max_rect.remove(&id).unwrap_or_default();
            if let Ok(mut wm) = self.wm.lock() {
                wm.set_floating_rect(id, restore);
            }
            surface.with_pending_state(|st| {
                st.states.unset(xdg_toplevel::State::Fullscreen);
            });
            surface.send_configure();
        }
    }

    /// Обновить метаданные (title/app_id) ядра из поверхности.
    fn sync_window_meta(&mut self, surface: &ToplevelSurface) {
        let Some(window_id) = self.window_id_of(surface.wl_surface()) else {
            return;
        };
        let title = toplevel_title(surface.wl_surface());
        let app_id = toplevel_app_id(surface.wl_surface());
        if let Ok(mut wm) = self.wm.lock() {
            if let Some(t) = title {
                wm.set_window_title(window_id, t);
            }
            if let Some(a) = app_id {
                wm.set_window_app_id(window_id, a);
            }
        }
    }
}

/// Окно под указателем: hit-testing по раскладке текущего workspace'а.
fn window_at(state: &mut App, pos: (f64, f64), area: (i32, i32)) -> Option<WindowId> {
    let rect = Rect::new(0, 0, area.0, area.1);
    let mut wm = state.wm.lock().ok()?;
    let layout = wm.compute_current_layout(rect);
    layout
        .iter()
        .find(|(_, r)| r.contains(pos.0 as i32, pos.1 as i32))
        .map(|(id, _)| *id)
}

/// Фокус окна под указателем (или первого toplevel, если пусто).
fn focus_at(state: &mut App, keyboard: &KeyboardHandle<App>, pos: (f64, f64), area: (i32, i32)) {
    let hit = window_at(state, pos, area);
    let surface = match hit {
        Some(id) => state.windows.get(&id).cloned(),
        // Нет попадания — фокусируем первое toplevel-окно (курсор над фоном).
        None => state
            .xdg_shell_state
            .toplevel_surfaces()
            .iter()
            .next()
            .map(|s| s.wl_surface().clone()),
    };
    if let Some(surface) = surface {
        keyboard.set_focus(state, Some(surface), 0.into());
    }
}

/// Применить интерактивный ресайз плавающего окна к текущей позиции указателя.
fn apply_resize(state: &mut App) {
    let Some((id, edges, start, start_rect)) = state.resize else {
        return;
    };
    let (px, py) = state.pointer_pos;
    let dx = (px - start.0) as i32;
    let dy = (py - start.1) as i32;
    let mut r = start_rect;
    match edges {
        xdg_toplevel::ResizeEdge::Left => {
            r.x += dx;
            r.w -= dx;
        }
        xdg_toplevel::ResizeEdge::Right => {
            r.w += dx;
        }
        xdg_toplevel::ResizeEdge::Top => {
            r.y += dy;
            r.h -= dy;
        }
        xdg_toplevel::ResizeEdge::Bottom => {
            r.h += dy;
        }
        xdg_toplevel::ResizeEdge::TopLeft => {
            r.x += dx;
            r.w -= dx;
            r.y += dy;
            r.h -= dy;
        }
        xdg_toplevel::ResizeEdge::TopRight => {
            r.w += dx;
            r.y += dy;
            r.h -= dy;
        }
        xdg_toplevel::ResizeEdge::BottomLeft => {
            r.x += dx;
            r.w -= dx;
            r.h += dy;
        }
        xdg_toplevel::ResizeEdge::BottomRight => {
            r.w += dx;
            r.h += dy;
        }
        _ => {}
    }
    if r.w < 50 {
        r.w = 50;
    }
    if r.h < 50 {
        r.h = 50;
    }
    if let Ok(mut wm) = state.wm.lock() {
        wm.set_floating_rect(id, r);
    }
}

impl BufferHandler for App {
    fn buffer_destroyed(&mut self, _buffer: &wl_buffer::WlBuffer) {}
}

impl XdgShellHandler for App {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        self.register_toplevel(&surface);
        surface.with_pending_state(|state| {
            state.states.set(xdg_toplevel::State::Activated);
        });
        surface.send_configure();
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        self.unregister_toplevel(&surface);
    }

    fn title_changed(&mut self, surface: ToplevelSurface) {
        self.sync_window_meta(&surface);
    }

    fn app_id_changed(&mut self, surface: ToplevelSurface) {
        self.sync_window_meta(&surface);
    }

    fn move_request(&mut self, surface: ToplevelSurface, _seat: wl_seat::WlSeat, _serial: Serial) {
        // Клиент начал перетаскивание (например, CSD-заголовок): ведём окно за указателем.
        let Some(id) = self.window_id_of(surface.wl_surface()) else {
            return;
        };
        let floating = self.wm.lock().map(|wm| wm.is_floating(id)).unwrap_or(false);
        if floating {
            self.drag = Some((id, self.pointer_pos));
        }
    }

    fn resize_request(
        &mut self,
        surface: ToplevelSurface,
        _seat: wl_seat::WlSeat,
        _serial: Serial,
        edges: xdg_toplevel::ResizeEdge,
    ) {
        let Some(id) = self.window_id_of(surface.wl_surface()) else {
            return;
        };
        let rect = self
            .wm
            .lock()
            .ok()
            .and_then(|wm| wm.floating_rect(id))
            .filter(|r| r.w > 0 && r.h > 0);
        if let Some(rect) = rect {
            self.resize = Some((id, edges, self.pointer_pos, rect));
        }
    }

    fn maximize_request(&mut self, surface: ToplevelSurface) {
        self.set_maximized(&surface, true);
    }

    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        self.set_maximized(&surface, false);
    }

    fn fullscreen_request(&mut self, surface: ToplevelSurface, _output: Option<wl_output::WlOutput>) {
        self.set_fullscreen(&surface, true);
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        self.set_fullscreen(&surface, false);
    }

    fn new_popup(&mut self, _surface: PopupSurface, _positioner: PositionerState) {}
    fn grab(&mut self, _surface: PopupSurface, _seat: wl_seat::WlSeat, _serial: Serial) {}
    fn reposition_request(&mut self, _surface: PopupSurface, _positioner: PositionerState, _token: u32) {}
}

impl SelectionHandler for App {
    type SelectionUserData = ();
}

impl DataDeviceHandler for App {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data_device_state
    }
}

impl ClientDndGrabHandler for App {}

impl ServerDndGrabHandler for App {
    fn send(&mut self, _mime_type: String, _fd: OwnedFd, _seat: Seat<Self>) {}
}

impl CompositorHandler for App {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client.get_data::<ClientState>().unwrap().compositor_state
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);
    }
}

impl ShmHandler for App {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

impl SeatHandler for App {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seat_state
    }
    fn focus_changed(&mut self, _seat: &Seat<Self>, _focused: Option<&WlSurface>) {}
    fn cursor_image(&mut self, _seat: &Seat<Self>, _image: smithay::input::pointer::CursorImageStatus) {}
}

#[derive(Default)]
struct ClientState {
    compositor_state: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}
    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {}
}

delegate_compositor!(App);
delegate_data_device!(App);
delegate_shm!(App);
delegate_seat!(App);
delegate_xdg_shell!(App);

pub fn run(wm_state: Arc<Mutex<WmState>>) {
    let mut display: Display<App> = match Display::new() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("не удалось создать Wayland-сессию: {e}");
            return;
        }
    };
    let dh = display.handle();

    let compositor_state = CompositorState::new::<App>(&dh);
    let shm_state = ShmState::new::<App>(&dh, vec![]);
    let mut seat_state = SeatState::new();
    let seat = seat_state.new_wl_seat(&dh, "spects");

    let mut state = App {
        compositor_state,
        xdg_shell_state: XdgShellState::new::<App>(&dh),
        shm_state,
        seat_state,
        data_device_state: DataDeviceState::new::<App>(&dh),
        seat,
        wm: wm_state,
        windows: HashMap::new(),
        toplevel_count: 0,
        pointer_pos: (0.0, 0.0),
        drag: None,
        resize: None,
        output_rect: Rect::new(0, 0, 0, 0),
        pre_max_rect: HashMap::new(),
    };

    let keyboard = state.seat.add_keyboard(Default::default(), 200, 200).unwrap();

    let listener = match ListeningSocket::bind("wayland-5") {
        Ok(l) => l,
        Err(e) => {
            eprintln!("не удалось привязать Wayland-сокет: {e}");
            return;
        }
    };

    let (mut backend, mut winit) = match winit::init::<smithay::backend::renderer::gles::GlesRenderer>() {
        Ok(pair) => pair,
        Err(e) => {
            eprintln!("ошибка инициализации рендерера: {e}");
            return;
        }
    };

    let start_time = std::time::Instant::now();

    loop {
        let size = backend.window_size();
        let area = (size.w, size.h);
        state.output_rect = Rect::new(0, 0, size.w, size.h);

        let _ = winit.dispatch_new_events(|event| match event {
            WinitEvent::Input(event) => match event {
                InputEvent::Keyboard { event } => {
                    keyboard.input::<(), _>(
                        &mut state,
                        event.key_code(),
                        event.state(),
                        0.into(),
                        0,
                        |_, _, _| {
                            //
                            FilterResult::Forward
                        },
                    );
                }
                InputEvent::PointerMotionAbsolute { event } => {
                    let p = event.position();
                    let prev = state.pointer_pos;
                    state.pointer_pos = (p.x, p.y);
                    if let Some((id, _)) = state.drag {
                        // Перетаскивание плавающего окна за указателем.
                        let dx = (p.x - prev.0) as i32;
                        let dy = (p.y - prev.1) as i32;
                        state.drag = Some((id, (p.x, p.y)));
                        if let Ok(mut wm) = state.wm.lock() {
                            wm.move_floating(id, dx, dy);
                        }
                    } else if state.resize.is_some() {
                        apply_resize(&mut state);
                    } else {
                        let pos = state.pointer_pos;
                        focus_at(&mut state, &keyboard, pos, area);
                    }
                }
                InputEvent::PointerButton { event } => {
                    if matches!(event.state(), ButtonState::Released) {
                        state.drag = None;
                        state.resize = None;
                    }
                    // Клик: фокус окна под указателем (по последней позиции).
                    let pos = state.pointer_pos;
                    focus_at(&mut state, &keyboard, pos, area);
                }
                _ => {}
            },
            _ => (),
        });

        let damage = Rectangle::from_size(size);
        {
            let (renderer, mut framebuffer) = backend.bind().unwrap();
            // Раскладка текущего workspace'а — позиционируем окна (тил + floating).
            let layout = state
                .wm
                .lock()
                .ok()
                .map(|mut wm| wm.compute_current_layout(Rect::new(0, 0, size.w, size.h)));
            let elements = state
                .xdg_shell_state
                .toplevel_surfaces()
                .iter()
                .flat_map(|surface| {
                    let sid = surface.wl_surface().id();
                    let pos = state
                        .windows
                        .iter()
                        .find(|(_, s)| s.id() == sid)
                        .and_then(|(id, _)| layout.as_ref().and_then(|l| l.get(id)))
                        .map(|r| (r.x, r.y))
                        .unwrap_or((0, 0));
                    render_elements_from_surface_tree(
                        renderer,
                        surface.wl_surface(),
                        pos,
                        1.0,
                        1.0,
                        Kind::Unspecified,
                    )
                })
                .collect::<Vec<WaylandSurfaceRenderElement<GlesRenderer>>>();

            let mut frame = renderer
                .render(&mut framebuffer, size, Transform::Flipped180)
                .unwrap();
            frame.clear(Color32F::new(0.1, 0.0, 0.0, 1.0), &[damage]).unwrap();
            draw_render_elements(&mut frame, 1.0, &elements, &[damage]).unwrap();
            let _ = frame.finish().unwrap();

            for surface in state.xdg_shell_state.toplevel_surfaces() {
                send_frames_surface_tree(surface.wl_surface(), start_time.elapsed().as_millis() as u32);
            }

            if let Ok(Some(stream)) = listener.accept() {
                match display.handle().insert_client(stream, Arc::new(ClientState::default())) {
                    Ok(client) => {
                        eprintln!("подключён клиент: {client:?}");
                    }
                    Err(e) => eprintln!("ошибка вставки клиента: {e}"),
                }
            }

            if let Err(e) = display.dispatch_clients(&mut state) {
                eprintln!("ошибка диспатча: {e}");
                break;
            }
            if let Err(e) = display.flush_clients() {
                eprintln!("ошибка flush: {e}");
                break;
            }
        }

        backend.submit(Some(&[damage])).unwrap();
    }
}

pub fn send_frames_surface_tree(surface: &WlSurface, time: u32) {
    with_surface_tree_downward(
        surface,
        (),
        |_, _, &()| TraversalAction::DoChildren(()),
        |_surf, states, &()| {
            // the surface may not have any user_data if it is a subsurface and has not
            // yet been commited
            for callback in states
                .cached_state
                .get::<SurfaceAttributes>()
                .current()
                .frame_callbacks
                .drain(..)
            {
                callback.done(time);
            }
        },
        |_, _, &()| true,
    )
}
