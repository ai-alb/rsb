//! The model file with one more graph output, made in memory (html `withOutput`, `design.md` D3). The Paradee graph holds each
//! token's length in frames in a tensor that is not an output; as an output it tells when each sound starts.
//! An ONNX file is a protobuf: the graph is field 7 of the model, its outputs are field 12 of the graph. One value info is added
//! at the end of the graph and the graph's length is written again. Every other byte stays as it was.

/// The value info's type: a tensor of floats (`elem_type` 1).
const FLOAT: [u8; 2] = [0x08, 0x01];

fn varint(mut n: usize) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let low = (n % 128) as u8;
        n /= 128;
        if n == 0 {
            out.push(low);
            return out;
        }
        out.push(low | 0x80);
    }
}

/// The number at `at` and the place after it.
fn read_varint(data: &[u8], mut at: usize) -> Option<(usize, usize)> {
    let (mut n, mut shift) = (0usize, 0u32);
    loop {
        let byte = *data.get(at)?;
        at += 1;
        if shift >= 63 {
            return None;
        }
        n |= ((byte & 0x7f) as usize) << shift;
        shift += 7;
        if byte < 0x80 {
            return Some((n, at));
        }
    }
}

/// A length-delimited protobuf field.
fn field(number: usize, payload: &[u8]) -> Vec<u8> {
    let mut out = varint(number * 8 + 2);
    out.extend(varint(payload.len()));
    out.extend_from_slice(payload);
    out
}

/// The model bytes with the float tensor `name` as one more output of the graph.
pub fn with_output(model: &[u8], name: &str) -> Result<Vec<u8>, String> {
    let bad = || "no graph found in the ONNX model".to_owned();
    let mut at = 0;
    while at < model.len() {
        let start = at;
        let (key, next) = read_varint(model, at).ok_or_else(bad)?;
        at = next;
        match key & 7 {
            0 => at = read_varint(model, at).ok_or_else(bad)?.1,
            1 => at += 8,
            5 => at += 4,
            2 => {
                let (len, body) = read_varint(model, at).ok_or_else(bad)?;
                at = body.checked_add(len).filter(|&end| end <= model.len()).ok_or_else(bad)?;
                if key >> 3 == 7 {
                    let mut info = field(1, name.as_bytes());
                    info.extend(field(2, &field(1, &FLOAT)));
                    let added = field(12, &info);
                    let mut out = Vec::with_capacity(model.len() + added.len() + 8);
                    out.extend_from_slice(&model[..start]);
                    out.extend(varint(7 * 8 + 2));
                    out.extend(varint(len + added.len()));
                    out.extend_from_slice(&model[body..at]);
                    out.extend(added);
                    out.extend_from_slice(&model[at..]);
                    return Ok(out);
                }
            }
            _ => break,
        }
    }
    Err(bad())
}
