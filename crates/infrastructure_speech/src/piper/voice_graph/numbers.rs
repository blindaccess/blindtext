//! The numbers and names of the ONNX format that a voice uses.

// The fields of ModelProto, GraphProto, NodeProto, AttributeProto, ValueInfoProto and TensorProto.
pub(super) const MODEL_IR: u64 = 1;
pub(super) const MODEL_GRAPH: u64 = 7;
pub(super) const GRAPH_NODE: u64 = 1;
pub(super) const GRAPH_NAME: u64 = 2;
pub(super) const GRAPH_TENSOR: u64 = 5;
pub(super) const GRAPH_INPUT: u64 = 11;
pub(super) const GRAPH_OUTPUT: u64 = 12;
pub(super) const GRAPH_SPARSE: u64 = 15;
pub(super) const NODE_INPUT: u64 = 1;
pub(super) const NODE_OUTPUT: u64 = 2;
pub(super) const NODE_NAME: u64 = 3;
pub(super) const NODE_OPERATION: u64 = 4;
pub(super) const NODE_ATTRIBUTE: u64 = 5;
pub(super) const ATTRIBUTE_GRAPHS: [u64; 2] = [6, 11];
pub(super) const VALUE_NAME: u64 = 1;
pub(super) const VALUE_TYPE: u64 = 2;
pub(super) const TENSOR_DIMENSION: u64 = 1;
pub(super) const TENSOR_KIND: u64 = 2;
pub(super) const TENSOR_NAME: u64 = 8;
pub(super) const TENSOR_RAW: u64 = 9;
pub(super) const TENSOR_EXTERNAL: u64 = 13;
/// Where the numbers of the tensor are: zero is in the same file.
pub(super) const TENSOR_PLACE: u64 = 14;

pub(super) const KIND_REAL: u64 = 1;
pub(super) const KIND_INTEGER: u64 = 7;
/// The first format where a tensor does not have to be an input too.
pub(super) const OLDEST_IR: u64 = 4;
/// The width of the latent in every voice but the ones of the lowest quality.
pub(super) const CHANNELS: u64 = 192;
pub(super) const LATENT: &str = "z";
pub(super) const SAMPLES: &str = "output";
pub(super) const SPEAKER: &str = "sid";
