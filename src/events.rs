//! libvirt events (VM and network lifecycle, device hot-plug) as an iced
//! subscription, so the UI reacts at once instead of on the next poll.
//!
//! The `virt` crate has no safe wrapper for event callbacks, so they are
//! registered through `virt::sys`. A dedicated thread owns its own
//! connection and runs libvirt's default event loop; callbacks only push a
//! value into a channel.

use std::ffi::{c_char, c_int, c_void};
use std::time::Duration;

use iced::futures::channel::mpsc::{UnboundedSender, unbounded};
use iced::futures::{SinkExt, Stream, StreamExt};
use virt::connect::Connect;
use virt::sys;


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Domain,
    Network,
}

/// Must run before any connection is opened.
pub fn init() {
    // Errors reach the UI through results; don't also print them.
    virt::error::clear_error_callback();
    let _ = virt::event::event_register_default_impl();
}

pub fn stream() -> impl Stream<Item = Event> {
    iced::stream::channel(32, async |mut out| {
        let (tx, mut rx) = unbounded();
        std::thread::Builder::new()
            .name("libvirt-events".into())
            .spawn(move || run(tx))
            .expect("spawn the libvirt event thread");
        while let Some(ev) = rx.next().await {
            if out.send(ev).await.is_err() {
                break;
            }
        }
    })
}

type Tx = UnboundedSender<Event>;

fn send(opaque: *mut c_void, ev: Event) {
    // SAFETY: `opaque` is the leaked `Tx` passed at registration, alive for
    // the whole program.
    let tx = unsafe { &*(opaque as *const Tx) };
    let _ = tx.unbounded_send(ev);
}

unsafe extern "C" fn on_domain_lifecycle(
    _: sys::virConnectPtr,
    _: sys::virDomainPtr,
    _event: c_int,
    _detail: c_int,
    opaque: *mut c_void,
) -> c_int {
    send(opaque, Event::Domain);
    0
}

unsafe extern "C" fn on_device(_: sys::virConnectPtr, _: sys::virDomainPtr, _alias: *const c_char, opaque: *mut c_void) {
    send(opaque, Event::Domain);
}

unsafe extern "C" fn on_network_lifecycle(
    _: sys::virConnectPtr,
    _: sys::virNetworkPtr,
    _event: c_int,
    _detail: c_int,
    opaque: *mut c_void,
) {
    send(opaque, Event::Network);
}

/// The event thread: connect, register, pump events; reconnect on loss.
fn run(tx: Tx) {
    // Callbacks may fire for as long as the program lives.
    let opaque = Box::into_raw(Box::new(tx.clone())) as *mut c_void;
    // A 1 s tick wakes the loop, so a switch of connection is noticed soon.
    let _ = virt::event::event_add_timeout(1000, |_, _| {}, std::ptr::null_mut());
    loop {
        let uri = crate::backend::uri();
        if let Ok(conn) = Connect::open(Some(&uri)) {
            // Keepalive makes a dead libvirtd wake the loop up.
            let _ = conn.set_keep_alive(5, 3);
            if register(&conn, opaque) {
                // Catch up on anything missed while disconnected.
                let _ = tx.unbounded_send(Event::Domain);
                let _ = tx.unbounded_send(Event::Network);
                while conn.is_alive().unwrap_or(false) && crate::backend::uri() == uri {
                    if virt::event::event_run_default_impl().is_err() {
                        break;
                    }
                }
            }
        }
        if tx.is_closed() {
            return;
        }
        if crate::backend::uri() == uri {
            std::thread::sleep(Duration::from_secs(3));
        }
    }
}

fn register(conn: &Connect, opaque: *mut c_void) -> bool {
    // SAFETY: libvirt calls each callback with the signature matching its
    // event ID; the generic type is only how the C API passes them around.
    unsafe {
        let c = conn.as_ptr();
        let domain = |id: sys::virDomainEventID, cb: *const ()| {
            sys::virConnectDomainEventRegisterAny(
                c,
                std::ptr::null_mut(),
                id as c_int,
                Some(std::mem::transmute::<*const (), unsafe extern "C" fn(sys::virConnectPtr, sys::virDomainPtr, *mut c_void)>(cb)),
                opaque,
                None,
            ) >= 0
        };
        let ok = domain(sys::VIR_DOMAIN_EVENT_ID_LIFECYCLE, on_domain_lifecycle as *const ());
        domain(sys::VIR_DOMAIN_EVENT_ID_DEVICE_ADDED, on_device as *const ());
        domain(sys::VIR_DOMAIN_EVENT_ID_DEVICE_REMOVED, on_device as *const ());
        sys::virConnectNetworkEventRegisterAny(
            c,
            std::ptr::null_mut(),
            sys::VIR_NETWORK_EVENT_ID_LIFECYCLE as c_int,
            Some(std::mem::transmute::<*const (), unsafe extern "C" fn(sys::virConnectPtr, sys::virNetworkPtr, *mut c_void)>(
                on_network_lifecycle as *const (),
            )),
            opaque,
            None,
        );
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::with_conn;

    /// cargo test -- --ignored events_on_libvirt
    #[test]
    #[ignore]
    fn events_on_libvirt() {
        init();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            iced::futures::executor::block_on(async {
                let mut s = std::pin::pin!(stream());
                while let Some(ev) = s.next().await {
                    let _ = tx.send(ev);
                }
            })
        });
        // The first events are the catch-up ones sent on connect.
        let first = rx.recv_timeout(Duration::from_secs(5)).expect("conectou");
        assert!(matches!(first, Event::Domain | Event::Network));
        std::thread::sleep(Duration::from_millis(300));
        while rx.try_recv().is_ok() {}

        let xml = "<domain type='kvm'><name>casulo-teste-eventos</name><memory unit='MiB'>128</memory>\
                   <vcpu>1</vcpu><os><type arch='x86_64' machine='q35'>hvm</type></os><devices/></domain>";
        let uuid = with_conn(|c| c.define_domain_xml(xml)?.uuid_string()).unwrap();
        let got = rx.recv_timeout(Duration::from_secs(5));
        let _ = with_conn(|c| c.lookup_domain_by_uuid_string(&uuid)?.undefine());
        assert_eq!(got, Ok(Event::Domain));

        crate::network::create("casulo-teste-ev", "10.251.251.0/24", false).unwrap();
        // Late domain events may still be queued: wait for a network one.
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let mut seen = false;
        while let Ok(ev) = rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())) {
            if ev == Event::Network {
                seen = true;
                break;
            }
        }
        let _ = crate::network::perform("casulo-teste-ev", crate::network::NetAction::Delete);
        assert!(seen, "sem evento de rede");
    }
}
