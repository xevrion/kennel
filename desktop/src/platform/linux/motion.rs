//! The settings portal's org.freedesktop.appearance reduced-motion, which
//! newer portals give on any desktop that sets it, and GNOME's "Reduce
//! animation" (Settings › Accessibility › Seeing), which is
//! org.gnome.desktop.interface enable-animations turned off. Either asking
//! for less is enough. Both are read through the portal on the session bus,
//! which also says when they change.

use std::sync::OnceLock;

use futures_lite::StreamExt;
use futures_lite::stream::Boxed;
use zbus::message::Type;
use zbus::zvariant::{OwnedValue, Value};
use zbus::{Connection, MatchRule, Message, MessageStream};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SETTINGS: &str = "org.freedesktop.portal.Settings";
// The (namespace, key) of each setting.
const APPEARANCE: (&str, &str) = ("org.freedesktop.appearance", "reduced-motion");
const GNOME: (&str, &str) = ("org.gnome.desktop.interface", "enable-animations");

// One connection for the run, made the first time it is needed.
static BUS: OnceLock<Connection> = OnceLock::new();

async fn bus() -> Option<Connection> {
    if let Some(bus) = BUS.get() {
        return Some(bus.clone());
    }
    let bus = Connection::session().await.ok()?;
    Some(BUS.get_or_init(|| bus).clone())
}

// None with no portal, or none that knows either setting.
pub async fn reduced() -> Option<bool> {
    let bus = bus().await?;
    let appearance = (read(&bus, APPEARANCE).await).and_then(|v| reduces(APPEARANCE, &v));
    let gnome = (read(&bus, GNOME).await).and_then(|v| reduces(GNOME, &v));
    match (appearance, gnome) {
        (None, None) => None,
        (a, g) => Some(a.unwrap_or(false) || g.unwrap_or(false)),
    }
}

// ReadOne, or Read on portals older than version 2, which wraps the value
// in one more variant.
async fn read(bus: &Connection, (namespace, key): (&str, &str)) -> Option<OwnedValue> {
    for method in ["ReadOne", "Read"] {
        let reply = bus
            .call_method(
                Some(PORTAL),
                PATH,
                Some(SETTINGS),
                method,
                &(namespace, key),
            )
            .await;
        if let Ok(reply) = reply
            && let Ok(value) = reply.body().deserialize::<OwnedValue>()
        {
            return Some(value);
        }
    }
    None
}

// Whether a setting's value asks for less motion: reduced-motion is 1 for
// reduced and 0 for no preference, enable-animations false for reduced.
fn reduces(setting: (&str, &str), value: &Value) -> Option<bool> {
    match unwrap(value) {
        Value::U32(n) if setting == APPEARANCE => Some(*n == 1),
        Value::Bool(animate) if setting == GNOME => Some(!animate),
        _ => None,
    }
}

fn unwrap<'a>(value: &'a Value<'a>) -> &'a Value<'a> {
    match value {
        Value::Value(inner) => unwrap(inner),
        _ => value,
    }
}

// The portal's SettingChanged for either key. None without a session bus.
pub async fn changes() -> Option<Boxed<()>> {
    let bus = bus().await?;
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(PORTAL)
        .ok()?
        .path(PATH)
        .ok()?
        .interface(SETTINGS)
        .ok()?
        .member("SettingChanged")
        .ok()?
        .build();
    let signals = MessageStream::for_match_rule(rule, &bus, None).await.ok()?;
    let ours = signals.filter(|message| message.as_ref().is_ok_and(about_motion));
    Some(ours.map(|_| ()).boxed())
}

// SettingChanged carries the namespace, the key and the new value.
fn about_motion(message: &Message) -> bool {
    matches!(
        message.body().deserialize::<(String, String, OwnedValue)>(),
        Ok((namespace, key, _)) if is_motion(&namespace, &key)
    )
}

fn is_motion(namespace: &str, key: &str) -> bool {
    [APPEARANCE, GNOME].contains(&(namespace, key))
}

#[cfg(test)]
mod tests {
    use super::{APPEARANCE, GNOME, is_motion, reduces};
    use zbus::zvariant::Value;

    // ReadOne gives the value; Read, on older portals, wraps it once more.
    #[test]
    fn the_settings_read_plain_or_wrapped() {
        assert_eq!(reduces(GNOME, &Value::Bool(false)), Some(true));
        let wrapped = Value::Value(Box::new(Value::Bool(true)));
        assert_eq!(reduces(GNOME, &wrapped), Some(false));
        assert_eq!(reduces(GNOME, &Value::from("true")), None);
        assert_eq!(reduces(APPEARANCE, &Value::U32(1)), Some(true));
        assert_eq!(reduces(APPEARANCE, &Value::U32(0)), Some(false));
        let wrapped = Value::Value(Box::new(Value::U32(1)));
        assert_eq!(reduces(APPEARANCE, &wrapped), Some(true));
        // Each key's value is read as that key's own type.
        assert_eq!(reduces(APPEARANCE, &Value::Bool(false)), None);
        assert_eq!(reduces(GNOME, &Value::U32(1)), None);
    }

    #[test]
    fn a_change_to_either_key_is_heard() {
        assert!(is_motion("org.freedesktop.appearance", "reduced-motion"));
        assert!(is_motion(
            "org.gnome.desktop.interface",
            "enable-animations"
        ));
        assert!(!is_motion("org.freedesktop.appearance", "color-scheme"));
    }
}
