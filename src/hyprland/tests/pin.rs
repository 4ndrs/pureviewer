use super::*;

const CLIENT: &str = r#"{"pid":42,"address":"0xab","mapped":true,"xwayland":false,"floating":true,"fullscreen":0,"stableId":"180000af","pinned":false,"visible":true}"#;
const VERSION: &str = r#"{"version":"0.57.2"}"#;

fn respond(listener: &UnixListener, expected: &str, answer: &str) {
    let mut stream = accept(listener);
    stream
        .set_read_timeout(Some(Duration::from_secs(1)))
        .unwrap();
    let mut request = vec![0; expected.len()];
    stream.read_exact(&mut request).unwrap();
    assert_eq!(String::from_utf8_lossy(&request), expected);
    stream.write_all(answer.as_bytes()).unwrap();
}

struct Compositor {
    _dir: tempfile::TempDir,
    events: UnixStream,
    commands: UnixListener,
    viewer: Tiling,
}

impl Compositor {
    fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let events = UnixListener::bind(dir.path().join(".socket2.sock")).unwrap();
        let commands = UnixListener::bind(dir.path().join(".socket.sock")).unwrap();
        let viewer = Tiling::observe(dir.path().to_owned(), 42, Context::default());
        let events = accept(&events);
        Self {
            _dir: dir,
            events,
            commands,
            viewer,
        }
    }
}

#[test]
fn pin_and_unpin_only_the_selected_viewer_and_wait_for_confirmation() {
    let server = Compositor::start();
    let viewer = &server.viewer;
    let commands = &server.commands;
    let off = format!(
        "[{},{}]",
        CLIENT
            .replace("42", "41")
            .replace("0xab", "0xcd")
            .replace("af", "bf"),
        CLIENT
    );
    let on = off.replace(
        r#""stableId":"180000af","pinned":false"#,
        r#""stableId":"180000af","pinned":true"#,
    );
    reply(commands, &off);
    respond(commands, "j/version", VERSION);
    for (before, after, action, checked) in
        [(&off, &on, "enable", false), (&on, &off, "disable", true)]
    {
        wait_for(|| viewer.pin().is_some_and(|pin| pin.checked == checked));
        viewer.toggle_pin(viewer.pin().unwrap());
        reply(commands, before);
        respond(
            commands,
            &format!(
                r#"/dispatch hl.dsp.window.pin({{window="stableid:180000af",action="{action}"}})"#
            ),
            "ok",
        );
        let mut confirm = client_query(commands);
        assert!(viewer.pin().is_none());
        confirm.write_all(after.as_bytes()).unwrap();
    }
    wait_for(|| viewer.pin().is_some_and(|pin| !pin.checked));
    drop(server.events);
    wait_for(|| viewer.pin().is_none());
}

#[test]
fn external_pin_layout_and_fullscreen_events_refresh_from_a_snapshot() {
    let mut server = Compositor::start();
    let commands = &server.commands;
    let viewer = &server.viewer;
    let off = format!("[{CLIENT}]");
    let on = off.replace(r#""pinned":false"#, r#""pinned":true"#);
    reply(commands, &off);
    respond(commands, "j/version", VERSION);
    wait_for(|| viewer.pin().is_some_and(|p| !p.checked));
    for (event, snapshot, layout, checked) in [
        ("pin>>ab,1", on.clone(), Layout::Floating, Some(true)),
        (
            "fullscreen>>1",
            off.replace("fullscreen\":0", "fullscreen\":2"),
            Layout::MaximizedOrFullscreen,
            None,
        ),
        ("fullscreen>>0", on, Layout::Floating, Some(true)),
        ("pin>>ab,0", off.clone(), Layout::Floating, Some(false)),
        (
            "changefloatingmode>>ab,0",
            off.replace("floating\":true", "floating\":false"),
            Layout::Tiled,
            None,
        ),
        (
            "changefloatingmode>>ab,1",
            off,
            Layout::Floating,
            Some(false),
        ),
    ] {
        writeln!(server.events, "{event}").unwrap();
        let mut query = client_query(commands);
        assert!(viewer.pin().is_none());
        query.write_all(snapshot.as_bytes()).unwrap();
        drop(query);
        wait_for(|| viewer.layout() == layout && viewer.pin().map(|p| p.checked) == checked);
    }
}

#[test]
fn unknown_support_or_ambiguous_malformed_or_missing_identity_never_offers_pin() {
    let server = Compositor::start();
    reply(&server.commands, &format!("[{CLIENT}]"));
    respond(&server.commands, "j/version", r#"{"version":"0.58.0"}"#);
    wait_for(|| server.viewer.layout() == Layout::Floating);
    assert!(server.viewer.pin().is_none());

    let mut server = Compositor::start();
    let commands = &server.commands;
    reply(commands, &format!("[{CLIENT}]"));
    respond(commands, "j/version", VERSION);
    wait_for(|| server.viewer.pin().is_some());
    let other = CLIENT.replace("42", "41").replace("0xab", "0xcd");
    for invalid in [
        format!("{other},{CLIENT}"),
        CLIENT.replace("180000af", "0"),
        CLIENT.replace("180000af", "+180000af"),
        CLIENT.replace("180000af", "0180000af"),
        CLIENT.replace("180000af", "af)"),
        CLIENT.replace("180000af", "10000000000000000"),
        CLIENT.replace("pinned", "missing"),
        CLIENT.replace("stableId", "missing"),
    ] {
        server.events.write_all(b"fullscreen>>0\n").unwrap();
        reply(commands, &format!("[{invalid}]"));
        wait_for(|| server.viewer.layout() == Layout::Floating);
        assert!(server.viewer.pin().is_none(), "{invalid}");
    }
}

fn start_request() -> Compositor {
    let server = Compositor::start();
    reply(&server.commands, &format!("[{CLIENT}]"));
    respond(&server.commands, "j/version", VERSION);
    wait_for(|| server.viewer.pin().is_some());
    server.viewer.toggle_pin(server.viewer.pin().unwrap());
    server
}

#[test]
fn rechecks_before_dispatch_and_rejects_stale_confirmation_or_failure() {
    let command = r#"/dispatch hl.dsp.window.pin({window="stableid:180000af",action="enable"})"#;
    let changed = CLIENT
        .replace("180000af", "180000bf")
        .replace("pinned\":false", "pinned\":true");
    let server = start_request();
    reply(&server.commands, &format!("[{changed}]"));
    wait_for(|| {
        server
            .viewer
            .pin()
            .is_some_and(|p| p.stable_id == 0x180000bf)
    });
    for (response, confirm) in [
        ("ok", Some(&*changed)),
        ("ok", Some(CLIENT)),
        ("error", None),
    ] {
        let server = start_request();
        reply(&server.commands, &format!("[{CLIENT}]"));
        respond(&server.commands, command, response);
        if let Some(client) = confirm {
            reply(&server.commands, &format!("[{client}]"));
        }
        wait_for(|| server.viewer.layout() == Layout::Unknown || server.viewer.pin().is_some());
        assert!(server.viewer.pin().is_none());
    }
}

#[test]
fn disconnect_during_preflight_cannot_execute_an_old_request() {
    for queued in [false, true] {
        let mut server = start_request();
        let mut query = client_query(&server.commands);
        if queued {
            server.events.write_all(b"closewindow>>ab\n").unwrap();
        }
        drop(server.events);
        write!(query, "[{CLIENT}]").unwrap();
        drop(query);
        wait_for(|| server.viewer.layout() == Layout::Unknown);
        server.commands.set_nonblocking(true).unwrap();
        assert_eq!(
            server.commands.accept().unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
    }
}

#[test]
fn reconnect_discards_queued_pin_actions_but_keeps_observing_layout() {
    let dir = tempfile::tempdir().unwrap();
    let events = UnixListener::bind(dir.path().join(".socket2.sock")).unwrap();
    let commands = UnixListener::bind(dir.path().join(".socket.sock")).unwrap();
    let viewer = Tiling::observe(dir.path().to_owned(), 42, Context::default());
    let first = accept(&events);
    reply(&commands, &format!("[{CLIENT}]"));
    respond(&commands, "j/version", VERSION);
    wait_for(|| viewer.pin().is_some());
    let startup_retry = client_query(&commands);
    viewer.toggle_pin(viewer.pin().unwrap());
    drop(first);
    drop(startup_retry);
    let _next = accept(&events);
    reply(&commands, &format!("[{CLIENT}]"));
    respond(&commands, "j/version", VERSION);
    wait_for(|| viewer.pin().is_some_and(|p| !p.checked));
}

#[test]
fn moving_out_of_view_before_dispatch_cancels_the_action() {
    let server = start_request();
    let hidden = CLIENT.replace("visible\":true", "visible\":false");
    reply(&server.commands, &format!("[{hidden}]"));
    wait_for(|| server.viewer.pin().is_some() || server.viewer.layout() == Layout::Unknown);
    assert_eq!(server.viewer.layout(), Layout::Floating);
    server.commands.set_nonblocking(true).unwrap();
    assert_eq!(
        server.commands.accept().unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
}

#[test]
fn version_probe_does_not_delay_layout_and_a_missing_response_can_recover() {
    let server = Compositor::start();
    let commands = &server.commands;
    reply(commands, &format!("[{CLIENT}]"));
    let probe = accept(commands);
    assert_eq!(server.viewer.layout(), Layout::Floating);
    assert!(server.viewer.pin().is_none());
    drop(probe);
    reply(commands, &format!("[{CLIENT}]"));
    respond(commands, "j/version", VERSION);
    wait_for(|| server.viewer.pin().is_some());
}

#[test]
fn first_version_probe_after_startup_can_recover_at_the_next_layout_refresh() {
    let mut server = Compositor::start();
    let commands = &server.commands;
    let tiled = CLIENT.replace("floating\":true", "floating\":false");
    // Stay tiled through the one-time startup reconciliation.
    for _ in 0..2 {
        reply(commands, &format!("[{tiled}]"));
    }
    server
        .events
        .write_all(b"changefloatingmode>>ab,1\n")
        .unwrap();
    reply(commands, &format!("[{CLIENT}]"));
    respond(commands, "j/version", "");
    assert!(server.viewer.pin().is_none());

    server.events.write_all(b"fullscreen>>0\n").unwrap();
    reply(commands, &format!("[{CLIENT}]"));
    respond(commands, "j/version", VERSION);
    wait_for(|| server.viewer.pin().is_some());
}

#[test]
fn gallery_menu_only_dispatches_a_confirmed_hyprland_action() {
    use crate::{ViewerConfig, memory, session::Session, test_ui::TestContext};
    use eframe::egui::{self, Event, Key};
    let ctx = Context::default();
    let mut viewer = ViewerConfig {
        store: None,
        budget: memory::Budget::new(4 << 20),
        prefetch: [0; 2],
        alpha: false,
    }
    .viewer(&ctx, ViewportId::ROOT);
    viewer.gallery.visible = true;
    viewer.session = Ok(Some(Session::single_file("tests/images/red.png".into())));
    let frame = |v: &mut crate::Viewer, events| {
        ctx.test_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(350., 300.),
                )),
                events,
                ..Default::default()
            },
            |ui| v.draw(ui, None),
        )
    };
    let key = |key| Event::Key {
        key,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
        physical_key: None,
    };
    let menu = |v: &mut crate::Viewer| {
        frame(
            v,
            vec![Event::PointerButton {
                pos: egui::pos2(40., 40.),
                pressed: true,
                button: egui::PointerButton::Secondary,
                modifiers: Default::default(),
            }],
        );
        let out = frame(v, vec![]);
        let shows = |label| {
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == label))
        };
        assert!(shows("Sort by"));
        assert!(!shows("Always on Top"));
        assert!(!shows("Pin Across Workspaces"));
        assert!(shows("Options"));
        let mut keys = vec![key(Key::ArrowUp); 4];
        keys.push(key(Key::ArrowRight));
        frame(v, keys);
        let sub = frame(v, vec![]);
        let bounds = |label| {
            sub.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    assert!(!t.galley.elided, "{label}");
                    assert!(t.galley.rows.len() <= 2, "{label} split mid-word");
                    let rect = t.visual_bounding_rect();
                    assert!(
                        s.clip_rect.contains_rect(rect),
                        "{label} clipped {rect:?} in {:?}",
                        s.clip_rect
                    );
                    Some(rect)
                }
                _ => None,
            })
        };
        assert!(bounds("Live Updates").is_some());
        let name = bounds("Pin Across Workspaces")?;
        let hint = bounds("Shift+T").unwrap();
        assert!(!name.intersects(hint));
        assert!(bounds("Remember Recent Images").is_some());
        // Narrow menus stack the shortcut below the label. The checkmark
        // stays centered on the whole row.
        Some(name.union(hint).center())
    };
    assert!(menu(&mut viewer).is_none());
    frame(&mut viewer, vec![key(Key::Escape)]);
    frame(&mut viewer, vec![key(Key::Escape)]);
    let server = Compositor::start();
    reply(&server.commands, &format!("[{CLIENT}]"));
    respond(&server.commands, "j/version", VERSION);
    wait_for(|| server.viewer.pin().is_some());
    viewer.tiling = server.viewer;
    assert!(menu(&mut viewer).is_some());
    frame(&mut viewer, vec![key(Key::ArrowDown)]);
    frame(&mut viewer, vec![key(Key::ArrowDown)]);
    let out = frame(&mut viewer, vec![key(Key::Enter)]);
    assert!(
        !out.viewport_output[&ViewportId::ROOT]
            .commands
            .iter()
            .any(|cmd| matches!(
                cmd,
                egui::ViewportCommand::WindowLevel(_) | egui::ViewportCommand::Focus
            ))
    );
    reply(&server.commands, &format!("[{CLIENT}]"));
    respond(
        &server.commands,
        r#"/dispatch hl.dsp.window.pin({window="stableid:180000af",action="enable"})"#,
        "ok",
    );
    reply(
        &server.commands,
        &format!("[{}]", CLIENT.replace("pinned\":false", "pinned\":true")),
    );
    wait_for(|| viewer.tiling.pin().is_some_and(|p| p.checked));
    let pos = menu(&mut viewer).unwrap();
    let checkmark = |out: &egui::FullOutput| {
        out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Path(path)
            if path.points.len() == 3 && path.points.iter().all(|p| p.x < pos.x && (p.y-pos.y).abs() < 9.)))
    };
    assert!(checkmark(&frame(&mut viewer, vec![])));
    frame(&mut viewer, vec![Event::PointerMoved(pos)]);
    let out = frame(
        &mut viewer,
        [true, false]
            .map(|pressed| Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            })
            .to_vec(),
    );
    // The disabling click must not show an unconfirmed unchecked row.
    assert!(
        checkmark(&out)
            || !out.shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::Text(t) if t.galley.text() == "Pin Across Workspaces"))
    );
    let on = format!("[{}]", CLIENT.replace("pinned\":false", "pinned\":true"));
    reply(&server.commands, &on);
    respond(
        &server.commands,
        r#"/dispatch hl.dsp.window.pin({window="stableid:180000af",action="disable"})"#,
        "ok",
    );
    reply(&server.commands, &format!("[{CLIENT}]"));
    wait_for(|| viewer.tiling.pin().is_some_and(|p| !p.checked));

    // The shortcut uses the same explicit target, preflight and confirmation.
    frame(
        &mut viewer,
        vec![Event::Key {
            key: Key::T,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::SHIFT,
            physical_key: None,
        }],
    );
    reply(&server.commands, &format!("[{CLIENT}]"));
    respond(
        &server.commands,
        r#"/dispatch hl.dsp.window.pin({window="stableid:180000af",action="enable"})"#,
        "ok",
    );
    reply(&server.commands, &on);
    wait_for(|| viewer.tiling.pin().is_some_and(|p| p.checked));
}

#[test]
fn fullscreen_rechecks_leave_the_open_menu_in_place_and_cancel_stale_pin_input() {
    use crate::{ViewerConfig, memory, test_ui::TestContext};
    use eframe::egui::{self, Event, Key, PointerButton};
    let ctx = Context::default();
    let mut viewer = ViewerConfig {
        store: None,
        budget: memory::Budget::new(4 << 20),
        prefetch: [0; 2],
        alpha: false,
    }
    .viewer(&ctx, ViewportId::ROOT);
    let mut server = Compositor::start();
    reply(&server.commands, &format!("[{CLIENT}]"));
    respond(&server.commands, "j/version", VERSION);
    wait_for(|| server.viewer.pin().is_some());
    viewer.tiling = server.viewer;
    let frame = |v: &mut crate::Viewer, events| {
        ctx.test_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| v.draw(ui, None),
        )
    };
    let button = |pos, button, pressed| Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Default::default(),
    };
    let key = |key| Event::Key {
        key,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
        physical_key: None,
    };
    let label = |frame: &egui::FullOutput, text| {
        frame
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == text => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing {text}"))
    };
    let pos = egui::pos2(40., 40.);
    frame(
        &mut viewer,
        [true, false]
            .map(|pressed| button(pos, PointerButton::Secondary, pressed))
            .to_vec(),
    );
    frame(&mut viewer, vec![key(Key::ArrowDown), key(Key::ArrowRight)]);
    let opened = frame(&mut viewer, vec![]);
    let pin = label(&opened, "Pin Across Workspaces");
    assert!(pin.y < label(&opened, "Remember Recent Images").y);
    let close = label(&opened, "Close");
    frame(&mut viewer, vec![Event::PointerMoved(pin)]);
    frame(&mut viewer, vec![button(pin, PointerButton::Primary, true)]);

    // Another app enters fullscreen during the press. The old click
    // must not land on Close or toggle a newly reconfirmed pin.
    server.events.write_all(b"fullscreen>>1\n").unwrap();
    let mut pending = client_query(&server.commands);
    let uncertain = frame(&mut viewer, vec![]);
    assert_eq!(label(&uncertain, "Pin Across Workspaces"), pin);
    assert_eq!(label(&uncertain, "Close"), close);
    write!(pending, "[{CLIENT}]").unwrap();
    drop(pending);
    wait_for(|| viewer.tiling.pin().is_some());
    frame(&mut viewer, vec![]);
    frame(
        &mut viewer,
        vec![button(pin, PointerButton::Primary, false)],
    );
    assert_eq!(label(&frame(&mut viewer, vec![]), "Close"), close);

    // Reopen with the keyboard. Pin follows Live Updates.
    frame(&mut viewer, vec![key(Key::ArrowLeft)]);
    frame(&mut viewer, vec![key(Key::ArrowRight)]);
    frame(&mut viewer, vec![key(Key::ArrowDown)]);
    // While the next query is pending, Enter on the pin row does
    // nothing. Navigation and activation of unrelated rows still work.
    server.events.write_all(b"fullscreen>>0\n").unwrap();
    let _pending = client_query(&server.commands);
    frame(&mut viewer, vec![key(Key::Enter)]);
    assert_eq!(
        label(&frame(&mut viewer, vec![]), "Pin Across Workspaces"),
        pin
    );
    frame(&mut viewer, vec![key(Key::ArrowLeft)]);
    let out = frame(
        &mut viewer,
        vec![key(Key::ArrowUp), key(Key::ArrowUp), key(Key::Enter)],
    );
    assert!(
        out.viewport_output[&ViewportId::ROOT]
            .commands
            .contains(&egui::ViewportCommand::Close)
    );
}
