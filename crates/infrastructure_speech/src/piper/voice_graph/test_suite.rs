//! Splits small graphs written here, with the shape of a Piper voice.

use super::numbers::{
    GRAPH_INPUT, GRAPH_NODE, GRAPH_OUTPUT, GRAPH_TENSOR, MODEL_GRAPH, MODEL_IR, NODE_INPUT,
    NODE_NAME, NODE_OPERATION, NODE_OUTPUT, TENSOR_DIMENSION, TENSOR_NAME, TENSOR_PLACE,
    VALUE_NAME,
};
use super::wire::{put_bytes, put_integer};
use super::{ErrorVoiceGraph, Graph, split_voice};

type NodeText<'a> = (&'a str, &'a str, &'a [&'a str], &'a str);

// The operations of a voice of several speakers, with one that nobody uses.
const NODES: [NodeText<'static>; 7] = [
    ("/enc", "Add", &["input", "input_lengths"], "hidden"),
    ("/emb", "Gather", &["emb.weight", "sid"], "speaker"),
    ("/unused", "Add", &["hidden", "hidden"], "nothing"),
    ("/flow", "Mul", &["hidden", "scales", "speaker"], "latent"),
    (
        "/dec/conv_pre/Conv",
        "Conv",
        &["latent", "dec.conv_pre.weight"],
        "wide",
    ),
    ("/dec/cond/Conv", "Conv", &["wide", "speaker"], "mixed"),
    ("/dec/Tanh", "Tanh", &["mixed"], "output"),
];

// Write a voice with these operations and this width of the latent.
fn voice(nodes: &[NodeText<'_>], channels: u64, version: u64) -> Vec<u8> {
    let mut graph = Vec::new();
    for (name, operation, inputs, output) in nodes {
        let mut node = Vec::new();
        for input in *inputs {
            put_bytes(&mut node, NODE_INPUT, input.as_bytes());
        }
        put_bytes(&mut node, NODE_OUTPUT, output.as_bytes());
        put_bytes(&mut node, NODE_NAME, name.as_bytes());
        put_bytes(&mut node, NODE_OPERATION, operation.as_bytes());
        put_bytes(&mut graph, GRAPH_NODE, &node);
    }
    for name in ["emb.weight", "dec.conv_pre.weight"] {
        let mut tensor = Vec::new();
        for size in [512, channels, 7] {
            put_integer(&mut tensor, TENSOR_DIMENSION, size);
        }
        put_bytes(&mut tensor, TENSOR_NAME, name.as_bytes());
        put_bytes(&mut graph, GRAPH_TENSOR, &tensor);
    }
    let ends = ["input", "input_lengths", "scales", "sid"].map(|name| (GRAPH_INPUT, name));
    for (field, name) in ends.into_iter().chain([(GRAPH_OUTPUT, "output")]) {
        let mut value = Vec::new();
        put_bytes(&mut value, VALUE_NAME, name.as_bytes());
        put_bytes(&mut graph, field, &value);
    }
    let mut file = Vec::new();
    put_integer(&mut file, MODEL_IR, version);
    put_bytes(&mut file, MODEL_GRAPH, &graph);
    file
}

// What a part has: its operations, its tensors, its inputs and its outputs.
fn contents(file: &[u8]) -> [Vec<&str>; 4] {
    let graph = Graph::read(file).unwrap_or_else(|error| panic!("{error}"));
    [
        graph.nodes.iter().map(|node| node.outputs[0]).collect(),
        graph.tensors.keys().copied().collect(),
        graph.inputs.iter().map(|(name, _)| *name).collect(),
        graph.outputs.iter().map(|(name, _)| *name).collect(),
    ]
}

// Each part has only what it uses, and the speaker is inside both.
#[test]
fn a_voice_is_split_at_the_latent() {
    let parts = split_voice(&voice(&NODES, 192, 8), 1).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(
        contents(&parts.encoder),
        [
            vec!["hidden", "speaker", "latent", "z"],
            vec!["emb.weight", "sid"],
            vec!["input", "input_lengths", "scales"],
            vec!["z"],
        ]
    );
    assert_eq!(
        contents(&parts.decoder),
        [
            vec!["latent", "speaker", "wide", "mixed", "output"],
            vec!["dec.conv_pre.weight", "emb.weight", "sid"],
            vec!["z"],
            vec!["output"],
        ]
    );
}

// Another width, an old format or a decoder that needs the phonemes is not a voice to split.
#[test]
fn other_graphs_are_refused() {
    let mut mixed = NODES;
    mixed[5].2 = &["wide", "hidden"];
    let mut taken = NODES;
    taken[2].3 = "z";
    for file in [
        voice(&NODES, 96, 8),
        voice(&NODES, 192, 3),
        voice(&NODES[..4], 192, 8),
        voice(&mixed, 192, 8),
        voice(&taken, 192, 8),
    ] {
        assert_eq!(
            split_voice(&file, 0).err(),
            Some(ErrorVoiceGraph::Unsupported)
        );
    }
}

// A file cut at any byte, or whose numbers are in another file, is refused without a panic.
#[test]
fn a_cut_file_is_refused() {
    let whole = voice(&NODES, 192, 8);
    for length in 0..whole.len() {
        assert!(split_voice(&whole[..length], 0).is_err(), "{length}");
    }
    let mut tensor = Vec::new();
    put_bytes(&mut tensor, TENSOR_NAME, b"far");
    put_integer(&mut tensor, TENSOR_PLACE, 1);
    let (mut graph, mut file) = (Vec::new(), Vec::new());
    put_bytes(&mut graph, GRAPH_TENSOR, &tensor);
    put_bytes(&mut file, MODEL_GRAPH, &graph);
    assert_eq!(
        split_voice(&file, 0).err(),
        Some(ErrorVoiceGraph::Unsupported)
    );
}
