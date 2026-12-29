//! Splits the file of a Piper voice in the two parts that the reader runs.
//!
//! Piper publishes each voice as one ONNX graph, which only gives audio when the whole phrase is
//! ready. The reader needs the encoder, from the phonemes to the latent `z`, and the decoder, from
//! `z` to the samples, so that the voice starts with the first ones. This does in memory what
//! `split_voice_for_streaming.py` of Piper does, without Python and without other files.

mod new_pieces;
mod numbers;
mod wire;

use std::collections::{BTreeMap, HashMap, HashSet};

use new_pieces::{latent_field, rename, speaker_tensor};
use numbers::{
    ATTRIBUTE_GRAPHS, CHANNELS, GRAPH_INPUT, GRAPH_NAME, GRAPH_NODE, GRAPH_OUTPUT, GRAPH_SPARSE,
    GRAPH_TENSOR, LATENT, MODEL_GRAPH, MODEL_IR, NODE_ATTRIBUTE, NODE_INPUT, NODE_NAME,
    NODE_OPERATION, NODE_OUTPUT, OLDEST_IR, SAMPLES, SPEAKER, TENSOR_DIMENSION, TENSOR_EXTERNAL,
    TENSOR_NAME, TENSOR_PLACE, VALUE_NAME,
};
use wire::{Field, Fields, Value, put_bytes, put_length};

/// The most bytes that the key and the length of a field take.
const KEY_AND_LENGTH: usize = 20;

/// Why the file is not a voice that the reader can split.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ErrorVoiceGraph {
    #[error("piper.grafo_danado")]
    Damaged,
    #[error("piper.grafo_no_soportado")]
    Unsupported,
}

/// The two graphs of a voice, each one as a whole ONNX file.
pub struct PartsVoice {
    pub encoder: Vec<u8>,
    pub decoder: Vec<u8>,
}

/// An operation of the graph and the values that it takes and gives.
struct Node<'file> {
    whole: &'file [u8],
    inputs: Vec<&'file str>,
    outputs: Vec<&'file str>,
    name: &'file str,
    operation: &'file str,
}

/// The fields of the voice, without copying them.
struct Graph<'file> {
    /// Everything of the file that is not the graph, such as the versions.
    header: Vec<&'file [u8]>,
    nodes: Vec<Node<'file>>,
    tensors: BTreeMap<&'file str, Tensor<'file>>,
    inputs: Vec<(&'file str, &'file [u8])>,
    outputs: Vec<(&'file str, &'file [u8])>,
}

#[derive(Clone, Copy)]
struct Tensor<'file> {
    whole: &'file [u8],
    second_dimension: Option<u64>,
}

/// Splits the file of a voice. In a voice of several speakers, `speaker` stays fixed inside.
///
/// # Errors
///
/// Rejects a damaged file, a graph without the parts of a Piper voice, and one that cannot choose
/// among the speakers that its card names.
pub fn split_voice(file: &[u8], speaker: Option<i64>) -> Result<PartsVoice, ErrorVoiceGraph> {
    let graph = Graph::read(file)?;
    let latent = graph.latent()?;
    let samples = graph.outputs.first().ok_or(ErrorVoiceGraph::Unsupported)?;
    if samples.0 != SAMPLES {
        return Err(ErrorVoiceGraph::Unsupported);
    }
    let encoder = graph.part(latent, None)?;
    let decoder = graph.part(SAMPLES, Some(latent))?;
    let fixed = graph.fixed_speaker(speaker, &[&encoder, &decoder])?;
    // the decoder starts from the latent, and only the speaker can come from outside
    let outside = |name: &&str| *name != SPEAKER && *name != latent && graph.has_input(name);
    if decoder.values.iter().any(outside) {
        return Err(ErrorVoiceGraph::Unsupported);
    }
    let keeps_speaker = fixed.is_none();
    let speaker = fixed.map_or_default(speaker_tensor);
    let phrase = graph.inputs.iter().filter(|(name, _)| *name != SPEAKER);
    let phrase: Vec<_> = phrase.map(|(_, whole)| *whole).collect();
    let (given, taken) = (latent_field(GRAPH_OUTPUT), latent_field(GRAPH_INPUT));
    Ok(PartsVoice {
        encoder: graph.write(
            (&encoder, keeps_speaker),
            &[&speaker, &phrase.concat()],
            &[&rename(latent, LATENT), &given],
        ),
        decoder: graph.write(
            (&decoder, keeps_speaker),
            &[&speaker, &taken, &rename(LATENT, latent)],
            &[samples.1],
        ),
    })
}

/// The fields of a message, if none is damaged.
fn fields(message: &[u8]) -> Result<Vec<Field<'_>>, ErrorVoiceGraph> {
    let fields: Option<Vec<_>> = Fields::new(message).collect();
    fields.ok_or(ErrorVoiceGraph::Damaged)
}

/// The operations of one part, in the order of the file, and every value that they use.
struct Part<'file> {
    nodes: Vec<usize>,
    values: HashSet<&'file str>,
}

impl<'file> Graph<'file> {
    // The speaker that stays inside, if the voice has them. Without an input that chooses it, or with
    // one that no operation uses, every name would give the same voice.
    fn fixed_speaker(
        &self,
        speaker: Option<i64>,
        parts: &[&Part<'_>],
    ) -> Result<Option<i64>, ErrorVoiceGraph> {
        let is_used = parts.iter().any(|part| part.values.contains(SPEAKER));
        let is_input = self.has_input(SPEAKER);
        if speaker.is_some() && !(is_used && is_input) {
            return Err(ErrorVoiceGraph::Unsupported);
        }
        Ok(is_input.then(|| speaker.unwrap_or_default()))
    }

    // Read the fields that matter and keep the rest of the header as it is.
    fn read(file: &'file [u8]) -> Result<Self, ErrorVoiceGraph> {
        let mut graph = Self {
            header: Vec::new(),
            nodes: Vec::new(),
            tensors: BTreeMap::new(),
            inputs: Vec::new(),
            outputs: Vec::new(),
        };
        let mut version = 0;
        for field in fields(file)? {
            match (field.number, field.value) {
                (MODEL_GRAPH, Value::Bytes(bytes)) => graph.read_graph(bytes)?,
                (MODEL_IR, Value::Number(number)) => {
                    version = number;
                    graph.header.push(field.whole);
                }
                _ => graph.header.push(field.whole),
            }
        }
        if version < OLDEST_IR {
            return Err(ErrorVoiceGraph::Unsupported);
        }
        Ok(graph)
    }

    fn read_graph(&mut self, bytes: &'file [u8]) -> Result<(), ErrorVoiceGraph> {
        for field in fields(bytes)? {
            if let Value::Bytes(message) = field.value {
                self.keep(field, message)?;
            }
        }
        Ok(())
    }

    // Keep a field of the graph if it is one of those that the parts need.
    fn keep(&mut self, field: Field<'file>, message: &'file [u8]) -> Result<(), ErrorVoiceGraph> {
        match field.number {
            GRAPH_NODE => self.nodes.push(Node::read(field, message)?),
            GRAPH_TENSOR => {
                let (name, tensor) = read_tensor(field, message)?;
                self.tensors.insert(name, tensor);
            }
            GRAPH_INPUT => self.inputs.push(read_end(field, message)?),
            GRAPH_OUTPUT => self.outputs.push(read_end(field, message)?),
            GRAPH_SPARSE => return Err(ErrorVoiceGraph::Unsupported),
            _ => {}
        }
        Ok(())
    }

    // The value that enters the first convolution of the decoder.
    fn latent(&self) -> Result<&'file str, ErrorVoiceGraph> {
        let first = self.nodes.iter().find(|node| {
            node.operation == "Conv"
                && node.name.contains("conv_pre")
                && (node.name.starts_with("/dec/") || node.inputs.contains(&"dec.conv_pre.weight"))
        });
        let [latent, weight, ..] = first.map_or(&[][..], |node| &node.inputs) else {
            return Err(ErrorVoiceGraph::Unsupported);
        };
        let channels = self
            .tensors
            .get(weight)
            .and_then(|tensor| tensor.second_dimension);
        // another value called like the latent would be confused with it
        let taken =
            *latent != LATENT && self.nodes.iter().any(|node| node.outputs.contains(&LATENT));
        if channels != Some(CHANNELS) || taken {
            return Err(ErrorVoiceGraph::Unsupported);
        }
        Ok(latent)
    }

    fn has_input(&self, name: &str) -> bool {
        self.inputs.iter().any(|(input, _)| *input == name)
    }

    // The operations that a value needs, without going past the other one.
    fn part(
        &self,
        result: &'file str,
        limit: Option<&str>,
    ) -> Result<Part<'file>, ErrorVoiceGraph> {
        let mut producers = HashMap::new();
        for (index, node) in self.nodes.iter().enumerate() {
            producers.extend(node.outputs.iter().map(|output| (*output, index)));
        }
        let mut values = HashSet::from([result]);
        let mut nodes = HashSet::new();
        let mut pending = vec![result];
        while let Some(value) = pending.pop() {
            if limit == Some(value) {
                continue;
            }
            let Some(&index) = producers.get(value) else {
                if self.tensors.contains_key(value) || self.has_input(value) {
                    continue;
                }
                return Err(ErrorVoiceGraph::Damaged);
            };
            if nodes.insert(index) {
                let inputs = self.nodes[index].inputs.iter();
                pending.extend(inputs.filter(|input| values.insert(input)));
            }
        }
        let mut nodes: Vec<_> = nodes.into_iter().collect();
        nodes.sort_unstable();
        Ok(Part { nodes, values })
    }

    // Write one part as a whole ONNX file, with other fields before and after its operations. The speaker
    // of the model stays only if nothing takes its place.
    fn write(
        &self,
        (part, keeps_speaker): (&Part<'_>, bool),
        before: &[&[u8]],
        after: &[&[u8]],
    ) -> Vec<u8> {
        let mut name = Vec::new();
        put_bytes(&mut name, GRAPH_NAME, b"voice");
        let used = self
            .tensors
            .iter()
            .filter(|(name, _)| part.values.contains(*name))
            .filter(|(name, _)| keeps_speaker || **name != SPEAKER);
        let mut pieces: Vec<&[u8]> = vec![&name];
        pieces.extend(used.map(|(_, tensor)| tensor.whole));
        pieces.extend(before);
        pieces.extend(part.nodes.iter().map(|&index| self.nodes[index].whole));
        pieces.extend(after);
        let length = pieces.iter().map(|piece| piece.len()).sum();
        let mut file = self.header.concat();
        file.reserve_exact(length + KEY_AND_LENGTH);
        put_length(&mut file, MODEL_GRAPH, length);
        for piece in pieces {
            file.extend_from_slice(piece);
        }
        file
    }
}

impl<'file> Node<'file> {
    fn read(field: Field<'file>, message: &'file [u8]) -> Result<Self, ErrorVoiceGraph> {
        let fields = fields(message)?;
        let texts = |number| {
            let texts = contents_of(&fields, number).map(text);
            // an input without a name is an option that the operation does not use
            texts
                .filter(|text| *text != Ok(""))
                .collect::<Result<Vec<_>, _>>()
        };
        contents_of(&fields, NODE_ATTRIBUTE).try_for_each(reject_inner_graph)?;
        Ok(Self {
            whole: field.whole,
            inputs: texts(NODE_INPUT)?,
            outputs: texts(NODE_OUTPUT)?,
            name: texts(NODE_NAME)?.first().copied().unwrap_or_default(),
            operation: texts(NODE_OPERATION)?.first().copied().unwrap_or_default(),
        })
    }
}

// The bytes of every field with this number.
fn contents_of<'file>(fields: &[Field<'file>], number: u64) -> impl Iterator<Item = &'file [u8]> {
    fields.iter().filter_map(move |field| match field.value {
        Value::Bytes(bytes) if field.number == number => Some(bytes),
        _ => None,
    })
}

// An input or an output of the graph: its name and the whole field.
fn read_end<'file>(
    field: Field<'file>,
    message: &'file [u8],
) -> Result<(&'file str, &'file [u8]), ErrorVoiceGraph> {
    Ok((text_of(message, VALUE_NAME)?, field.whole))
}

// An operation with a graph inside could use values that it does not declare.
fn reject_inner_graph(attribute: &[u8]) -> Result<(), ErrorVoiceGraph> {
    for field in fields(attribute)? {
        if ATTRIBUTE_GRAPHS.contains(&field.number) {
            return Err(ErrorVoiceGraph::Unsupported);
        }
    }
    Ok(())
}

// The name of a tensor and what is needed of it. Its numbers have to be in the same file.
fn read_tensor<'file>(
    field: Field<'file>,
    message: &'file [u8],
) -> Result<(&'file str, Tensor<'file>), ErrorVoiceGraph> {
    let mut dimensions = Vec::new();
    for field in fields(message)? {
        match (field.number, field.value) {
            (TENSOR_DIMENSION, Value::Number(size)) => dimensions.push(size),
            (TENSOR_PLACE, Value::Number(0)) => {}
            // the sizes all together, or the numbers in another file
            (TENSOR_DIMENSION | TENSOR_PLACE | TENSOR_EXTERNAL, _) => {
                return Err(ErrorVoiceGraph::Unsupported);
            }
            _ => {}
        }
    }
    let tensor = Tensor {
        whole: field.whole,
        second_dimension: dimensions.get(1).copied(),
    };
    Ok((text_of(message, TENSOR_NAME)?, tensor))
}

// The text of a field that the message must have.
fn text_of(message: &[u8], number: u64) -> Result<&str, ErrorVoiceGraph> {
    let fields = fields(message)?;
    let first = contents_of(&fields, number).next();
    first.ok_or(ErrorVoiceGraph::Damaged).and_then(text)
}

fn text(bytes: &[u8]) -> Result<&str, ErrorVoiceGraph> {
    std::str::from_utf8(bytes).map_err(|_| ErrorVoiceGraph::Damaged)
}

#[cfg(test)]
mod test_suite;
