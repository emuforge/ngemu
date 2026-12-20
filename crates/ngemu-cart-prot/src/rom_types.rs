//! Minimal ROM descriptor types and placement helpers for the Neo Geo MVS
//! cartridge manifest.

/// Monitor mounting orientation for a Neo Geo MVS ROM descriptor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Orientation {
    /// Standard horizontal landscape monitor.
    #[default]
    Horizontal,
}

/// Native display geometry and timing for a Neo Geo MVS ROM descriptor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenSpec {
    /// Native width in pixels.
    pub width: u32,
    /// Native height in pixels.
    pub height: u32,
    /// Vertical refresh rate in Hz.
    pub refresh_hz: f64,
    /// Monitor orientation.
    pub orientation: Orientation,
}

/// Loader flags controlling ROM placement and byte ordering.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct RomFlags(pub u32);

impl RomFlags {
    /// Plain contiguous copy at `offset`.
    pub const NONE: Self = Self(0);
    /// Missing ROM does not abort loading.
    pub const OPTIONAL: Self = Self(1 << 0);
    /// Known undumped ROM.
    pub const NO_DUMP: Self = Self(1 << 1);
    /// Known bad dump marker.
    pub const BAD_DUMP: Self = Self(1 << 2);
    /// Byte-swap every 16-bit word after loading.
    pub const SWAP_16: Self = Self(1 << 3);
    /// Interleave single bytes with stride 2 (`offset + i * 2`).
    pub const SKIP_1: Self = Self(1 << 4);
    /// Interleave single bytes with stride 4 (`offset + i * 4`).
    pub const SKIP_3: Self = Self(1 << 5);
    /// Interleave 16-bit words with stride 4 (`offset + i * 4`).
    pub const GROUP_2_SKIP_2: Self = Self(1 << 6);
    /// Fill `size` bytes at `offset` with `region.fill_byte`.
    pub const FILL: Self = Self(1 << 7);

    /// Combines two flag bitmasks.
    #[inline]
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Returns `true` when all bits in `other` are set.
    #[inline]
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }
}

/// One ROM chip entry inside a [`RomRegionDesc`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RomEntry {
    /// Expected filename inside the `.zip` archive.
    pub name: &'static str,
    /// Expected uncompressed size in bytes.
    pub size: usize,
    /// Expected IEEE CRC-32 (`0` skips strict CRC match).
    pub crc32: u32,
    /// Destination byte offset inside the region.
    pub offset: usize,
    /// Placement and byte-order flags.
    pub flags: RomFlags,
}

/// A named ROM region populated from one or more chips.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RomRegionDesc {
    /// Region name (`"maincpu"`, `"fixed"`, `"audiocpu"`, `"audiocrypt"`, `"adpcma"`, `"adpcmb"`, `"sprites"`).
    pub name: &'static str,
    /// Total allocated size in bytes.
    pub total_size: usize,
    /// Initial fill byte.
    pub fill_byte: u8,
    /// Ordered ROM entries.
    pub entries: &'static [RomEntry],
}

/// Static manifest for one Neo Geo MVS parent or clone set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RomSetDesc {
    /// Short archive name without `.zip`.
    pub shortname: &'static str,
    /// Parent set shortname for clones.
    pub parent: Option<&'static str>,
    /// Optional shared BIOS shortname.
    pub bios: Option<&'static str>,
    /// Title description.
    pub description: &'static str,
    /// Release year.
    pub year: &'static str,
    /// Manufacturer.
    pub manufacturer: &'static str,
    /// Board driver identifier.
    pub driver_id: &'static str,
    /// Native screen specification.
    pub screen: ScreenSpec,
    /// Number of players.
    pub players: u8,
    /// Number of buttons per player.
    pub buttons: u8,
    /// Whether the board uses pointer input.
    pub uses_pointer: bool,
    /// Whether the board uses analog input.
    pub uses_analog: bool,
    /// All ROM regions for this set.
    pub regions: &'static [RomRegionDesc],
}

/// Place one decompressed ROM chip into its destination region buffer.
pub(crate) fn place_rom(
    region: &mut [u8],
    rom: &RomEntry,
    mut data: Vec<u8>,
) -> Result<(), String> {
    if rom.flags.contains(RomFlags::SWAP_16) {
        for pair in data.as_chunks_mut::<2>().0 {
            pair.swap(0, 1);
        }
    }

    if rom.flags.contains(RomFlags::SKIP_1) {
        let end = rom
            .offset
            .checked_add(data.len().saturating_mul(2))
            .ok_or_else(|| format!("ROM '{}' interleaved offset overflow", rom.name))?;
        if end > region.len() + 1 {
            return Err(format!(
                "ROM '{}' (stride 2, {} bytes) exceeds region size {}",
                rom.name,
                data.len(),
                region.len()
            ));
        }
        for (i, &b) in data.iter().enumerate() {
            let pos = rom.offset + i * 2;
            if pos < region.len() {
                region[pos] = b;
            }
        }
        return Ok(());
    }

    if rom.flags.contains(RomFlags::SKIP_3) {
        for (i, &b) in data.iter().enumerate() {
            let pos = rom.offset + i * 4;
            if pos >= region.len() {
                return Err(format!(
                    "ROM '{}' (stride 4, {} bytes) exceeds region size {}",
                    rom.name,
                    data.len(),
                    region.len()
                ));
            }
            region[pos] = b;
        }
        return Ok(());
    }

    if rom.flags.contains(RomFlags::GROUP_2_SKIP_2) {
        for (i, pair) in data.as_chunks::<2>().0.iter().enumerate() {
            let pos = rom.offset + i * 4;
            if pos + 2 > region.len() {
                return Err(format!(
                    "ROM '{}' (word interleave, {} bytes) exceeds region size {}",
                    rom.name,
                    data.len(),
                    region.len()
                ));
            }
            region[pos] = pair[0];
            region[pos + 1] = pair[1];
        }
        return Ok(());
    }

    let end = rom
        .offset
        .checked_add(data.len())
        .ok_or_else(|| format!("ROM '{}' offset overflow", rom.name))?;
    if end > region.len() {
        return Err(format!(
            "ROM '{}' ({} bytes at 0x{:X}) exceeds region size {}",
            rom.name,
            data.len(),
            rom.offset,
            region.len()
        ));
    }
    region[rom.offset..end].copy_from_slice(&data);
    Ok(())
}
