//! Fixed-width little-endian evades.io codec (not protobuf).
//! Schema message fields are counted u16 number/value pairs; nested schema
//! messages are inline. Only frame sections carry u32 length prefixes.
use std::{fmt, mem::size_of};

mod schema;
pub use schema::*;

pub const MAX_INPUT_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_ALLOCATION_BYTES: usize = 128 * 1024 * 1024;
pub const MAX_ITEMS: usize = 1_000_000;
pub const MAX_DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(String);
impl Error {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
    fn context(self, context: &str) -> Self {
        Self(format!("{context}: {self}"))
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;

/// A reader shares an allocation budget across nested length-delimited sections.
/// The budget is cumulative, including discarded duplicate fields.
pub struct Reader<'a> {
    data: &'a [u8],
    offset: usize,
    allocated: usize,
    depth: usize,
}
impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            offset: 0,
            allocated: 0,
            depth: 0,
        }
    }
    pub fn offset(&self) -> usize {
        self.offset
    }
    pub fn remaining(&self) -> usize {
        self.data.len() - self.offset
    }
    pub fn finish(&self) -> Result<()> {
        if self.remaining() == 0 {
            Ok(())
        } else {
            Err(Error::new(format!(
                "unexpected trailing data ({} bytes)",
                self.remaining()
            )))
        }
    }
    fn validate_input(&self) -> Result<()> {
        if self.data.len() > MAX_INPUT_BYTES {
            Err(Error::new("input size limit exceeded"))
        } else {
            Ok(())
        }
    }
    pub fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        self.validate_input()?;
        if len > self.remaining() {
            return Err(Error::new(format!(
                "unexpected end of buffer at byte {}: need {len}, have {}",
                self.offset,
                self.remaining()
            )));
        }
        let bytes = &self.data[self.offset..self.offset + len];
        self.offset += len;
        Ok(bytes)
    }
    pub fn skip(&mut self, len: usize) -> Result<()> {
        self.take(len).map(|_| ())
    }
    pub fn read_u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    pub fn read_bool(&mut self) -> Result<bool> {
        Ok(self.read_u8()? != 0)
    }
    pub fn read_u16(&mut self) -> Result<u16> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    pub fn read_u32(&mut self) -> Result<u32> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    pub fn read_i32(&mut self) -> Result<i32> {
        Ok(self.read_u32()? as i32)
    }
    pub fn read_f32(&mut self) -> Result<f32> {
        Ok(f32::from_bits(self.read_u32()?))
    }
    pub fn read_bytes_view(&mut self) -> Result<&'a [u8]> {
        let len = self.read_u32()? as usize;
        self.take(len)
    }
    pub fn read_bytes(&mut self) -> Result<Vec<u8>> {
        let bytes = self.read_bytes_view()?;
        self.charge(bytes.len())?;
        let mut out = Vec::new();
        out.try_reserve_exact(bytes.len())
            .map_err(|_| Error::new("blob allocation failed"))?;
        out.extend_from_slice(bytes);
        Ok(out)
    }
    /// Wire text must be UTF-8; malformed text is rejected, never replaced silently.
    pub fn read_string(&mut self) -> Result<String> {
        let bytes = self.read_bytes_view()?;
        let text = std::str::from_utf8(bytes)
            .map_err(|e| Error::new(format!("invalid UTF-8 string: {e}")))?;
        self.charge(bytes.len())?;
        let mut out = String::new();
        out.try_reserve_exact(bytes.len())
            .map_err(|_| Error::new("string allocation failed"))?;
        out.push_str(text);
        Ok(out)
    }
    fn charge(&mut self, bytes: usize) -> Result<()> {
        self.allocated = self
            .allocated
            .checked_add(bytes)
            .filter(|n| *n <= MAX_ALLOCATION_BYTES)
            .ok_or_else(|| Error::new("allocation budget exceeded"))?;
        Ok(())
    }
    fn check_count(&self, count: usize, minimum_bytes: usize) -> Result<()> {
        if count > MAX_ITEMS || count > self.remaining() / minimum_bytes {
            Err(Error::new(format!(
                "invalid item count {count} ({} bytes remaining)",
                self.remaining()
            )))
        } else {
            Ok(())
        }
    }
    fn vector<T>(&mut self, count: usize) -> Result<Vec<T>> {
        if count > MAX_ITEMS {
            return Err(Error::new("item count limit exceeded"));
        }
        let bytes = count
            .checked_mul(size_of::<T>())
            .ok_or_else(|| Error::new("allocation size overflow"))?;
        self.charge(bytes)?;
        let mut out = Vec::new();
        out.try_reserve_exact(count)
            .map_err(|_| Error::new("vector allocation failed"))?;
        Ok(out)
    }
    fn read_nested<T: Codec>(&mut self) -> Result<T> {
        let data = self.read_bytes_view()?;
        let mut sub = Reader {
            data,
            offset: 0,
            allocated: self.allocated,
            depth: self.depth,
        };
        let result = T::decode(&mut sub).and_then(|value| {
            sub.finish()?;
            Ok(value)
        });
        self.allocated = sub.allocated;
        result
    }
}

/// Bounded writer. Length/count conversions are checked rather than truncated.
#[derive(Default, Debug)]
pub struct Writer {
    data: Vec<u8>,
    depth: usize,
}
impl Writer {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn bytes(&self) -> &[u8] {
        &self.data
    }
    pub fn into_bytes(self) -> Vec<u8> {
        self.data
    }
    pub fn write_raw(&mut self, bytes: &[u8]) -> Result<()> {
        if bytes.len() > MAX_INPUT_BYTES.saturating_sub(self.data.len()) {
            return Err(Error::new("output size limit exceeded"));
        }
        self.data
            .try_reserve(bytes.len())
            .map_err(|_| Error::new("output allocation failed"))?;
        self.data.extend_from_slice(bytes);
        Ok(())
    }
    pub fn write_u8(&mut self, v: u8) -> Result<()> {
        self.write_raw(&[v])
    }
    pub fn write_bool(&mut self, v: bool) -> Result<()> {
        self.write_u8(u8::from(v))
    }
    pub fn write_u16(&mut self, v: u16) -> Result<()> {
        self.write_raw(&v.to_le_bytes())
    }
    pub fn write_u32(&mut self, v: u32) -> Result<()> {
        self.write_raw(&v.to_le_bytes())
    }
    pub fn write_i32(&mut self, v: i32) -> Result<()> {
        self.write_raw(&v.to_le_bytes())
    }
    pub fn write_f32(&mut self, v: f32) -> Result<()> {
        self.write_raw(&v.to_le_bytes())
    }
    pub fn write_bytes(&mut self, v: &[u8]) -> Result<()> {
        let len = u32::try_from(v.len()).map_err(|_| Error::new("blob length exceeds u32"))?;
        if v.len() > MAX_INPUT_BYTES {
            return Err(Error::new("blob size limit exceeded"));
        }
        self.write_u32(len)?;
        self.write_raw(v)
    }
    pub fn write_string(&mut self, v: &str) -> Result<()> {
        self.write_bytes(v.as_bytes())
    }
    pub fn write_count(&mut self, count: usize) -> Result<()> {
        self.write_u16(
            u16::try_from(count).map_err(|_| Error::new("repeated item count exceeds u16"))?,
        )
    }
}

/// Implemented by every generated schema message. `decode` consumes one inline
/// message; `from_bytes` additionally rejects trailing bytes. Encoding uses only
/// explicitly set fields. Repeated fields replace on merge; messages merge recursively.
pub trait Codec: Sized {
    #[doc(hidden)]
    fn decode_fields(reader: &mut Reader<'_>) -> Result<Self>;
    #[doc(hidden)]
    fn encode_fields(&self, writer: &mut Writer) -> Result<()>;
    fn decode(reader: &mut Reader<'_>) -> Result<Self> {
        reader.validate_input()?;
        if reader.depth >= MAX_DEPTH {
            return Err(Error::new("message nesting limit exceeded"));
        }
        reader.charge(size_of::<Self>())?;
        reader.depth += 1;
        let result = Self::decode_fields(reader);
        reader.depth -= 1;
        result
    }
    fn encode(&self, writer: &mut Writer) -> Result<()> {
        if writer.depth >= MAX_DEPTH {
            return Err(Error::new("message nesting limit exceeded"));
        }
        writer.depth += 1;
        let result = self.encode_fields(writer);
        writer.depth -= 1;
        result
    }
    fn from_bytes(data: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(data);
        let result = Self::decode(&mut reader)?;
        reader.finish()?;
        Ok(result)
    }
    fn to_bytes(&self) -> Result<Vec<u8>> {
        let mut writer = Writer::new();
        self.encode(&mut writer)?;
        Ok(writer.into_bytes())
    }
}

mod frame;
mod map;
pub use frame::*;
pub use map::{BinaryMap, decode_binary_map, encode_binary_map};
