use super::{Reply, Sample};
use dbus::{
    Message, Path,
    arg::{PropMap, Variant},
    blocking::{BlockingSender, Connection},
    message::MatchRule,
};
use std::time::{Duration, Instant};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const REQUEST: &str = "org.freedesktop.portal.Request";

pub(super) fn pick(reply: &Reply) -> Option<Sample> {
    let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").ok()?;
    if address.is_empty() {
        return None;
    }
    let bus = Connection::new_address(&address).ok()?;
    // Subscribe before calling. The response can arrive before the method
    // returns its request path. Only accept that path and the replying owner.
    let response = MatchRule::new_signal(REQUEST, "Response");
    bus.add_match_no_cb(&response.clone().with_sender(PORTAL).match_str())
        .ok()?;
    let token = format!("pureviewer_{:032x}", fastrand::u128(..));
    let mut options = PropMap::new();
    options.insert("handle_token".into(), Variant(Box::new(token)));
    let call = Message::new_method_call(
        PORTAL,
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Screenshot",
        "PickColor",
    )
    .ok()?
    .append2("", options);
    let handle = bus
        .send_with_reply_and_block(call, Duration::from_secs(5))
        .ok()?;
    wait_for_response(reply, &bus, &handle, response)
}

fn wait_for_response(
    reply: &Reply,
    bus: &Connection,
    handle: &Message,
    response: MatchRule<'_>,
) -> Option<Sample> {
    let path: Path = handle.read1().ok()?;
    let owner = handle.sender()?;
    let response = response
        .with_strict_sender(owner.clone())
        .with_path(path.clone());
    let channel = bus.channel();
    let deadline = Instant::now() + Duration::from_secs(120);
    while reply.result.strong_count() > 0 && Instant::now() < deadline {
        while let Some(message) = channel.pop_message() {
            if response.matches(&message) {
                return Some(decode(&message));
            }
        }
        channel.read_write(Some(Duration::from_millis(150))).ok()?;
    }
    let _: Result<(), _> = bus
        .with_proxy(owner, path, Duration::from_secs(1))
        .method_call(REQUEST, "Close", ());
    None
}

fn decode(message: &Message) -> Sample {
    let Ok((code, values)) = message.read2::<u32, PropMap>() else {
        return Sample::Unavailable;
    };
    match code {
        0 => components(&values).map_or(Sample::Unavailable, Sample::srgb),
        1 => Sample::Cancelled,
        _ => Sample::Unavailable,
    }
}

fn components(values: &PropMap) -> Option<[f64; 3]> {
    let color = &values.get("color")?.0;
    if &*color.signature() != "(ddd)" {
        return None;
    }
    let mut channels = color.as_iter()?;
    Some([
        channels.next()?.as_f64()?,
        channels.next()?.as_f64()?,
        channels.next()?.as_f64()?,
    ])
}

#[test]
fn portal_response_uses_the_color_only_on_success() {
    let response = |code: u32, color: Option<(f64, f64, f64)>| {
        let mut props = PropMap::new();
        if let Some(rgb) = color {
            props.insert("color".into(), Variant(Box::new(rgb)));
        }
        let message = Message::new_signal("/example", "org.freedesktop.portal.Request", "Response")
            .unwrap()
            .append2(code, props);
        decode(&message)
    };
    let patch = Some((0.2, 0.4, 0.8));
    assert!(matches!(response(0, patch), Sample::Picked([51, 102, 204])));
    assert!(matches!(response(1, patch), Sample::Cancelled));
    assert!(matches!(response(2, patch), Sample::Unavailable));
    assert!(matches!(response(0, None), Sample::Unavailable));
}
