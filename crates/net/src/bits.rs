//! Bit packing for snapshots: fixed-width fields, zigzag deltas with a 5-bit
//! length prefix, and a 1-bit "unchanged".

/// Reinterpret the bits of an `i64` as a `u64`.
#[must_use]
pub const fn i64_bits(v: i64) -> u64 {
    u64::from_ne_bytes(v.to_ne_bytes())
}

/// Reinterpret the bits of a `u64` as an `i64`.
#[must_use]
pub const fn u64_bits(v: u64) -> i64 {
    i64::from_ne_bytes(v.to_ne_bytes())
}

/// Zigzag: 0, -1, 1, -2, 2 ... become 0, 1, 2, 3, 4 ...
#[must_use]
pub const fn zigzag(v: i64) -> u64 {
    i64_bits((v << 1) ^ (v >> 63))
}

/// Inverse of [`zigzag`].
#[must_use]
pub const fn unzigzag(z: u64) -> i64 {
    u64_bits(z >> 1) ^ -u64_bits(z & 1)
}

/// The longest delta [`BitWriter::delta`] writes, in bits after zigzag.
pub const DELTA_MAX_BITS: u32 = 32;

/// Appends fields least significant bit first.
#[derive(Clone, Debug, Default)]
pub struct BitWriter {
    bytes: Vec<u8>,
    scratch: u128,
    used: u32,
}

impl BitWriter {
    /// An empty writer.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Write the low `bits` bits of `value` (0 to 64).
    pub fn write(&mut self, value: u64, bits: u32) {
        if bits == 0 {
            return;
        }
        let mask = if bits >= 64 {
            u64::MAX
        } else {
            (1u64 << bits) - 1
        };
        self.scratch |= u128::from(value & mask) << self.used;
        self.used += bits;
        while self.used >= 8 {
            self.bytes.push(self.scratch.to_le_bytes()[0]);
            self.scratch >>= 8;
            self.used -= 8;
        }
    }

    /// Write one bit.
    pub fn bit(&mut self, on: bool) {
        self.write(u64::from(on), 1);
    }

    /// Write a signed value in `bits` bits, two's complement.
    pub fn signed(&mut self, value: i64, bits: u32) {
        self.write(i64_bits(value), bits);
    }

    /// Write an unsigned value of any size: a 5-bit length, then the bits.
    /// Values above `2^32 - 1` are not allowed; returns `false` then.
    pub fn uvar(&mut self, value: u64) -> bool {
        let len = 64 - value.leading_zeros();
        if len > DELTA_MAX_BITS {
            return false;
        }
        self.write(u64::from(len.saturating_sub(1)), 5);
        if len == 0 {
            // len 0 and len 1 share the prefix 0; the payload bit tells them apart.
            self.write(0, 1);
        } else {
            self.write(value, len.max(1));
        }
        true
    }

    /// Write a delta: 1 bit "changed", then a 5-bit length and the zigzag
    /// bits. An unchanged value costs 1 bit. Returns `false` when the zigzag
    /// value needs more than [`DELTA_MAX_BITS`] bits; nothing is written then.
    pub fn delta(&mut self, delta: i64) -> bool {
        if delta == 0 {
            self.bit(false);
            return true;
        }
        let z = zigzag(delta);
        let len = 64 - z.leading_zeros();
        if len > DELTA_MAX_BITS {
            return false;
        }
        self.bit(true);
        self.write(u64::from(len - 1), 5);
        self.write(z, len);
        true
    }

    /// Append every bit of `other`.
    pub fn append(&mut self, other: &Self) {
        for byte in &other.bytes {
            self.write(u64::from(*byte), 8);
        }
        let low = u64::try_from(other.scratch & u128::from(u64::MAX)).unwrap_or(0);
        self.write(low, other.used);
    }

    /// Bits written so far.
    #[must_use]
    pub fn len_bits(&self) -> usize {
        self.bytes.len() * 8 + usize::try_from(self.used).unwrap_or(0)
    }

    /// The bytes, the last one padded with zero bits.
    #[must_use]
    pub fn finish(mut self) -> Vec<u8> {
        if self.used > 0 {
            self.bytes.push(self.scratch.to_le_bytes()[0]);
        }
        self.bytes
    }
}

/// Reads what [`BitWriter`] wrote.
#[derive(Clone, Debug)]
pub struct BitReader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> BitReader<'a> {
    /// Read from the start of `bytes`.
    #[must_use]
    pub const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    /// Read `bits` bits (0 to 64).
    ///
    /// # Errors
    ///
    /// The bytes end early.
    pub fn read(&mut self, bits: u32) -> Result<u64, String> {
        let mut out = 0u64;
        let mut got = 0u32;
        while got < bits {
            let byte = *self
                .bytes
                .get(self.at / 8)
                .ok_or("snapshot bits ended early")?;
            let shift = u32::try_from(self.at % 8).unwrap_or(0);
            let take = (8 - shift).min(bits - got);
            let chunk = (u64::from(byte) >> shift) & ((1u64 << take) - 1);
            out |= chunk << got;
            got += take;
            self.at += usize::try_from(take).unwrap_or(0);
        }
        Ok(out)
    }

    /// Read one bit.
    ///
    /// # Errors
    ///
    /// The bytes end early.
    pub fn bit(&mut self) -> Result<bool, String> {
        Ok(self.read(1)? == 1)
    }

    /// Read a signed value written by [`BitWriter::signed`].
    ///
    /// # Errors
    ///
    /// The bytes end early.
    pub fn signed(&mut self, bits: u32) -> Result<i64, String> {
        let raw = self.read(bits)?;
        if bits == 0 || bits >= 64 {
            return Ok(u64_bits(raw));
        }
        let shift = 64 - bits;
        Ok(u64_bits(raw << shift) >> shift)
    }

    /// Read a value written by [`BitWriter::uvar`].
    ///
    /// # Errors
    ///
    /// The bytes end early.
    pub fn uvar(&mut self) -> Result<u64, String> {
        let len = u32::try_from(self.read(5)?).unwrap_or(0) + 1;
        self.read(len)
    }

    /// Read a value written by [`BitWriter::delta`].
    ///
    /// # Errors
    ///
    /// The bytes end early.
    pub fn delta(&mut self) -> Result<i64, String> {
        if !self.bit()? {
            return Ok(0);
        }
        let len = u32::try_from(self.read(5)?).unwrap_or(0) + 1;
        Ok(unzigzag(self.read(len)?))
    }

    /// Bits read so far.
    #[must_use]
    pub const fn position(&self) -> usize {
        self.at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_and_deltas_read_back() {
        let mut w = BitWriter::new();
        w.write(5, 3);
        w.delta(0);
        w.delta(-70_000);
        w.signed(-3, 16);
        assert!(w.uvar(0));
        assert!(w.uvar(1));
        assert!(w.uvar(300));
        let mut tail = BitWriter::new();
        tail.write(0x1ff, 9);
        w.append(&tail);
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        assert_eq!(r.read(3).unwrap(), 5);
        assert_eq!(r.delta().unwrap(), 0);
        assert_eq!(r.delta().unwrap(), -70_000);
        assert_eq!(r.signed(16).unwrap(), -3);
        assert_eq!(r.uvar().unwrap(), 0);
        assert_eq!(r.uvar().unwrap(), 1);
        assert_eq!(r.uvar().unwrap(), 300);
        assert_eq!(r.read(9).unwrap(), 0x1ff);
    }
}
