//! Splits small graphs written here, with the shape of a Piper voice.

use super::new_pieces::speaker_tensor;
use super::numbers::{
    GRAPH_INPUT, GRAPH_NODE, GRAPH_OUTPUT, GRAPH_TENSOR, MODEL_GRAPH, MODEL_IR, NODE_INPUT,
    NODE_NAME, NODE_OPERATION, NODE_OUTPUT, TENSOR_DIMENSION, TENSOR_EXTERNAL, TENSOR_NAME,
    TENSOR_PLACE, TENSOR_RAW, VALUE_NAME,
};
use super::wire::{Fields, Value, put_bytes, put_integer};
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
    voice_with(nodes, channels, version, &[])
}

// The same, with other fields in the tensors that the voice uses.
fn voice_with(nodes: &[NodeText<'_>], channels: u64, version: u64, more: &[u8]) -> Vec<u8> {
    let inputs = ["input", "input_lengths", "scales", "sid"];
    write_voice(nodes, &inputs, (channels, version), more)
}

// A voice whose model has no input for the speaker.
fn voice_without_speakers(nodes: &[NodeText<'_>]) -> Vec<u8> {
    write_voice(nodes, &["input", "input_lengths", "scales"], (192, 8), &[])
}

fn write_voice(
    nodes: &[NodeText<'_>],
    inputs: &[&str],
    (channels, version): (u64, u64),
    more: &[u8],
) -> Vec<u8> {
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
        tensor.extend(more);
        put_bytes(&mut graph, GRAPH_TENSOR, &tensor);
    }
    let ends = inputs.iter().map(|name| (GRAPH_INPUT, *name));
    for (field, name) in ends.chain([(GRAPH_OUTPUT, "output")]) {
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

// The numbers of every speaker that a part carries, read from its bytes.
fn speakers_in(part: &[u8]) -> Vec<i64> {
    let inside = |message: &[u8], wanted: u64| -> Vec<Vec<u8>> {
        let fields = Fields::new(message).map(Option::unwrap);
        let bytes = fields.filter_map(|field| match field.value {
            Value::Bytes(bytes) if field.number == wanted => Some(bytes.to_vec()),
            _ => None,
        });
        bytes.collect()
    };
    let graphs = inside(part, MODEL_GRAPH);
    let tensors = graphs.iter().flat_map(|graph| inside(graph, GRAPH_TENSOR));
    let speakers = tensors.filter(|tensor| inside(tensor, TENSOR_NAME) == [b"sid"]);
    speakers
        .map(|tensor| i64::from_le_bytes(inside(&tensor, TENSOR_RAW)[0][..].try_into().unwrap()))
        .collect()
}

// Each part has only what it uses, and the speaker is inside both.
#[test]
fn a_voice_is_split_at_the_latent() {
    let parts =
        split_voice(&voice(&NODES, 192, 8), Some(1)).unwrap_or_else(|error| panic!("{error}"));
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
            split_voice(&file, None).err(),
            Some(ErrorVoiceGraph::Unsupported)
        );
    }
}

// A model of only one speaker cannot give the second one that its card names.
#[test]
fn a_speaker_that_the_model_cannot_choose_is_refused() {
    let mut alone = NODES;
    alone[1].2 = &["emb.weight"];
    let whole = voice(&NODES, 192, 8);
    // the speaker is a constant of the model, and nothing from outside chooses it
    let mut constant = NODES.to_vec();
    constant.push(("/sid", "Constant", &[], "sid"));
    // without the input, and with one that nothing uses
    let alone = [
        voice_without_speakers(&alone),
        voice(&alone, 192, 8),
        voice_without_speakers(&constant),
    ];
    for speaker in [None, Some(0), Some(1)] {
        assert!(split_voice(&whole, speaker).is_ok());
        for alone in &alone {
            assert_eq!(split_voice(alone, speaker).is_ok(), speaker.is_none());
        }
    }
    // the number inside both parts is the one that was asked for, and it is there once
    let mut usual = whole.clone();
    put_bytes(&mut usual, MODEL_GRAPH, &speaker_tensor(7));
    for (file, speaker) in [(&whole, 0), (&whole, 1), (&usual, 0), (&usual, 1)] {
        let parts = split_voice(file, Some(speaker)).unwrap();
        assert_eq!(speakers_in(&parts.encoder), [speaker]);
        assert_eq!(speakers_in(&parts.decoder), [speaker]);
    }
    let decoder_of = |speaker| split_voice(&whole, Some(speaker)).map(|parts| parts.decoder);
    assert_eq!(decoder_of(1).ok(), decoder_of(1).ok());
    assert_ne!(decoder_of(0).ok(), decoder_of(1).ok());
}

// A model may bring a speaker of its own for whoever chooses none, and only the chosen one stays.
#[test]
fn a_chosen_speaker_takes_the_place_of_the_usual_one() {
    let mut whole = voice(&NODES, 192, 8);
    let without = split_voice(&whole, Some(1)).unwrap();
    // a message that comes twice is read as only one
    put_bytes(&mut whole, MODEL_GRAPH, &speaker_tensor(0));
    let with = split_voice(&whole, Some(1)).unwrap();
    assert_eq!(
        (with.encoder, with.decoder),
        (without.encoder, without.decoder)
    );
}

// A voice of one person has its speaker as a value of the model, and nothing else gives it.
#[test]
fn the_only_speaker_of_a_model_stays_in_its_parts() {
    let mut whole = voice_without_speakers(&NODES);
    assert!(split_voice(&whole, None).is_err());
    let speaker = speaker_tensor(0);
    put_bytes(&mut whole, MODEL_GRAPH, &speaker);
    let parts = split_voice(&whole, None).unwrap();
    for part in [parts.encoder, parts.decoder] {
        let found = part.windows(speaker.len()).filter(|part| *part == speaker);
        assert_eq!(found.count(), 1);
    }
    assert!(split_voice(&whole, Some(0)).is_err());
}

// A file cut at any byte is refused without a panic.
#[test]
fn a_cut_file_is_refused() {
    let whole = voice(&NODES, 192, 8);
    for length in 0..whole.len() {
        assert!(split_voice(&whole[..length], None).is_err(), "{length}");
    }
}

// The numbers of the voice have to be in its own file, whichever way it says that they are not.
#[test]
fn numbers_in_another_file_are_refused() {
    let (mut here, mut elsewhere, mut place) = (Vec::new(), Vec::new(), Vec::new());
    put_integer(&mut here, TENSOR_PLACE, 0);
    put_integer(&mut elsewhere, TENSOR_PLACE, 1);
    put_bytes(&mut place, TENSOR_EXTERNAL, b"weights.bin");
    let split = |more: &[u8]| split_voice(&voice_with(&NODES, 192, 8, more), None);
    assert!(split(&here).is_ok());
    for more in [elsewhere, place] {
        assert_eq!(split(&more).err(), Some(ErrorVoiceGraph::Unsupported));
    }
}
