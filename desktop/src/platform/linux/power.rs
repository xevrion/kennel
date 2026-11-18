//! Sleep, through systemd-logind on the D-Bus system bus: an inhibitor lock
//! that keeps the machine from suspending while an agent works
//! (https://systemd.io/INHIBITOR_LOCKS/), and the signal it sends when the
//! machine wakes.
//!
//! logind hands back a file descriptor, and the lock lasts exactly as long
//! as that stays open: dropping it lets the machine sleep again, and so does
//! kennel exiting or crashing. Only "sleep" is inhibited, so the screen still
//! locks and blanks; closing the lid still suspends on most setups, since
//! logind's LidSwitchIgnoreInhibited defaults to yes.

use std::sync::OnceLock;

use futures_lite::StreamExt;
use futures_lite::stream::Boxed;
use zbus::message::Type;
use zbus::zvariant::OwnedFd;
use zbus::{Connection, MatchRule, Message, MessageStream};

const LOGIND: &str = "org.freedesktop.login1";
const PATH: &str = "/org/freedesktop/login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";

pub type Lock = OwnedFd;
pub type Error = zbus::Error;

// One system bus connection for the whole run, made on the first ask: each
// work cycle asks again, and a connection costs a socket and a thread.
static BUS: OnceLock<Connection> = OnceLock::new();

async fn system_bus() -> zbus::Result<Connection> {
    if let Some(bus) = BUS.get() {
        return Ok(bus.clone());
    }
    let bus = Connection::system().await?;
    Ok(BUS.get_or_init(|| bus).clone())
}

// Asks logind for a lock that blocks suspend until the descriptor closes.
// "block" and not "delay": a delay lock only holds sleep off for a few
// seconds, which helps an app save its state, not an agent finish its work.
//
// The descriptor arrives without close-on-exec (zbus receives it with plain
// recvmsg), so until `reply` drops at the end of this function a tab
// spawned on another thread could inherit it and hold the lock for as long
// as it lives. The copy kept here is made with F_DUPFD_CLOEXEC. The window
// is short, and closing it fully is the PTY spawn's job: closing every
// descriptor above stderr in the child (for the platform port).
pub async fn inhibit() -> Result<Lock, Error> {
    let bus = system_bus().await?;
    let reply = bus
        .call_method(
            Some(LOGIND),
            PATH,
            Some(MANAGER),
            "Inhibit",
            &("sleep", "kennel", "Agents are working", "block"),
        )
        .await?;
    // The lock is tied to the descriptor, not to the connection.
    reply.body().deserialize::<OwnedFd>()
}

// No system bus, or no logind on it (a distribution without systemd, a
// container): asking again would only fail again.
pub fn hopeless(err: &Error) -> bool {
    const GONE: [&str; 2] = [
        "org.freedesktop.DBus.Error.ServiceUnknown",
        "org.freedesktop.DBus.Error.NameHasNoOwner",
    ];
    match err {
        zbus::Error::InputOutput(_)
        | zbus::Error::Address(_)
        | zbus::Error::Handshake(_)
        | zbus::Error::Connection(..)
        | zbus::Error::Unsupported => true,
        zbus::Error::MethodError(name, _, _) => GONE.contains(&name.as_str()),
        zbus::Error::FDO(err) => matches!(
            **err,
            zbus::fdo::Error::ServiceUnknown(_) | zbus::fdo::Error::NameHasNoOwner(_)
        ),
        _ => false,
    }
}

// logind says on the system bus when the machine is about to sleep and when
// it is back, in PrepareForSleep. None without a system bus.
pub async fn wakes() -> Option<Boxed<()>> {
    let bus = Connection::system().await.ok()?;
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(LOGIND)
        .ok()?
        .path(PATH)
        .ok()?
        .interface(MANAGER)
        .ok()?
        .member("PrepareForSleep")
        .ok()?
        .build();
    let signals = MessageStream::for_match_rule(rule, &bus, None).await.ok()?;
    let woke = signals.filter(|message| message.as_ref().is_ok_and(woke));
    Some(woke.map(|_| ()).boxed())
}

// Whether the screen is locked, as logind's LockedHint for this session
// says. Screen lockers that tell logind set it (GNOME's and KDE's do); one
// that doesn't leaves it false. None when logind can't be asked.
pub async fn locked() -> Option<bool> {
    let bus = system_bus().await.ok()?;
    let reply = bus
        .call_method(
            Some(LOGIND),
            // The caller's own session, or the user's display session.
            "/org/freedesktop/login1/session/auto",
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &("org.freedesktop.login1.Session", "LockedHint"),
        )
        .await
        .ok()?;
    let value: zbus::zvariant::OwnedValue = reply.body().deserialize().ok()?;
    bool::try_from(value).ok()
}

// How long since the last key or pointer input in any app. Not read here
// yet, so being away is only the time without a key or a click in kennel.
pub async fn idle() -> Option<std::time::Duration> {
    None
}

// PrepareForSleep carries true on the way down and false once back up.
fn woke(message: &Message) -> bool {
    matches!(message.body().deserialize::<bool>(), Ok(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_service_or_bus_is_hopeless_and_a_refusal_is_not() {
        let io = std::io::Error::from(std::io::ErrorKind::NotFound);
        assert!(hopeless(&zbus::Error::InputOutput(io.into())));
        let gone = zbus::fdo::Error::ServiceUnknown("logind".into());
        assert!(hopeless(&zbus::Error::FDO(Box::new(gone))));
        let denied = zbus::fdo::Error::AccessDenied("polkit".into());
        assert!(!hopeless(&zbus::Error::FDO(Box::new(denied))));
    }
}
