//! The embedded console: the guest screen inside the main panel, with
//! keyboard and mouse sent to the VM.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use iced::futures::channel::mpsc::unbounded;
use iced::futures::{SinkExt, Stream, StreamExt};
use iced::keyboard::{self, Key, key::Named};
use iced::mouse::ScrollDelta;
use iced::widget::image::Handle;
use iced::widget::{button, center, column, container, image, mouse_area, pin, responsive, row, space, stack, text};
use iced::{Alignment, Element, Length, Point, Subscription, Task, window};

use crate::backend::{Action, VmInfo, VmState};
use crate::console::{self, Vnc};
use crate::icons::{Icon, icon};
use crate::vnc::{self, Session};
use crate::{App, Message, SEMIBOLD, blocking, keymap, style};

pub struct Console {
    pub uuid: String,
    /// Bumped to reconnect (a new subscription identity).
    generation: u64,
    session: Option<Arc<Session>>,
    frame: Option<(Handle, u32, u32)>,
    cursor: Option<(Handle, u32, u32, u32, u32)>,
    pointer: (u16, u16),
    buttons: u8,
    /// Keyboard goes to the guest.
    pub grab: bool,
    pub fullscreen: bool,
    status: Option<String>,
}

/// What the session thread reports.
#[derive(Clone)]
pub enum SessionEvent {
    Connected(Arc<Session>),
    Frame,
    Cursor,
    Closed(String),
}

impl std::fmt::Debug for SessionEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SessionEvent::Connected(_) => write!(f, "Connected"),
            SessionEvent::Frame => write!(f, "Frame"),
            SessionEvent::Cursor => write!(f, "Cursor"),
            SessionEvent::Closed(e) => write!(f, "Closed({e})"),
        }
    }
}

#[derive(Debug, Clone)]
pub enum ConsoleMsg {
    Open(String),
    Close,
    Session(u64, SessionEvent),
    Move(f32, f32),
    Button(u8, bool),
    Scroll(f32),
    Key(keyboard::Event),
    CtrlAltDel,
    Fullscreen,
    EnableVnc(String),
    VncEnabled(Result<(), String>),
    Reconnect,
}

impl From<ConsoleMsg> for Message {
    fn from(m: ConsoleMsg) -> Self {
        Message::Console(m)
    }
}

fn session_stream(key: &(String, u64)) -> impl Stream<Item = Message> + use<> {
    let (uuid, generation) = key.clone();
    iced::stream::channel(8, async move |mut out| {
        let (tx, mut rx) = unbounded();
        std::thread::Builder::new()
            .name("vnc".into())
            .spawn(move || {
                let ev = |e| ConsoleMsg::Session(generation, e).into();
                match console::open(&uuid) {
                    Ok((session, reader)) => {
                        let _ = tx.unbounded_send(ev(SessionEvent::Connected(session.clone())));
                        let why = vnc::run(&session, reader, |u| {
                            let _ = tx.unbounded_send(ev(match u {
                                vnc::Update::Frame => SessionEvent::Frame,
                                vnc::Update::Cursor => SessionEvent::Cursor,
                            }));
                        });
                        let _ = tx.unbounded_send(ev(SessionEvent::Closed(why.to_string())));
                    }
                    Err(e) => {
                        let _ = tx.unbounded_send(ev(SessionEvent::Closed(e)));
                    }
                }
            })
            .expect("spawn the VNC thread");
        while let Some(m) = rx.next().await {
            if out.send(m).await.is_err() {
                break;
            }
        }
    })
}

impl App {
    pub(crate) fn console_subscription(&self) -> Subscription<Message> {
        let Some(c) = &self.console else { return Subscription::none() };
        let vm = self.vms.iter().find(|v| v.uuid == c.uuid);
        let live = vm.is_some_and(|v| v.state.is_on() && matches!(v.vnc, Vnc::Ready(_)));
        let mut subs = Vec::new();
        if live {
            subs.push(Subscription::run_with((c.uuid.clone(), c.generation), session_stream));
        }
        if c.grab {
            subs.push(iced::event::listen_with(|e, _, _| match e {
                iced::Event::Keyboard(k) => Some(ConsoleMsg::Key(k).into()),
                _ => None,
            }));
        }
        Subscription::batch(subs)
    }

    pub(crate) fn update_console(&mut self, msg: ConsoleMsg) -> Task<Message> {
        if let ConsoleMsg::Open(uuid) = msg {
            self.close_console();
            self.console = Some(Console {
                uuid,
                generation: 0,
                session: None,
                frame: None,
                cursor: None,
                pointer: (0, 0),
                buttons: 0,
                grab: false,
                fullscreen: false,
                status: None,
            });
            return Task::none();
        }
        if let ConsoleMsg::VncEnabled(r) = msg {
            if let Err(e) = r {
                self.error = Some(e);
            }
            return self.refresh();
        }
        if let ConsoleMsg::EnableVnc(uuid) = msg {
            return Task::perform(blocking(move || console::enable_vnc(&uuid)), |r| ConsoleMsg::VncEnabled(r).into());
        }
        let Some(c) = &mut self.console else { return Task::none() };
        match msg {
            ConsoleMsg::Close => {
                let full = c.fullscreen;
                self.close_console();
                if full {
                    return window::latest().and_then(|id| window::set_mode(id, window::Mode::Windowed));
                }
            }
            ConsoleMsg::Session(generation, ev) if generation == c.generation => match ev {
                SessionEvent::Connected(s) => {
                    c.status = None;
                    c.session = Some(s);
                }
                SessionEvent::Frame => {
                    if let Some(s) = &c.session {
                        let screen = s.screen.lock().unwrap();
                        c.frame = Some((Handle::from_rgba(screen.width, screen.height, screen.pixels.clone()), screen.width, screen.height));
                        drop(screen);
                        s.frame_pending.store(false, Ordering::Release);
                    }
                }
                SessionEvent::Cursor => {
                    if let Some(s) = &c.session {
                        c.cursor = s.cursor.lock().unwrap().as_ref().map(|k| {
                            (Handle::from_rgba(k.width, k.height, k.pixels.clone()), k.width, k.height, k.hot_x, k.hot_y)
                        });
                    }
                }
                SessionEvent::Closed(why) => {
                    c.session = None;
                    c.grab = false;
                    c.status = Some(why);
                }
            },
            ConsoleMsg::Session(..) => {}
            ConsoleMsg::Move(x, y) => {
                let (w, h) = c.frame.as_ref().map(|f| (f.1, f.2)).unwrap_or((1, 1));
                c.pointer = ((x.max(0.0) as u32).min(w - 1) as u16, (y.max(0.0) as u32).min(h - 1) as u16);
                if let Some(s) = &c.session {
                    s.pointer(c.pointer.0, c.pointer.1, c.buttons);
                }
            }
            ConsoleMsg::Button(bit, down) => {
                if down {
                    c.buttons |= bit;
                    // The first click takes the keyboard too.
                    c.grab = true;
                } else {
                    c.buttons &= !bit;
                }
                if let Some(s) = &c.session {
                    s.pointer(c.pointer.0, c.pointer.1, c.buttons);
                }
            }
            ConsoleMsg::Scroll(lines) => {
                if let Some(s) = &c.session {
                    let bit = if lines > 0.0 { 8 } else { 16 };
                    for _ in 0..(lines.abs().round() as u32).clamp(1, 5) {
                        s.pointer(c.pointer.0, c.pointer.1, c.buttons | bit);
                        s.pointer(c.pointer.0, c.pointer.1, c.buttons);
                    }
                }
            }
            ConsoleMsg::Key(ev) => {
                let Some(s) = &c.session else { return Task::none() };
                match ev {
                    keyboard::Event::KeyPressed { key, physical_key, modifiers, .. } => {
                        // Ctrl+Alt gives the keyboard back to the host.
                        let is_mod = matches!(key, Key::Named(Named::Control | Named::Alt));
                        if is_mod && modifiers.control() && modifiers.alt() {
                            for (sym, code) in [(0xffe3, 0x1d), (0xffe9, 0x38)] {
                                s.key(false, sym, Some(code));
                            }
                            c.grab = false;
                            return Task::none();
                        }
                        s.key(true, keymap::keysym(&key), keymap::scancode(&physical_key));
                    }
                    keyboard::Event::KeyReleased { key, physical_key, .. } => {
                        s.key(false, keymap::keysym(&key), keymap::scancode(&physical_key));
                    }
                    keyboard::Event::ModifiersChanged(_) => {}
                }
            }
            ConsoleMsg::CtrlAltDel => {
                if let Some(s) = &c.session {
                    let keys = [(0xffe3, 0x1d), (0xffe9, 0x38), (0xffff, 0xd3)];
                    for (sym, code) in keys {
                        s.key(true, sym, Some(code));
                    }
                    for (sym, code) in keys.iter().rev() {
                        s.key(false, *sym, Some(*code));
                    }
                }
            }
            ConsoleMsg::Fullscreen => {
                c.fullscreen = !c.fullscreen;
                let mode = if c.fullscreen { window::Mode::Fullscreen } else { window::Mode::Windowed };
                return window::latest().and_then(move |id| window::set_mode(id, mode));
            }
            ConsoleMsg::Reconnect => {
                c.generation += 1;
                c.status = None;
            }
            ConsoleMsg::Open(_) | ConsoleMsg::EnableVnc(_) | ConsoleMsg::VncEnabled(_) => unreachable!(),
        }
        Task::none()
    }

    pub(crate) fn close_console(&mut self) {
        if let Some(c) = self.console.take() {
            if let Some(s) = c.session {
                s.close();
            }
        }
    }

    /// The console page for `vm`, in place of the details.
    pub(crate) fn console_view<'a>(&'a self, c: &'a Console, vm: &'a VmInfo) -> Element<'a, Message> {
        let colors = self.colors();
        let tool = |i: Icon, tip: &'a str, msg: Option<Message>| self.icon_button(i, tip, msg);
        let live = c.session.is_some();
        let hint = if !live {
            ""
        } else if c.grab {
            "Teclado na VM · Ctrl+Alt devolve"
        } else {
            "Clique na tela para usar o teclado"
        };

        let bar = row![
            button(row![icon(Icon::Back, 15.0, colors.text), text("Voltar").size(13)].spacing(6).align_y(Alignment::Center))
                .padding([6, 10])
                .style(style::ghost)
                .on_press(ConsoleMsg::Close.into()),
            text(&vm.name).size(15).font(SEMIBOLD),
            style::dot(vm.state, 7.0),
            text(hint).size(12).style(style::muted),
            space().width(Length::Fill),
            tool(Icon::Keyboard, "Enviar Ctrl+Alt+Del", live.then(|| ConsoleMsg::CtrlAltDel.into())),
            tool(
                if c.fullscreen { Icon::Shrink } else { Icon::Expand },
                if c.fullscreen { "Sair da tela cheia" } else { "Tela cheia" },
                Some(ConsoleMsg::Fullscreen.into()),
            ),
            tool(Icon::External, "Abrir no virt-viewer (SPICE)", Some(Message::OpenConsole(vm.name.clone()))),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .padding([8, 12]);

        let body: Element<'a, Message> = match (vm.state, vm.vnc) {
            (s, _) if !s.is_on() => self.console_note(
                "A VM está desligada.",
                Some(("Ligar", Message::Act(vm.uuid.clone(), Action::Start))),
            ),
            (_, Vnc::Missing) => self.console_note(
                "Para mostrar a tela aqui, a VM precisa de uma saída VNC local: sem porta de rede, só acessível pelo \
                 Casulo, ao lado do SPICE (que continua para o virt-viewer). Vale depois de desligar e ligar a VM.",
                Some(("Habilitar console embutido", ConsoleMsg::EnableVnc(vm.uuid.clone()).into())),
            ),
            (_, Vnc::NextBoot) => self.console_note(
                "Console habilitado. Desligue e ligue a VM (reiniciar por dentro não basta) para ele aparecer aqui.",
                None,
            ),
            _ if vm.state == VmState::Paused && c.frame.is_none() => self.console_note("A VM está pausada.", None),
            _ => match (&c.frame, &c.status) {
                (_, Some(why)) if !live => self.console_note(
                    &format!("O console desconectou: {why}"),
                    Some(("Reconectar", ConsoleMsg::Reconnect.into())),
                ),
                (None, _) => center(text("Conectando…").size(13).style(style::muted)).into(),
                (Some(frame), _) => self.screen(c, frame),
            },
        };

        column![
            bar,
            container(body).width(Length::Fill).height(Length::Fill).style(style::console_bg),
        ]
        .into()
    }

    fn console_note<'a>(&self, msg: &str, action: Option<(&'a str, Message)>) -> Element<'a, Message> {
        let mut col = column![text(msg.to_string()).size(14).style(style::muted).width(Length::Fixed(460.0))]
            .spacing(16)
            .align_x(Alignment::Center);
        if let Some((label, m)) = action {
            col = col.push(button(text(label).size(14)).padding([9, 16]).style(style::primary).on_press(m));
        }
        center(col).into()
    }

    /// The guest screen, scaled to fit, with input wired up.
    fn screen<'a>(&'a self, c: &'a Console, frame: &'a (Handle, u32, u32)) -> Element<'a, Message> {
        let (handle, w, h) = (frame.0.clone(), frame.1, frame.2);
        let cursor = c.cursor.clone();
        let pointer = c.pointer;
        responsive(move |size| {
            // Fit inside the area, never upscaling past 1:1 by much blur.
            let scale = (size.width / w as f32).min(size.height / h as f32).min(1.0).max(0.1);
            let (dw, dh) = (w as f32 * scale, h as f32 * scale);
            let mut layers = stack![image(handle.clone()).width(dw).height(dh)];
            if let Some((ch, cw, chh, hx, hy)) = &cursor {
                let x = (pointer.0 as f32 - *hx as f32) * scale;
                let y = (pointer.1 as f32 - *hy as f32) * scale;
                layers = layers.push(
                    pin(image(ch.clone()).width(*cw as f32 * scale).height(*chh as f32 * scale)).x(x.max(0.0)).y(y.max(0.0)),
                );
            }
            let area = mouse_area(container(layers).width(dw).height(dh))
                .on_move(move |p: Point| ConsoleMsg::Move(p.x / scale, p.y / scale).into())
                .on_press(ConsoleMsg::Button(1, true).into())
                .on_release(ConsoleMsg::Button(1, false).into())
                .on_middle_press(ConsoleMsg::Button(2, true).into())
                .on_middle_release(ConsoleMsg::Button(2, false).into())
                .on_right_press(ConsoleMsg::Button(4, true).into())
                .on_right_release(ConsoleMsg::Button(4, false).into())
                .on_scroll(|d| {
                    let lines = match d {
                        ScrollDelta::Lines { y, .. } => y,
                        ScrollDelta::Pixels { y, .. } => y / 40.0,
                    };
                    ConsoleMsg::Scroll(lines).into()
                })
                .interaction(if cursor.is_some() { iced::mouse::Interaction::Hidden } else { iced::mouse::Interaction::Crosshair });
            center(area).into()
        })
        .into()
    }
}
