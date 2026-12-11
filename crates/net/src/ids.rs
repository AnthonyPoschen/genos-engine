//! `NetId`, `ConnectionId`, and `InputFrame`.

use genos_ecs::SceneHandle;

/// The server-assigned id of a replicated entity. It is the server's scene
/// handle, so an entity from the shared scene file keeps that file's handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NetId {
    /// Slot index.
    pub index: u32,
    /// Generation of the slot. Never 0.
    pub generation: u32,
}

impl From<SceneHandle> for NetId {
    fn from(handle: SceneHandle) -> Self {
        Self {
            index: handle.index(),
            generation: handle.generation(),
        }
    }
}

impl NetId {
    /// The scene handle with the same index and generation.
    #[must_use]
    pub const fn handle(self) -> Option<SceneHandle> {
        SceneHandle::new(self.index, self.generation)
    }
}

impl std::fmt::Display for NetId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.index, self.generation)
    }
}

/// One client joined to one server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ConnectionId(pub u16);

/// Bytes of one `InputFrame` on the wire (the tick is implied by its place).
pub const INPUT_WIRE_BYTES: usize = 9;

/// One tick of sampled actions from one owner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputFrame {
    /// The tick this input drives.
    pub tick: u32,
    /// Count of frames the owner sampled before this one.
    pub sequence: u32,
    /// Move axis, -127 to 127 (right).
    pub move_x: i8,
    /// Move axis, -127 to 127 (forward).
    pub move_z: i8,
    /// Aim yaw, a full turn is 65 536.
    pub yaw: i16,
    /// Aim pitch, a full turn is 65 536.
    pub pitch: i16,
    /// Button bits.
    pub buttons: u16,
    /// The tick the owner saw when it aimed. At most `REWIND_TICKS` back.
    pub aim_tick: u32,
}

impl InputFrame {
    /// Append the wire form. The tick and sequence are implied by the block.
    pub fn write(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.move_x.to_le_bytes());
        out.extend_from_slice(&self.move_z.to_le_bytes());
        out.extend_from_slice(&self.yaw.to_le_bytes());
        out.extend_from_slice(&self.pitch.to_le_bytes());
        out.extend_from_slice(&self.buttons.to_le_bytes());
        let back = self
            .tick
            .saturating_sub(self.aim_tick)
            .min(crate::REWIND_TICKS);
        out.push(u8::try_from(back).unwrap_or(u8::MAX));
    }

    /// Read the wire form for `tick` and `sequence`.
    ///
    /// # Errors
    ///
    /// The bytes end early.
    pub fn read(bytes: &[u8], tick: u32, sequence: u32) -> Result<Self, String> {
        let b: &[u8; INPUT_WIRE_BYTES] = bytes
            .get(..INPUT_WIRE_BYTES)
            .and_then(|s| s.try_into().ok())
            .ok_or("input frame ended early")?;
        Ok(Self {
            tick,
            sequence,
            move_x: i8::from_le_bytes([b[0]]),
            move_z: i8::from_le_bytes([b[1]]),
            yaw: i16::from_le_bytes([b[2], b[3]]),
            pitch: i16::from_le_bytes([b[4], b[5]]),
            buttons: u16::from_le_bytes([b[6], b[7]]),
            aim_tick: tick.saturating_sub(u32::from(b[8])),
        })
    }
}
