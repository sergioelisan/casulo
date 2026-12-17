//! A small VNC (RFB 3.8) client for the embedded console. libvirt hands us
//! a socket straight into QEMU's VNC server (`virDomainOpenGraphicsFD`),
//! so there is no network port, no password and no TLS to deal with.
//!
//! Supported: Raw and CopyRect updates, desktop resize, the guest cursor
//! (Cursor pseudo-encoding) and QEMU's extended key events, which send
//! scancodes so the guest's own keyboard layout applies.

use std::io::{BufReader, Read, Write};
use std::os::fd::FromRawFd;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const RAW: i32 = 0;
const COPY_RECT: i32 = 1;
const DESKTOP_SIZE: i32 = -223;
const CURSOR: i32 = -239;
const QEMU_EXT_KEY: i32 = -258;

/// The guest screen, RGBA.
#[derive(Default)]
pub struct Screen {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// The guest's pointer image, RGBA, with its hotspot.
#[derive(Debug, Clone)]
pub struct Cursor {
    pub width: u32,
    pub height: u32,
    pub hot_x: u32,
    pub hot_y: u32,
    pub pixels: Vec<u8>,
}

pub struct Session {
    pub screen: Mutex<Screen>,
    pub cursor: Mutex<Option<Cursor>>,
    writer: Mutex<UnixStream>,
    ext_keys: AtomicBool,
    /// Set when a frame was announced and not yet picked up by the UI, so
    /// a busy screen sends one notification per frame the UI can draw.
    pub frame_pending: AtomicBool,
}

/// What the session reports to the UI.
#[derive(Debug, Clone)]
pub enum Update {
    Frame,
    Cursor,
}

impl Session {
    fn send(&self, bytes: &[u8]) {
        if let Ok(mut w) = self.writer.lock() {
            let _ = w.write_all(bytes);
        }
    }

    /// Pointer at (x, y) in guest pixels; `buttons` bit 0 left, 1 middle,
    /// 2 right, 3/4 wheel up/down.
    pub fn pointer(&self, x: u16, y: u16, buttons: u8) {
        let mut m = vec![5, buttons];
        m.extend(x.to_be_bytes());
        m.extend(y.to_be_bytes());
        self.send(&m);
    }

    /// A key press or release. `scancode` (XT) is used when QEMU accepts
    /// extended key events; otherwise the X keysym.
    pub fn key(&self, down: bool, keysym: u32, scancode: Option<u32>) {
        match scancode.filter(|_| self.ext_keys.load(Ordering::Relaxed)) {
            Some(code) => {
                let mut m = vec![255, 0];
                m.extend((down as u16).to_be_bytes());
                m.extend(keysym.to_be_bytes());
                m.extend(code.to_be_bytes());
                self.send(&m);
            }
            None if keysym != 0 => {
                let mut m = vec![4, down as u8, 0, 0];
                m.extend(keysym.to_be_bytes());
                self.send(&m);
            }
            None => {}
        }
    }

    /// Ends the session: the reader thread sees the socket close and stops.
    pub fn close(&self) {
        if let Ok(w) = self.writer.lock() {
            let _ = w.shutdown(std::net::Shutdown::Both);
        }
    }

    fn request(&self, incremental: bool, w: u32, h: u32) {
        let mut m = vec![3, incremental as u8, 0, 0, 0, 0];
        m.extend((w as u16).to_be_bytes());
        m.extend((h as u16).to_be_bytes());
        self.send(&m);
    }
}

fn read_u8(r: &mut impl Read) -> std::io::Result<u8> {
    let mut b = [0; 1];
    r.read_exact(&mut b)?;
    Ok(b[0])
}
fn read_u16(r: &mut impl Read) -> std::io::Result<u16> {
    let mut b = [0; 2];
    r.read_exact(&mut b)?;
    Ok(u16::from_be_bytes(b))
}
fn read_u32(r: &mut impl Read) -> std::io::Result<u32> {
    let mut b = [0; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_be_bytes(b))
}
fn skip(r: &mut impl Read, n: usize) -> std::io::Result<()> {
    std::io::copy(&mut r.take(n as u64), &mut std::io::sink()).map(|_| ())
}

fn err(msg: impl Into<String>) -> std::io::Error {
    std::io::Error::other(msg.into())
}

/// Handshake on a socket from `virDomainOpenGraphicsFD`.
pub fn connect(fd: i32) -> std::io::Result<(Arc<Session>, BufReader<UnixStream>)> {
    // SAFETY: libvirt gave us this descriptor and we are its only owner.
    let stream = unsafe { UnixStream::from_raw_fd(fd) };
    let mut writer = stream.try_clone()?;
    let mut r = BufReader::new(stream);

    let mut version = [0u8; 12];
    r.read_exact(&mut version)?;
    if !version.starts_with(b"RFB 003.") {
        return Err(err("o servidor não fala VNC"));
    }
    writer.write_all(b"RFB 003.008\n")?;

    let n = read_u8(&mut r)? as usize;
    if n == 0 {
        let len = read_u32(&mut r)? as usize;
        let mut reason = vec![0; len];
        r.read_exact(&mut reason)?;
        return Err(err(format!("VNC recusou: {}", String::from_utf8_lossy(&reason))));
    }
    let mut types = vec![0; n];
    r.read_exact(&mut types)?;
    if !types.contains(&1) {
        return Err(err("o VNC da VM pede senha; o console embutido não suporta isso"));
    }
    writer.write_all(&[1])?;
    if read_u32(&mut r)? != 0 {
        return Err(err("o VNC recusou a conexão"));
    }

    writer.write_all(&[1])?; // ClientInit: shared
    let width = read_u16(&mut r)? as u32;
    let height = read_u16(&mut r)? as u32;
    skip(&mut r, 16)?; // the server's pixel format; we set ours below
    let len = read_u32(&mut r)? as usize;
    skip(&mut r, len)?; // desktop name

    // 32 bpp, depth 24, little endian, true colour, R G B in bytes 0 1 2:
    // the bytes arrive as RGBX, ready to become RGBA.
    let mut pf = vec![0, 0, 0, 0, 32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16, 0, 0, 0];
    let encodings = [RAW, COPY_RECT, DESKTOP_SIZE, CURSOR, QEMU_EXT_KEY];
    pf.extend([2, 0]);
    pf.extend((encodings.len() as u16).to_be_bytes());
    for e in encodings {
        pf.extend(e.to_be_bytes());
    }
    writer.write_all(&pf)?;

    let session = Arc::new(Session {
        screen: Mutex::new(Screen { width, height, pixels: vec![0; (width * height * 4) as usize] }),
        cursor: Mutex::new(None),
        writer: Mutex::new(writer),
        ext_keys: AtomicBool::new(false),
        frame_pending: AtomicBool::new(false),
    });
    session.request(false, width, height);
    Ok((session, r))
}

/// Reads server messages until the connection ends, calling `notify` on
/// each change. Returns the reason it stopped.
pub fn run(session: &Session, mut r: BufReader<UnixStream>, mut notify: impl FnMut(Update)) -> std::io::Error {
    loop {
        if let Err(e) = step(session, &mut r, &mut notify) {
            return e;
        }
    }
}

fn step(session: &Session, r: &mut BufReader<UnixStream>, notify: &mut impl FnMut(Update)) -> std::io::Result<()> {
    match read_u8(r)? {
        0 => {
            skip(r, 1)?;
            let n = read_u16(r)?;
            let mut resized = false;
            for _ in 0..n {
                let x = read_u16(r)? as u32;
                let y = read_u16(r)? as u32;
                let w = read_u16(r)? as u32;
                let h = read_u16(r)? as u32;
                let enc = read_u32(r)? as i32;
                match enc {
                    RAW => {
                        let mut buf = vec![0u8; (w * h * 4) as usize];
                        r.read_exact(&mut buf)?;
                        let mut s = session.screen.lock().unwrap();
                        let sw = s.width;
                        for row in 0..h {
                            let (ty, line) = (y + row, &mut buf[(row * w * 4) as usize..((row + 1) * w * 4) as usize]);
                            if ty >= s.height || x >= sw {
                                continue;
                            }
                            let cols = w.min(sw - x);
                            for px in line.chunks_exact_mut(4) {
                                px[3] = 255;
                            }
                            let at = ((ty * sw + x) * 4) as usize;
                            s.pixels[at..at + (cols * 4) as usize].copy_from_slice(&line[..(cols * 4) as usize]);
                        }
                    }
                    COPY_RECT => {
                        let sx = read_u16(r)? as u32;
                        let sy = read_u16(r)? as u32;
                        let mut s = session.screen.lock().unwrap();
                        let sw = s.width;
                        if sx + w <= sw && x + w <= sw && sy + h <= s.height && y + h <= s.height {
                            // Through a copy: source and destination may overlap.
                            let mut tmp = vec![0u8; (w * h * 4) as usize];
                            for row in 0..h {
                                let from = (((sy + row) * sw + sx) * 4) as usize;
                                tmp[(row * w * 4) as usize..((row + 1) * w * 4) as usize]
                                    .copy_from_slice(&s.pixels[from..from + (w * 4) as usize]);
                            }
                            for row in 0..h {
                                let to = (((y + row) * sw + x) * 4) as usize;
                                s.pixels[to..to + (w * 4) as usize]
                                    .copy_from_slice(&tmp[(row * w * 4) as usize..((row + 1) * w * 4) as usize]);
                            }
                        }
                    }
                    DESKTOP_SIZE => {
                        let mut s = session.screen.lock().unwrap();
                        *s = Screen { width: w, height: h, pixels: vec![0; (w * h * 4) as usize] };
                        resized = true;
                    }
                    CURSOR => {
                        let mut px = vec![0u8; (w * h * 4) as usize];
                        r.read_exact(&mut px)?;
                        let stride = w.div_ceil(8) as usize;
                        let mut mask = vec![0u8; stride * h as usize];
                        r.read_exact(&mut mask)?;
                        for row in 0..h as usize {
                            for col in 0..w as usize {
                                let bit = mask[row * stride + col / 8] & (0x80 >> (col % 8));
                                px[(row * w as usize + col) * 4 + 3] = if bit != 0 { 255 } else { 0 };
                            }
                        }
                        *session.cursor.lock().unwrap() =
                            (w > 0 && h > 0).then_some(Cursor { width: w, height: h, hot_x: x, hot_y: y, pixels: px });
                        notify(Update::Cursor);
                    }
                    QEMU_EXT_KEY => session.ext_keys.store(true, Ordering::Relaxed),
                    other => return Err(err(format!("codificação VNC inesperada: {other}"))),
                }
            }
            let (w, h) = {
                let s = session.screen.lock().unwrap();
                (s.width, s.height)
            };
            session.request(!resized, w, h);
            if !session.frame_pending.swap(true, Ordering::AcqRel) {
                notify(Update::Frame);
            }
        }
        1 => {
            // SetColourMapEntries: not used with true colour.
            skip(r, 3)?;
            let n = read_u16(r)? as usize;
            skip(r, n * 6)?;
        }
        2 => {} // Bell
        3 => {
            skip(r, 3)?;
            let len = read_u32(r)? as usize;
            skip(r, len)?;
        }
        other => return Err(err(format!("mensagem VNC desconhecida: {other}"))),
    }
    Ok(())
}
