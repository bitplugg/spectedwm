//! Wayland-бэкенд на базе Smithay: xdg_shell, shm, seat, буферы, рендеринг,
//! обработка ввода и интеграция с ядром (spectedwm-core).

use std::{
    collections::HashMap,
    os::unix::io::OwnedFd,
    sync::{Arc, Mutex},
};

use spectedwm_core::window::WindowId;
use spectedwm_core::workspace::WmState;

use smithay::{
    backend::{
        input::{InputEvent, KeyboardKeyEvent},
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
    input::{keyboard::FilterResult, Seat, SeatHandler, SeatState},
    utils::{Rectangle, Serial, Transform},
    wayland::{
        buffer::BufferHandler,
        compositor::{
            with_surface_tree_downward, CompositorClientState, CompositorHandler, CompositorState,
            SurfaceAttributes, TraversalAction,
        },
        selection::{
            data_device::{ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler},
            SelectionHandler,
        },
        shell::xdg::{PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState},
        shm::{ShmHandler, ShmState},
    },
};
use wayland_protocols::xdg::shell::server::xdg_toplevel;
use wayland_server::{
    backend::{ClientId, ClientData, DisconnectReason, ObjectId},
    protocol::{wl_buffer, wl_seat, wl_surface::WlSurface},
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
    /// Соответствие wl_surface -> окно ядра.
    toplevels: HashMap<ObjectId, WindowId>,
    /// Счётчик toplevel-ов для генерации app_id.
    toplevel_count: u64,
}

impl App {
    /// Регистрация нового toplevel-окна в ядре (tiling-модель).
    fn register_toplevel(&mut self, surface: &ToplevelSurface) {
        let n = self.toplevel_count;
        self.toplevel_count += 1;
        let app_id = format!("toplevel-{n}");
        let key = surface.wl_surface().id();
        let window_id = match self.wm.lock() {
            Ok(mut wm) => wm.spawn(app_id),
            Err(_) => return,
        };
        self.toplevels.insert(key, window_id);
    }

    /// Удаление toplevel-окна из ядра при уничтожении поверхности.
    fn unregister_toplevel(&mut self, surface: &ToplevelSurface) {
        let key = surface.wl_surface().id();
        if let Some(window_id) = self.toplevels.remove(&key) {
            if let Ok(mut wm) = self.wm.lock() {
                wm.remove_window(window_id);
            }
        }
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
        toplevels: HashMap::new(),
        toplevel_count: 0,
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
                InputEvent::PointerMotionAbsolute { .. } | InputEvent::PointerButton { .. } => {
                    // Наведение/клик мышью: фокусируем первое toplevel-окно.
                    if let Some(surface) = state.xdg_shell_state.toplevel_surfaces().iter().next().cloned() {
                        let surface = surface.wl_surface().clone();
                        keyboard.set_focus(&mut state, Some(surface), 0.into());
                    };
                }
                _ => {}
            },
            _ => (),
        });

        let size = backend.window_size();
        let damage = Rectangle::from_size(size);
        {
            let (renderer, mut framebuffer) = backend.bind().unwrap();
            let elements = state
                .xdg_shell_state
                .toplevel_surfaces()
                .iter()
                .flat_map(|surface| {
                    render_elements_from_surface_tree(
                        renderer,
                        surface.wl_surface(),
                        (0, 0),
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
