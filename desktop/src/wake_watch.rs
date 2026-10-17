// Linux only: belongs in the platform module (desktop/src/platform) once
// that lands. systemd-logind says on the system bus when the machine is
// about to sleep and when it is back. kennel's timers count time the
// machine is awake, so one set for 3pm before a lid closed at 1pm would
// fire an hour late; after a wake, "continue at" (ui/resume.rs) looks at
// the clock again. Only listened to while something is armed.

use zbus::message::Type;
use zbus::{Connection, MatchRule, Message, MessageStream};

pub async fn wakes() -> zbus::Result<MessageStream> {
    let bus = Connection::system().await?;
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.login1")?
        .path("/org/freedesktop/login1")?
        .interface("org.freedesktop.login1.Manager")?
        .member("PrepareForSleep")?
        .build();
    MessageStream::for_match_rule(rule, &bus, None).await
}

// PrepareForSleep carries true on the way down and false once back up.
pub fn woke(message: &Message) -> bool {
    matches!(message.body().deserialize::<bool>(), Ok(false))
}
