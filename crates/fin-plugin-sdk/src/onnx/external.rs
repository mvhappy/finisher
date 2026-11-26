//! The external-data files an ONNX graph names, read before ONNX Runtime opens it (8C Task 11:
//! a graph naming a file outside its model's folder, or a name with a separator, is refused
//! before loading).
//!
//! A minimal protobuf walk over `onnx.proto3`, streaming: only the messages that can hold a
//! `TensorProto` are entered, every other field (weights in `raw_data` included) is skipped by
//! seeking, so a 900 MB graph is not read into memory. Entered: `ModelProto.graph` (7),
//! `.functions` (25), `.training_info` (20: `initialization` 1, `algorithm` 2);
//! `GraphProto.node` (1), `.initializer` (5), `.sparse_initializer` (15); `NodeProto.attribute`
//! (5); `AttributeProto.t` (5), `.g` (6), `.tensors` (10), `.graphs` (11), `.sparse_tensor`
//! (22), `.sparse_tensors` (23); `FunctionProto.node` (7), `.attribute_proto` (11: default
//! attribute values, inlined by ONNX Runtime); `SparseTensorProto.values` (1), `.indices` (2). In a `TensorProto`, `external_data` (13) entries with the key `location`
//! are collected and `data_location` (14) `EXTERNAL` (1) without one is refused.

use std::io::{self, Read, Seek, SeekFrom};

/// The deepest nesting walked (graphs in attributes nest); deeper is refused.
const MAX_DEPTH: usize = 64;

/// What the graph's messages are, for the walk.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Msg {
    Model,
    Graph,
    Node,
    Attribute,
    Function,
    TrainingInfo,
    Sparse,
    Tensor,
    Entry,
}

/// Which field of `msg` is a message to enter, and what it is.
fn child(msg: Msg, field: u64) -> Option<Msg> {
    use Msg::*;
    Some(match (msg, field) {
        (Model, 7) => Graph,
        (Model, 25) => Function,
        (Model, 20) => TrainingInfo,
        (TrainingInfo, 1 | 2) => Graph,
        (Graph, 1) => Node,
        (Graph, 5) => Tensor,
        (Graph, 15) => Sparse,
        (Node, 5) => Attribute,
        (Attribute, 5 | 10) => Tensor,
        (Attribute, 6 | 11) => Graph,
        (Attribute, 22 | 23) => Sparse,
        (Function, 7) => Node,
        (Function, 11) => Attribute,
        (Sparse, 1 | 2) => Tensor,
        (Tensor, 13) => Entry,
        _ => return None,
    })
}

/// Why a graph's external data is refused (or unreadable).
#[derive(Debug)]
pub(crate) enum ExternalError {
    /// The file is not a protobuf this walk can read.
    Malformed(&'static str),
    /// A tensor stored externally names no `location`.
    NoLocation,
    Io(io::Error),
}

impl From<io::Error> for ExternalError {
    fn from(e: io::Error) -> Self {
        if e.kind() == io::ErrorKind::UnexpectedEof {
            ExternalError::Malformed("truncated")
        } else {
            ExternalError::Io(e)
        }
    }
}

impl std::fmt::Display for ExternalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExternalError::Malformed(why) => {
                write!(f, "the graph is not a readable ONNX file ({why})")
            }
            ExternalError::NoLocation => {
                f.write_str("a tensor is stored externally but names no location")
            }
            ExternalError::Io(e) => write!(f, "the graph could not be read: {e}"),
        }
    }
}

struct Walk<R> {
    r: R,
    pos: u64,
    out: Vec<String>,
}

impl<R: Read + Seek> Walk<R> {
    fn byte(&mut self) -> Result<u8, ExternalError> {
        let mut b = [0u8; 1];
        self.r.read_exact(&mut b)?;
        self.pos += 1;
        Ok(b[0])
    }

    fn varint(&mut self) -> Result<u64, ExternalError> {
        let mut v = 0u64;
        for i in 0..10 {
            let b = self.byte()?;
            v |= u64::from(b & 0x7f) << (7 * i);
            if b & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err(ExternalError::Malformed("varint"))
    }

    fn skip(&mut self, n: u64, end: u64) -> Result<(), ExternalError> {
        if self.pos.checked_add(n).is_none_or(|p| p > end) {
            return Err(ExternalError::Malformed("length"));
        }
        let n = i64::try_from(n).map_err(|_| ExternalError::Malformed("length"))?;
        self.r.seek(SeekFrom::Current(n))?;
        self.pos += n as u64;
        Ok(())
    }

    fn bytes(&mut self, n: u64, end: u64) -> Result<Vec<u8>, ExternalError> {
        if self.pos.checked_add(n).is_none_or(|p| p > end) || n > 1 << 20 {
            return Err(ExternalError::Malformed("length"));
        }
        let mut v = vec![0u8; n as usize];
        self.r.read_exact(&mut v)?;
        self.pos += n;
        Ok(v)
    }

    /// The fields of one `msg` up to `end`.
    fn message(&mut self, msg: Msg, end: u64, depth: usize) -> Result<(), ExternalError> {
        if depth > MAX_DEPTH {
            return Err(ExternalError::Malformed("nesting"));
        }
        let (mut key, mut value, mut external) = (None, None, false);
        let mut location = false;
        while self.pos < end {
            let tag = self.varint()?;
            let (field, wire) = (tag >> 3, tag & 7);
            match wire {
                0 => {
                    let v = self.varint()?;
                    if msg == Msg::Tensor && field == 14 && v == 1 {
                        external = true;
                    }
                }
                1 => self.skip(8, end)?,
                5 => self.skip(4, end)?,
                2 => {
                    let len = self.varint()?;
                    if msg == Msg::Entry && (field == 1 || field == 2) {
                        let s = String::from_utf8(self.bytes(len, end)?)
                            .map_err(|_| ExternalError::Malformed("utf-8"))?;
                        if field == 1 {
                            key = Some(s);
                        } else {
                            value = Some(s);
                        }
                    } else if let Some(c) = child(msg, field) {
                        let sub_end = self
                            .pos
                            .checked_add(len)
                            .filter(|e| *e <= end)
                            .ok_or(ExternalError::Malformed("length"))?;
                        let before = self.out.len();
                        self.message(c, sub_end, depth + 1)?;
                        if msg == Msg::Tensor && c == Msg::Entry && self.out.len() > before {
                            location = true;
                        }
                    } else {
                        self.skip(len, end)?;
                    }
                }
                _ => return Err(ExternalError::Malformed("wire type")),
            }
        }
        if self.pos != end {
            return Err(ExternalError::Malformed("length"));
        }
        if msg == Msg::Entry && key.as_deref() == Some("location") {
            self.out.push(value.unwrap_or_default());
        }
        if msg == Msg::Tensor && external && !location {
            return Err(ExternalError::NoLocation);
        }
        Ok(())
    }
}

/// Every external-data `location` the graph in `r` names, in file order (repeats kept).
pub(crate) fn locations<R: Read + Seek>(mut r: R) -> Result<Vec<String>, ExternalError> {
    let end = r.seek(SeekFrom::End(0))?;
    r.seek(SeekFrom::Start(0))?;
    let mut w = Walk {
        r,
        pos: 0,
        out: Vec::new(),
    };
    w.message(Msg::Model, end, 0)?;
    Ok(w.out)
}

/// Why `location` may not be read from the model's folder, or `None`: it must be a plain name
/// (no separator, no `..`, not absolute) that the model's file list holds.
pub(crate) fn refusal(location: &str, files: &[String]) -> Option<&'static str> {
    if location.is_empty() {
        return Some("empty");
    }
    if location.contains(['/', '\\', ':']) || location == "." || location == ".." {
        return Some("separator");
    }
    if !files.iter().any(|f| f == location) {
        return Some("notListed");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn varint(mut v: u64, out: &mut Vec<u8>) {
        loop {
            let b = (v & 0x7f) as u8;
            v >>= 7;
            if v == 0 {
                out.push(b);
                return;
            }
            out.push(b | 0x80);
        }
    }

    fn field(n: u64, body: &[u8]) -> Vec<u8> {
        let mut o = Vec::new();
        varint(n << 3 | 2, &mut o);
        varint(body.len() as u64, &mut o);
        o.extend_from_slice(body);
        o
    }

    fn entry(k: &str, v: &str) -> Vec<u8> {
        field(
            13,
            &[field(1, k.as_bytes()), field(2, v.as_bytes())].concat(),
        )
    }

    fn tensor(location: Option<&str>, raw: usize) -> Vec<u8> {
        let mut t = field(8, b"w");
        if let Some(l) = location {
            t.extend(entry("location", l));
            t.extend(entry("offset", "0"));
        }
        t.extend(field(9, &vec![7u8; raw]));
        t.extend([14 << 3, 1]);
        t
    }

    fn model(graph_body: &[u8]) -> Vec<u8> {
        let mut m = vec![1 << 3, 8];
        m.extend(field(7, graph_body));
        m
    }

    #[test]
    fn collects_locations_in_graphs_attributes_and_sparse() {
        let init = field(5, &tensor(Some("a.data"), 3000));
        let sub = field(5, &tensor(Some("b.data"), 0));
        let attr = field(5, &[field(1, b"then"), field(6, &sub)].concat());
        let node = field(1, &[field(4, b"If"), attr].concat());
        let sparse = field(15, &field(1, &tensor(Some("c.data"), 0)));
        let m = model(&[init, node, sparse].concat());
        let got = locations(Cursor::new(m)).unwrap();
        assert_eq!(got, ["a.data", "b.data", "c.data"]);
    }

    #[test]
    fn attribute_lists_functions_and_training_are_walked() {
        // `tensors` (10) and `graphs` (11) of an attribute; packed `ints` (8) are skipped.
        let ints = field(8, &[1, 2, 3]);
        let list = field(10, &tensor(Some("t.data"), 0));
        let sub = field(11, &field(5, &tensor(Some("g.data"), 0)));
        let node = field(1, &field(5, &[field(1, b"a"), ints, list, sub].concat()));
        // A function's default attribute value (`attribute_proto`, 11).
        let func = field(25, &field(11, &field(5, &tensor(Some("f.data"), 0))));
        // Training info: `algorithm` (2) walked, a binding (3) skipped.
        let binding = field(3, &[field(1, b"k"), field(2, b"v")].concat());
        let train = field(
            20,
            &[field(2, &field(5, &tensor(Some("a.data"), 0))), binding].concat(),
        );
        let mut m = model(&node);
        m.extend(func);
        m.extend(train);
        let got = locations(Cursor::new(m)).unwrap();
        assert_eq!(got, ["t.data", "g.data", "f.data", "a.data"]);
    }

    #[test]
    fn external_without_location_and_bad_lengths_are_refused() {
        let m = model(&field(5, &tensor(None, 0)));
        assert!(matches!(
            locations(Cursor::new(m)),
            Err(ExternalError::NoLocation)
        ));
        let mut cut = model(&field(5, &tensor(Some("a"), 10)));
        cut.truncate(cut.len() - 4);
        assert!(matches!(
            locations(Cursor::new(cut)),
            Err(ExternalError::Malformed(_))
        ));
        assert!(matches!(
            locations(Cursor::new(vec![0x0b])),
            Err(ExternalError::Malformed("wire type"))
        ));
    }

    #[test]
    fn deep_nesting_is_refused() {
        let mut g = field(5, &tensor(Some("x"), 0));
        for _ in 0..40 {
            let attr = field(5, &field(6, &g));
            g = field(1, &attr);
        }
        assert!(matches!(
            locations(Cursor::new(model(&g))),
            Err(ExternalError::Malformed("nesting"))
        ));
    }

    #[test]
    fn only_listed_plain_names_pass() {
        let files = ["m.onnx".to_string(), "m.onnx.data".to_string()];
        assert_eq!(refusal("m.onnx.data", &files), None);
        for (l, why) in [
            ("../m.onnx.data", "separator"),
            ("sub/m.onnx.data", "separator"),
            ("sub\\m.onnx.data", "separator"),
            ("/abs/m.onnx.data", "separator"),
            ("C:m.onnx.data", "separator"),
            ("..", "separator"),
            ("", "empty"),
            ("other.data", "notListed"),
        ] {
            assert_eq!(refusal(l, &files), Some(why), "{l}");
        }
    }
}
