//! GNOME's "Reduce animation" (Settings › Accessibility › Seeing), which is
//! org.gnome.desktop.interface enable-animations turned off, read through
//! the settings portal on the session bus, which also says when it
//! changes. Other desktops' settings aren't read yet.

use futures_lite::StreamExt;
use futures_lite::stream::Boxed;
use zbus::message::Type;
use zbus::zvariant::{OwnedValue, Value};
use zbus::{Connection, MatchRule, Message, MessageStream};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SETTINGS: &str = "org.freedesktop.portal.Settings";
const INTERFACE: &str = "org.gnome.desktop.interface";
const KEY: &str = "enable-animations";

// None with no portal, or none that knows GNOME's setting.
pub async fn reduced() -> Option<bool> {
    let bus = Connection::session().await.ok()?;
    // ReadOne, or Read on portals older than version 2, which wraps the
    // value in one more variant.
    for method in ["ReadOne", "Read"] {
        let reply = bus
            .call_method(
                Some(PORTAL),
                PATH,
                Some(SETTINGS),
                method,
                &(INTERFACE, KEY),
            )
            .await;
        if let Ok(reply) = reply
            && let Ok(value) = reply.body().deserialize::<OwnedValue>()
        {
            return flag_of(&value).map(|animate| !animate);
        }
    }
    None
}

// The portal's SettingChanged for that key. None without a session bus.
pub async fn changes() -> Option<Boxed<()>> {
    let bus = Connection::session().await.ok()?;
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
        Ok((namespace, key, _)) if namespace == INTERFACE && key == KEY
    )
}

fn flag_of(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(flag) => Some(*flag),
        Value::Value(inner) => flag_of(inner),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use zbus::zvariant::Value;

    // ReadOne gives the boolean; Read, on older portals, wraps it once more.
    #[test]
    fn the_setting_reads_plain_or_wrapped() {
        assert_eq!(super::flag_of(&Value::Bool(false)), Some(false));
        let wrapped = Value::Value(Box::new(Value::Bool(true)));
        assert_eq!(super::flag_of(&wrapped), Some(true));
        assert_eq!(super::flag_of(&Value::from("true")), None);
    }
}
