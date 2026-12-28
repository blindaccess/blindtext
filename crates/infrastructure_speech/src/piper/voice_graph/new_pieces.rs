//! The pieces of a graph that the file of the voice does not have.

use super::numbers::{
    CHANNELS, GRAPH_NODE, GRAPH_TENSOR, KIND_INTEGER, KIND_REAL, LATENT, NODE_INPUT,
    NODE_OPERATION, NODE_OUTPUT, SPEAKER, TENSOR_DIMENSION, TENSOR_KIND, TENSOR_NAME, TENSOR_RAW,
    VALUE_NAME, VALUE_TYPE,
};
use super::wire::{put_bytes, put_integer};

/// An operation that only gives another name to a value, or nothing if it has it already.
pub(super) fn rename(from: &str, to: &str) -> Vec<u8> {
    let mut field = Vec::new();
    if from != to {
        let mut node = Vec::new();
        put_bytes(&mut node, NODE_INPUT, from.as_bytes());
        put_bytes(&mut node, NODE_OUTPUT, to.as_bytes());
        put_bytes(&mut node, NODE_OPERATION, b"Identity");
        put_bytes(&mut field, GRAPH_NODE, &node);
    }
    field
}

/// The latent as an input or as an output: real numbers of one phrase, its channels and any length.
pub(super) fn latent_field(number: u64) -> Vec<u8> {
    let mut shape = Vec::new();
    for size in [Some(1), Some(CHANNELS), None] {
        let mut dimension = Vec::new();
        if let Some(size) = size {
            put_integer(&mut dimension, 1, size);
        }
        put_bytes(&mut shape, 1, &dimension);
    }
    let mut tensor = Vec::new();
    put_integer(&mut tensor, 1, KIND_REAL);
    put_bytes(&mut tensor, 2, &shape);
    let mut kind = Vec::new();
    put_bytes(&mut kind, 1, &tensor);
    let mut value = Vec::new();
    put_bytes(&mut value, VALUE_NAME, LATENT.as_bytes());
    put_bytes(&mut value, VALUE_TYPE, &kind);
    let mut field = Vec::new();
    put_bytes(&mut field, number, &value);
    field
}

/// The speaker as a fixed value, in the place of the input that asked for it.
pub(super) fn speaker_tensor(speaker: i64) -> Vec<u8> {
    let mut tensor = Vec::new();
    put_integer(&mut tensor, TENSOR_DIMENSION, 1);
    put_integer(&mut tensor, TENSOR_KIND, KIND_INTEGER);
    put_bytes(&mut tensor, TENSOR_NAME, SPEAKER.as_bytes());
    put_bytes(&mut tensor, TENSOR_RAW, &speaker.to_le_bytes());
    let mut field = Vec::new();
    put_bytes(&mut field, GRAPH_TENSOR, &tensor);
    field
}
