//! Статус-бар spectedwm: Wayland-клиент на wlr-layer-shell.
//!
//! Создаёт layer-surface (верх экрана, exclusive-zone = высота бара),
//! рисует строку статуса (workspace, окна, время) в shm-буфер собственным
//! рендерером шрифтов (fontdue). Статус запрашивается у compositor'а
//! по IPC-сокету. Работает только внутри сессии spectedwm
//! (WAYLAND_DISPLAY указывает на наш compositor).

use std::io::{BufRead, BufReader, Write};
use std::os::unix::io::{AsFd, AsRawFd};
use std::os::unix::net::UnixStream;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use wayland_client::{
    globals::{registry_queue_init, GlobalList, GlobalListContents},
    protocol::{wl_buffer, wl_compositor, wl_registry, wl_shm, wl_shm_pool, wl_surface},
    Connection, Dispatch, EventQueue, QueueHandle,
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{self, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{self, ZwlrLayerSurfaceV1},
};

/// Высота бара в пикселях.
const BAR_HEIGHT: u32 = 24;
/// Шрифт текста (px).
const FONT_SIZE: f32 = 14.0;
/// Фон бара в формате (r, g, b).
const BG: (u8, u8, u8) = (30, 32, 40);
/// Текст бара в формате (r, g, b).
const FG: (u8, u8, u8) = (235, 235, 235);

fn default_socket() -> String {
    std::env::var("XDG_RUNTIME_DIR")
        .ok()
        .map(|d| format!("{d}/spectedwm.sock"))
        .unwrap_or_else(|| "/tmp/spectedwm.sock".into())
}

/// Запрос статуса у compositor'а: {"cmd":"status"} -> {"result":"Status","data":{...}}.
fn status_via_socket(socket: &str) -> Option<serde_json::Value> {
    let mut stream = UnixStream::connect(socket).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    stream.write_all(b"{\"cmd\":\"status\"}\n").ok()?;
    stream.flush().ok()?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    if line.trim().is_empty() {
        return None;
    }
    serde_json::from_str(line.trim()).ok()
}

fn now_time() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{:02}:{:02}:{:02}", now / 3600 % 24, now / 60 % 60, now % 60)
}

/// Текст статус-строки: `workspace 3 · 5 окон · 12:00:00`.
fn status_text(socket: &str) -> String {
    let time = now_time();
    match status_via_socket(socket) {
        Some(json) => {
            let data = json.get("data").cloned().unwrap_or(serde_json::Value::Null);
            let current = data.get("current").and_then(|v| v.as_i64()).unwrap_or(0);
            let windows = data.get("windows").and_then(|v| v.as_i64()).unwrap_or(0);
            format!("workspace {current} · {windows} окон · {time}")
        }
        None => format!("spectedwm · {time}"),
    }
}

/// Шрифт из системных каталогов (ищем первый подходящий .ttf).
fn load_font() -> Option<&'static fontdue::Font> {
    static FONT: OnceLock<Option<fontdue::Font>> = OnceLock::new();
    FONT.get_or_init(|| {
        const PATHS: [&str; 6] = [
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
            "/usr/share/fonts/liberation/LiberationSans-Regular.ttf",
            "/usr/share/fonts/truetype/freefont/FreeSans.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        ];
        let settings = fontdue::FontSettings::default();
        for path in PATHS {
            if let Ok(bytes) = std::fs::read(path) {
                if let Ok(f) = fontdue::Font::from_bytes(bytes, settings) {
                    return Some(f);
                }
            }
        }
        for dir in ["/usr/share/fonts/truetype", "/usr/share/fonts"] {
            let Ok(rd) = std::fs::read_dir(dir) else { continue };
            for entry in rd.flatten() {
                let p = entry.path();
                if p.extension().map(|e| e == "ttf").unwrap_or(false) {
                    if let Ok(bytes) = std::fs::read(&p) {
                        if let Ok(f) = fontdue::Font::from_bytes(bytes, settings) {
                            return Some(f);
                        }
                    }
                }
            }
        }
        None
    })
    .as_ref()
}

/// Отрисовка строки в ARGB8888-пиксели (little-endian: B,G,R,A).
fn render(px: &mut [u8], w: usize, h: usize, text: &str) {
    for p in px.chunks_exact_mut(4) {
        p[0] = BG.2;
        p[1] = BG.1;
        p[2] = BG.0;
        p[3] = 255;
    }
    let Some(font) = load_font() else { return };
    // Базовая линия: центр бара + половина высоты прописных (~0.36em).
    let baseline = h as i32 / 2 + (FONT_SIZE * 0.36) as i32;
    let mut pen = 8i32;
    for ch in text.chars() {
        let (m, bitmap) = font.rasterize(ch, FONT_SIZE);
        let x0 = pen + m.xmin;
        let y0 = baseline - m.ymin - m.height as i32;
        for gy in 0..m.height {
            for gx in 0..m.width {
                let g = bitmap[gy * m.width + gx];
                if g == 0 {
                    continue;
                }
                let x = x0 + gx as i32;
                let y = y0 + gy as i32;
                if x < 0 || y < 0 || x as usize >= w || y as usize >= h {
                    continue;
                }
                let o = (y as usize * w + x as usize) * 4;
                let a = u16::from(g);
                let inv = 255 - a;
                px[o] = (u16::from(px[o]) * inv / 255 + u16::from(FG.2) * a / 255) as u8;
                px[o + 1] = (u16::from(px[o + 1]) * inv / 255 + u16::from(FG.1) * a / 255) as u8;
                px[o + 2] = (u16::from(px[o + 2]) * inv / 255 + u16::from(FG.0) * a / 255) as u8;
                px[o + 3] = 255;
            }
        }
        pen += m.advance_width.ceil() as i32;
    }
}

/// Один shm-буфер (ping-pong: пока буфер у compositor'а, рисуем во второй).
struct Slot {
    id: usize,
    pool: wl_shm_pool::WlShmPool,
    buffer: wl_buffer::WlBuffer,
    mmap: memmap2::MmapMut,
    in_use: bool,
}

struct Bar {
    qh: QueueHandle<Bar>,
    shm: wl_shm::WlShm,
    surface: wl_surface::WlSurface,
    layer_surface: Option<ZwlrLayerSurfaceV1>,
    slots: Vec<Slot>,
    next_id: usize,
    width: i32,
    height: i32,
    configured: bool,
    closed: bool,
    text: String,
    socket: String,
}

impl Bar {
    /// Пересоздать буферы под новый размер.
    fn rebuild_slots(&mut self, w: i32, h: i32) {
        for slot in self.slots.drain(..) {
            slot.buffer.destroy();
            slot.pool.destroy();
        }
        self.width = w;
        self.height = h;
        for _ in 0..2 {
            if let Some(slot) = self.create_slot(w, h) {
                self.slots.push(slot);
            }
        }
    }

    fn create_slot(&mut self, w: i32, h: i32) -> Option<Slot> {
        let len = (w as usize) * (h as usize) * 4;
        let path = std::env::temp_dir().join(format!(
            "spectedwm-bar-{}-{}.shm",
            std::process::id(),
            len
        ));
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)
            .ok()?;
        file.set_len(len as u64).ok()?;
        let mmap = unsafe { memmap2::MmapMut::map_mut(&file).ok()? };
        let _ = std::fs::remove_file(&path);

        let pool = self
            .shm
            .create_pool(file.as_fd(), len as i32, &self.qh, ());
        let id = self.next_id;
        self.next_id += 1;
        let buffer = pool.create_buffer(
            0,
            w,
            h,
            w * 4,
            wl_shm::Format::Argb8888,
            &self.qh,
            id,
        );
        Some(Slot {
            id,
            pool,
            buffer,
            mmap,
            in_use: false,
        })
    }

    /// Нарисовать текст в свободный буфер и представить поверхности.
    fn draw(&mut self) {
        if !self.configured || self.width <= 0 || self.height <= 0 {
            return;
        }
        let Some(idx) = self.slots.iter().position(|s| !s.in_use) else {
            return; // оба буфера у compositor'а — попробуем в следующий тик
        };
        render(
            &mut self.slots[idx].mmap,
            self.width as usize,
            self.height as usize,
            &self.text,
        );
        let buffer = self.slots[idx].buffer.clone();
        self.surface.attach(Some(&buffer), 0, 0);
        self.surface
            .damage_buffer(0, 0, self.width, self.height);
        self.surface.commit();
        self.slots[idx].in_use = true;
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Bar {
    fn event(
        _state: &mut Bar,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Bar>,
    ) {
    }
}

impl Dispatch<wl_compositor::WlCompositor, ()> for Bar {
    fn event(
        _state: &mut Bar,
        _: &wl_compositor::WlCompositor,
        _: wl_compositor::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Bar>,
    ) {
    }
}

impl Dispatch<wl_surface::WlSurface, ()> for Bar {
    fn event(
        _state: &mut Bar,
        _: &wl_surface::WlSurface,
        _: wl_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Bar>,
    ) {
    }
}

impl Dispatch<wl_shm::WlShm, ()> for Bar {
    fn event(
        _state: &mut Bar,
        _: &wl_shm::WlShm,
        _: wl_shm::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Bar>,
    ) {
    }
}

impl Dispatch<wl_shm_pool::WlShmPool, ()> for Bar {
    fn event(
        _state: &mut Bar,
        _: &wl_shm_pool::WlShmPool,
        _: wl_shm_pool::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Bar>,
    ) {
    }
}

impl Dispatch<wl_buffer::WlBuffer, usize> for Bar {
    fn event(
        state: &mut Bar,
        _: &wl_buffer::WlBuffer,
        event: wl_buffer::Event,
        id: &usize,
        _: &Connection,
        _: &QueueHandle<Bar>,
    ) {
        if let wl_buffer::Event::Release = event {
            if let Some(i) = state.slots.iter().position(|s| s.id == *id) {
                state.slots[i].in_use = false;
            }
        }
    }
}

impl Dispatch<ZwlrLayerShellV1, ()> for Bar {
    fn event(
        _state: &mut Bar,
        _: &ZwlrLayerShellV1,
        _: zwlr_layer_shell_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Bar>,
    ) {
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, ()> for Bar {
    fn event(
        state: &mut Bar,
        _: &ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Bar>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure { serial, width, height } => {
                if let Some(ls) = &state.layer_surface {
                    ls.ack_configure(serial);
                }
                if width > 0 && height > 0 {
                    let (w, h) = (width as i32, height as i32);
                    if w != state.width || h != state.height || state.slots.is_empty() {
                        state.rebuild_slots(w, h);
                    }
                    state.configured = true;
                    state.draw();
                }
                // width == 0: сервер ещё не решил размер — ждём следующий configure
            }
            zwlr_layer_surface_v1::Event::Closed => {
                state.closed = true;
            }
            _ => {}
        }
    }
}

fn main() {
    if let Err(e) = run() {
        eprintln!("spectedwm-bar: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let socket = std::env::args()
        .nth(1)
        .unwrap_or_else(default_socket);

    let conn = Connection::connect_to_env().map_err(|e| {
        format!("не удалось подключиться к Wayland (запущены внутри spectedwm?): {e}")
    })?;
    let (globals, mut queue): (GlobalList, EventQueue<Bar>) = registry_queue_init(&conn)?;
    let qh = queue.handle();

    let compositor: wl_compositor::WlCompositor = globals.bind(&qh, 1..=5, ())?;
    let shm: wl_shm::WlShm = globals.bind(&qh, 1..=2, ())?;
    let layer_shell: ZwlrLayerShellV1 = globals.bind(&qh, 1..=4, ())?;

    let surface = compositor.create_surface(&qh, ());
    let layer_surface = layer_shell.get_layer_surface(
        &surface,
        None,
        zwlr_layer_shell_v1::Layer::Top,
        "bar".into(),
        &qh,
        (),
    );
    layer_surface.set_size(0, BAR_HEIGHT);
    layer_surface.set_anchor(
        zwlr_layer_surface_v1::Anchor::Top
            | zwlr_layer_surface_v1::Anchor::Left
            | zwlr_layer_surface_v1::Anchor::Right,
    );
    layer_surface.set_exclusive_zone(BAR_HEIGHT as i32);
    layer_surface.set_keyboard_interactivity(zwlr_layer_surface_v1::KeyboardInteractivity::None);
    surface.commit();

    let mut bar = Bar {
        qh,
        shm,
        surface,
        layer_surface: Some(layer_surface),
        slots: Vec::new(),
        next_id: 0,
        width: 0,
        height: 0,
        configured: false,
        closed: false,
        text: String::new(),
        socket,
    };
    bar.text = status_text(&bar.socket);

    let mut last_tick = Instant::now();
    loop {
        queue.dispatch_pending(&mut bar)?;
        if bar.closed {
            break;
        }

        // Раз в секунду: время + статус; перерисовка при изменении текста.
        if last_tick.elapsed() >= Duration::from_secs(1) {
            last_tick = Instant::now();
            let text = status_text(&bar.socket);
            if text != bar.text {
                bar.text = text;
                bar.draw();
            }
        }

        conn.flush()?;

        match conn.prepare_read() {
            Some(guard) => {
                let fd = guard.connection_fd();
                let mut pollfd = libc::pollfd {
                    fd: fd.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                };
                let n = unsafe { libc::poll(&mut pollfd, 1, 250) };
                if n > 0
                    && pollfd.revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0
                {
                    let _ = guard.read();
                }
                // Таймаут: guard отменяет чтение при drop.
            }
            None => {
                // Отложенные события (или чтение уже идёт) — обрабатываем и ждём чуть-чуть.
                let _ = conn.backend().dispatch_inner_queue();
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
    Ok(())
}
