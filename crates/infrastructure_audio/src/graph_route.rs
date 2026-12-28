//! Classify the sink reachable from the reader's own `PipeWire` stream.

use std::collections::{HashMap, HashSet, VecDeque};

use serde_json::Value;

#[cfg(target_os = "linux")]
mod capture;
#[cfg(target_os = "linux")]
pub use capture::RouteProbe;

/// Output that receives the sound of the reader.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OutputRoute {
    /// The graph did not show where the sound goes.
    Unknown,
    /// An output without the delay of Bluetooth.
    Other,
    /// Bluetooth headphones or speakers.
    Bluetooth,
}

// Read the numeric IDs published by either JSON representation.
fn graph_id(value: &Value) -> Option<u32> {
    if let Some(number) = value.as_u64() {
        u32::try_from(number).ok()
    } else {
        value.as_str()?.parse().ok()
    }
}

// Access the PipeWire properties without interpreting external names as commands.
fn properties(object: &Value) -> &Value {
    &object["info"]["props"]
}

// Match the reader stream using the owning client's process identity.
fn reader_node(objects: &[Value], process_id: u32) -> Option<u32> {
    let clients: HashSet<_> = objects
        .iter()
        .filter(|object| object["type"] == "PipeWire:Interface:Client")
        .filter(|object| client_process(properties(object)) == Some(process_id))
        .filter_map(|object| graph_id(&object["id"]))
        .collect();
    let mut nodes = objects
        .iter()
        .filter(|object| object["type"] == "PipeWire:Interface:Node")
        .filter(|object| properties(object)["node.name"] == "blindtext")
        .filter(|object| {
            graph_id(&properties(object)["client.id"]).is_some_and(|id| clients.contains(&id))
        })
        .filter_map(|object| graph_id(&object["id"]));
    let source = nodes.next()?;
    nodes.next().is_none().then_some(source)
}

// Prefer the server's authenticated PID to the application's own claim.
fn client_process(props: &Value) -> Option<u32> {
    graph_id(
        props
            .get("pipewire.sec.pid")
            .unwrap_or(&props["application.process.id"]),
    )
}

// Follow links in the direction of audio flow.
fn link_nodes(object: &Value) -> Option<(u32, u32)> {
    if object["type"] != "PipeWire:Interface:Link"
        || matches!(object["info"]["state"].as_str(), Some("error" | "unlinked"))
    {
        return None;
    }
    let info = &object["info"];
    let props = properties(object);
    let output =
        graph_id(&info["output-node-id"]).or_else(|| graph_id(&props["link.output.node"]))?;
    let input = graph_id(&info["input-node-id"]).or_else(|| graph_id(&props["link.input.node"]))?;
    Some((output, input))
}

// Index playback sinks and their BlueZ metadata once per snapshot.
fn playback_sinks(objects: &[Value]) -> HashMap<u32, OutputRoute> {
    let bluetooth_devices: HashSet<_> = objects
        .iter()
        .filter(|object| object["type"] == "PipeWire:Interface:Device")
        .filter(|object| properties(object)["device.api"] == "bluez5")
        .filter_map(|object| graph_id(&object["id"]))
        .collect();
    let mut sinks = HashMap::new();
    for object in objects
        .iter()
        .filter(|object| object["type"] == "PipeWire:Interface:Node")
    {
        let props = properties(object);
        if props["media.class"] != "Audio/Sink" {
            continue;
        }
        let Some(id) = graph_id(&object["id"]) else {
            continue;
        };
        let bluetooth = props["device.api"] == "bluez5"
            || graph_id(&props["device.id"]).is_some_and(|id| bluetooth_devices.contains(&id));
        let route = if bluetooth {
            OutputRoute::Bluetooth
        } else {
            OutputRoute::Other
        };
        sinks.entry(id).or_insert(route);
    }
    sinks
}

// Tell whether the sound goes through a link now. One without a state is taken as active.
fn is_flowing(object: &Value) -> bool {
    object["info"]["state"]
        .as_str()
        .is_none_or(|state| state == "active")
}

// The links that carry sound tell the route. Without any, the ones that rest or that are starting do.
fn reachable_route(objects: &[Value], source: u32) -> OutputRoute {
    let sinks = playback_sinks(objects);
    let flowing = objects.iter().filter(|object| is_flowing(object));
    match route_through(flowing, &sinks, source) {
        OutputRoute::Unknown => route_through(objects.iter(), &sinks, source),
        route => route,
    }
}

// Visit each reachable node once, including paths through audio filters.
fn route_through<'a>(
    objects: impl Iterator<Item = &'a Value>,
    sinks: &HashMap<u32, OutputRoute>,
    source: u32,
) -> OutputRoute {
    let mut links = HashMap::<u32, Vec<u32>>::new();
    for (output, input) in objects.filter_map(link_nodes) {
        links.entry(output).or_default().push(input);
    }
    let mut seen = HashSet::from([source]);
    let mut pending = VecDeque::from([source]);
    let mut route = OutputRoute::Unknown;
    while let Some(node) = pending.pop_front() {
        match sinks.get(&node) {
            Some(OutputRoute::Bluetooth) => return OutputRoute::Bluetooth,
            Some(OutputRoute::Other) => route = OutputRoute::Other,
            _ => {}
        }
        for &input in links.get(&node).into_iter().flatten() {
            if seen.insert(input) {
                pending.push_back(input);
            }
        }
    }
    route
}

// Reject incomplete or malformed graph snapshots without guessing the route.
fn classify_route(data: &[u8], process_id: u32) -> OutputRoute {
    let Ok(objects) = serde_json::from_slice::<Vec<Value>>(data) else {
        return OutputRoute::Unknown;
    };
    let Some(source) = reader_node(&objects, process_id) else {
        return OutputRoute::Unknown;
    };
    reachable_route(&objects, source)
}

#[cfg(test)]
mod test_suite {
    use super::{OutputRoute, classify_route};
    use serde_json::{Value, json};

    // Represent the reader, wired sink, Bluetooth sink and its device.
    fn graph() -> Vec<Value> {
        vec![
            json!({"id": 1, "type": "PipeWire:Interface:Client", "info": {"props": {
                "pipewire.sec.pid": 123, "application.process.id": 999
            }}}),
            json!({"id": 2, "type": "PipeWire:Interface:Node", "info": {"props": {
                "client.id": "1", "node.name": "blindtext"
            }}}),
            json!({"id": 3, "type": "PipeWire:Interface:Node", "info": {"props": {
                "media.class": "Audio/Sink", "device.api": "alsa"
            }}}),
            json!({"id": 4, "type": "PipeWire:Interface:Node", "info": {"props": {
                "media.class": "Audio/Sink", "device.id": 5
            }}}),
            json!({"id": 5, "type": "PipeWire:Interface:Device", "info": {"props": {
                "device.api": "bluez5"
            }}}),
        ]
    }

    // Use the provider's link endpoint fields, as in the live graph fixture.
    fn link(output: u32, input: u32) -> Value {
        json!({"type": "PipeWire:Interface:Link", "info": {
            "output-node-id": output, "input-node-id": input, "state": "active"
        }})
    }

    // Exercise the same JSON boundary as the graph collector.
    fn classify(graph: Vec<Value>, process_id: u32) -> OutputRoute {
        classify_route(Value::Array(graph).to_string().as_bytes(), process_id)
    }

    // Do not report Bluetooth when the nearby device is not the reader's sink.
    #[test]
    fn unrelated_bluetooth_device_does_not_warn() {
        let mut objects = graph();
        objects.push(link(2, 3));
        objects.push(link(99, 4));
        assert_eq!(classify(objects, 123), OutputRoute::Other);
    }

    // Follow an actual route through a filter and ignore a cycle.
    #[test]
    fn follows_links_to_bluetooth_device() {
        let mut objects = graph();
        objects.extend([link(2, 6), link(6, 2), link(6, 4)]);
        assert_eq!(classify(objects, 123), OutputRoute::Bluetooth);
    }

    // Accept node-local BlueZ metadata and the link property representation.
    #[test]
    fn recognizes_bluetooth_node_properties() {
        let mut objects = graph();
        objects[3]["info"]["props"]["device.api"] = json!("bluez5");
        objects.remove(4);
        objects.push(
            json!({"type": "PipeWire:Interface:Link", "info": {"props": {
                "link.output.node": "2", "link.input.node": "4"
            }}}),
        );
        assert_eq!(classify(objects, 123), OutputRoute::Bluetooth);
    }

    // With a link to each output, only the one that carries the sound counts.
    #[test]
    fn a_resting_link_does_not_tell_the_route() {
        let paused = |output, input| {
            let mut link = link(output, input);
            link["info"]["state"] = json!("paused");
            link
        };
        for (links, expected) in [
            ([link(2, 3), paused(2, 4)], OutputRoute::Other),
            ([paused(2, 3), link(2, 4)], OutputRoute::Bluetooth),
            ([paused(2, 3), paused(2, 4)], OutputRoute::Bluetooth),
        ] {
            let mut objects = graph();
            objects.extend(links);
            assert_eq!(classify(objects, 123), expected);
        }
    }

    // Trust the server PID and require a unique reader stream and a reachable sink.
    #[test]
    fn unknown_or_ambiguous_route_does_not_warn() {
        let mut objects = graph();
        assert_eq!(classify(objects.clone(), 123), OutputRoute::Unknown);
        objects.push(link(2, 4));
        assert_eq!(classify(objects.clone(), 999), OutputRoute::Unknown);
        objects.push(objects[1].clone());
        assert_eq!(classify(objects, 123), OutputRoute::Unknown);
        assert_eq!(classify_route(b"broken JSON", 123), OutputRoute::Unknown);
    }

    // Failed and removed links and a microphone cannot provide a playback route.
    #[test]
    fn ignores_failed_links_and_capture_devices() {
        let mut objects = graph();
        for state in ["error", "unlinked"] {
            objects.push(json!({"type": "PipeWire:Interface:Link", "info": {
                "output-node-id": 2, "input-node-id": 4, "state": state
            }}));
        }
        objects.push(
            json!({"id": 7, "type": "PipeWire:Interface:Node", "info": {"props": {
                "media.class": "Audio/Source", "device.api": "bluez5"
            }}}),
        );
        objects.push(link(2, 7));
        assert_eq!(classify(objects, 123), OutputRoute::Unknown);
    }
}
