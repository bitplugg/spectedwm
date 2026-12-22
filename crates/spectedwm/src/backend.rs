//! Wayland-бэкенд на базе Smithay.
//!
//! Минимальный каркас: создаёт сессию, слушает клиентов и
//! диспатчит события. Здесь будут xdg_wm_base, xdg_shell, shm,
//! ввод и рендеринг окон.

use std::sync::Arc;

use smithay::delegate_compositor;
use smithay::reexports::wayland_server::backend::{ClientData, ClientId, DisconnectReason};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::wayland_server::{Client, Display, ListeningSocket};
use smithay::wayland::compositor::{CompositorClientState, CompositorHandler, CompositorState};

struct App {
    compositor_state: CompositorState,
}

impl CompositorHandler for App {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client.get_data::<ClientState>().unwrap().compositor_state
    }

    fn commit(&mut self, _surface: &WlSurface) {}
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

pub fn run() {
    let mut display: Display<App> = match Display::new() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("не удалось создать Wayland-сессию: {e}");
            return;
        }
    };
    let dh = display.handle();

    let compositor_state = CompositorState::new::<App>(&dh);
    let mut state = App {
        compositor_state,
    };

    let listener = match ListeningSocket::bind("wayland-5") {
        Ok(l) => l,
        Err(e) => {
            eprintln!("не удалось привязать Wayland-сокет: {e}");
            return;
        }
    };

    loop {
        match listener.accept() {
            Ok(Some(stream)) => {
                match display.handle().insert_client(stream, Arc::new(ClientState::default())) {
                    Ok(client) => {
                        eprintln!("подключён Wayland-клиент: {client:?}");
                    }
                    Err(e) => eprintln!("ошибка вставки клиента: {e}"),
                }
            }
            Ok(None) => continue,
            Err(e) => {
                eprintln!("ошибка accept: {e}");
                break;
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
}
