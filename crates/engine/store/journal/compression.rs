//! A bundle's bytes. The open bundle holds each line as its length, then the line's state checksum,
//! then the line deflated against the bundle text before it. A closed bundle is the gzip of its
//! lines, without their state checksums, as the checkpoint that ends it proves them.

use std::io::{Read, Write};

use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};

use crate::store::journal::encoding;
use crate::Reason;

/// How much of the bundle text before a line it deflates against: deflate's whole window.
const WINDOW: usize = 32 * 1024;

/// `line`, which ends with a newline, as the open bundle holds it: with its `state_checksum`,
/// deflated against `text`, the bundle text ahead of it, which `line` then joins. Its length's low
/// bit marks a checkpoint, so the bundle's end reads without inflating it.
pub(crate) fn encode_open_line(
    text: &mut Vec<u8>,
    line: &str,
    state_checksum: &str,
) -> Result<Vec<u8>, Reason> {
    let state_checksum = parse_state_checksum(state_checksum).ok_or(Reason::Schema)?;
    let mut deflate = Compress::new(Compression::new(6), false);
    let dictionary = take_window(text);
    if !dictionary.is_empty() {
        deflate
            .set_dictionary(dictionary)
            .map_err(|_| Reason::Schema)?;
    }
    let mut data = Vec::with_capacity(line.len() + 64);
    loop {
        let read = deflate.total_in() as usize;
        let status = deflate
            .compress_vec(&line.as_bytes()[read..], &mut data, FlushCompress::Finish)
            .map_err(|_| Reason::Schema)?;
        if status == Status::StreamEnd {
            break;
        }
        data.reserve(data.capacity().max(64));
    }
    let mut encoded = Vec::with_capacity(data.len() + 12);
    let len = (state_checksum.len() + data.len()) as u64;
    write_varint(
        &mut encoded,
        len << 1 | u64::from(encoding::is_checkpoint(line)),
    );
    encoded.extend(state_checksum);
    encoded.write_all(&data).map_err(|_| Reason::Schema)?;
    text.extend(line.as_bytes());
    Ok(encoded)
}

/// The lines of an open bundle's `bytes`, each with its newline and its state checksum, and the
/// byte length of those that are whole. A torn last line is left out. `Err` says which line does
/// not read.
pub(crate) fn decode_open_lines(bytes: &[u8]) -> Result<(Vec<(String, String)>, usize), String> {
    let (mut lines, mut text, mut whole) = (Vec::new(), Vec::new(), 0usize);
    let mut inflater = Decompress::new(false);
    for (mark, payload, end) in split_open_lines(bytes) {
        let state_checksum: String = payload[..8]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let line = inflate(&mut inflater, take_window(&text), &payload[8..])
            .ok_or_else(|| format!("line {}: it does not inflate", lines.len() + 1))?;
        let is_line = line.ends_with(b"\n") && !line[..line.len() - 1].contains(&b'\n');
        let line = String::from_utf8(line)
            .ok()
            .filter(|_| is_line)
            .ok_or_else(|| format!("line {}: it is not one line", lines.len() + 1))?;
        if (mark & 1 == 1) != encoding::is_checkpoint(&line) {
            return Err(format!(
                "line {}: its checkpoint mark is wrong",
                lines.len() + 1
            ));
        }
        text.extend(line.as_bytes());
        lines.push((line, state_checksum));
        whole = end;
    }
    Ok((lines, whole))
}

/// Whether the last whole line of an open bundle's `bytes` is marked a checkpoint.
pub(crate) fn ends_with_checkpoint(bytes: &[u8]) -> bool {
    split_open_lines(bytes)
        .last()
        .is_some_and(|(mark, _, _)| mark & 1 == 1)
}

/// Each whole line of an open bundle's `bytes`, still deflated: its length and checkpoint mark,
/// its state checksum and deflated text, and the byte length up to its end. A torn last line is
/// left out.
fn split_open_lines(bytes: &[u8]) -> impl Iterator<Item = (u64, &[u8], usize)> {
    let mut at = 0usize;
    std::iter::from_fn(move || {
        let (mark, header) = read_varint(bytes.get(at..)?)?;
        let end = at
            .saturating_add(header)
            .saturating_add((mark >> 1) as usize);
        if end > bytes.len() || mark >> 1 < 8 {
            return None;
        }
        let payload = &bytes[at + header..end];
        at = end;
        Some((mark, payload, end))
    })
}

/// Gzip `bytes` into memory. The commit path writes and flushes the bytes.
#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn gzip_bytes(bytes: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(bytes)?;
    encoder.finish()
}

#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn gunzip_bytes(bytes: &[u8]) -> Result<Vec<u8>, Reason> {
    let mut out = Vec::new();
    GzDecoder::new(bytes)
        .read_to_end(&mut out)
        .map_err(|_| Reason::Schema)?;
    Ok(out)
}

/// The last `WINDOW` bytes of `before`, the bundle text a line deflates against.
fn take_window(before: &[u8]) -> &[u8] {
    &before[before.len().saturating_sub(WINDOW)..]
}

fn inflate(inflater: &mut Decompress, dictionary: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    inflater.reset(false);
    if !dictionary.is_empty() {
        inflater.set_dictionary(dictionary).ok()?;
    }
    let mut out = Vec::with_capacity(data.len() * 8 + 64);
    loop {
        let read = inflater.total_in() as usize;
        let status = inflater
            .decompress_vec(&data[read..], &mut out, FlushDecompress::Finish)
            .ok()?;
        match status {
            Status::StreamEnd => return Some(out),
            _ if out.len() == out.capacity() => out.reserve(out.capacity()),
            _ => return None,
        }
    }
}

fn parse_state_checksum(state_checksum: &str) -> Option<[u8; 8]> {
    let mut bytes = [0u8; 8];
    if state_checksum.len() != 16 {
        return None;
    }
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(state_checksum.get(index * 2..index * 2 + 2)?, 16).ok()?;
    }
    Some(bytes)
}

fn write_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push((value as u8) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

/// The value and the bytes it took. `None` when `bytes` ends inside it.
fn read_varint(bytes: &[u8]) -> Option<(u64, usize)> {
    let mut value = 0u64;
    for (index, byte) in bytes.iter().enumerate().take(10) {
        value |= u64::from(byte & 0x7f) << (7 * index);
        if byte & 0x80 == 0 {
            return Some((value, index + 1));
        }
    }
    None
}
