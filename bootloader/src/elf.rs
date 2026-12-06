// SPDX-License-Identifier: GPL-2.0-only
//! Minimal, allocation-free ELF64 validation for the kernel image.
//!
//! The bootloader copies PT_LOAD segments into place before exiting boot
//! services, so this parser is deliberately strict about every offset and
//! length it reports: any overflow or out-of-file range is an error, never
//! a truncated segment. It understands only the static, little-endian,
//! 64-bit executables the EvoFlix kernel build produces.

/// Maximum number of program headers whose PT_LOAD segments are retained.
pub const MAX_LOAD_SEGMENTS: usize = 8;

/// Why an ELF image was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElfError {
    /// Fewer than 64 bytes, or a header/table extends past the file.
    Truncated,
    /// Bad magic, class, endianness, machine, or image type.
    Unsupported,
    /// A PT_LOAD segment has `filesz > memsz` or an overflowing range.
    InvalidSegment,
    /// More PT_LOAD segments than this parser retains.
    TooManySegments,
    /// No PT_LOAD segments, or a zero entry point.
    NoLoadableSegments,
}

/// One PT_LOAD segment, copied verbatim from the program header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoadSegment {
    /// File offset of the segment contents.
    pub offset: u64,
    /// Virtual (== physical at handoff) address to load at.
    pub vaddr: u64,
    /// Bytes present in the file.
    pub filesz: u64,
    /// Bytes occupied in memory; the tail beyond `filesz` is zero-filled.
    pub memsz: u64,
    /// Segment flags (R=4, W=2, X=1 in the ELF encoding).
    pub flags: u32,
}

/// A validated kernel ELF header plus its load segments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedElf {
    /// Entry point address (`_start` in the kernel image).
    pub entry_point: u64,
    /// Load segments in file order; only the first `segment_count` are used.
    pub segments: [LoadSegment; MAX_LOAD_SEGMENTS],
    /// Number of valid entries in `segments`.
    pub segment_count: usize,
}

impl ParsedElf {
    /// The retained load segments, in file order.
    pub fn load_segments(&self) -> &[LoadSegment] {
        &self.segments[..self.segment_count]
    }
}

const EMPTY_SEGMENT: LoadSegment = LoadSegment {
    offset: 0,
    vaddr: 0,
    filesz: 0,
    memsz: 0,
    flags: 0,
};

fn read_u16(bytes: &[u8], offset: usize) -> Result<u16, ElfError> {
    let slice = bytes.get(offset..offset + 2).ok_or(ElfError::Truncated)?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, ElfError> {
    let slice = bytes.get(offset..offset + 4).ok_or(ElfError::Truncated)?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_u64(bytes: &[u8], offset: usize) -> Result<u64, ElfError> {
    let slice = bytes.get(offset..offset + 8).ok_or(ElfError::Truncated)?;
    Ok(u64::from_le_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ]))
}

/// Validates `bytes` as a kernel ELF image and extracts its entry point and
/// PT_LOAD segments. Does not read segment contents beyond range checks.
pub fn parse(bytes: &[u8]) -> Result<ParsedElf, ElfError> {
    // ELF64 header: e_ident[16], type, machine, version, entry, phoff,
    // shoff, flags, ehsize, phentsize, phnum, ...
    if bytes.len() < 64 {
        return Err(ElfError::Truncated);
    }
    if &bytes[0..4] != b"\x7fELF" || bytes[4] != 2 || bytes[5] != 1 {
        return Err(ElfError::Unsupported);
    }
    let image_type = read_u16(bytes, 16)?;
    if image_type != 2 && image_type != 3 {
        // ET_EXEC or ET_DYN only; the kernel build emits ET_EXEC.
        return Err(ElfError::Unsupported);
    }
    if read_u16(bytes, 18)? != 0x3e {
        // EM_X86_64.
        return Err(ElfError::Unsupported);
    }
    let entry_point = read_u64(bytes, 24)?;
    let phoff = read_u64(bytes, 32)?;
    // e_phentsize and e_phnum are u16 fields in the ELF64 header.
    let phentsize = u64::from(read_u16(bytes, 54)?);
    let phnum = u64::from(read_u16(bytes, 56)?);
    if phnum == 0xffff {
        // PN_XNUM extended numbering lives in a section header, which we
        // do not parse; the kernel image has a handful of program headers.
        return Err(ElfError::Unsupported);
    }

    if entry_point == 0 {
        return Err(ElfError::NoLoadableSegments);
    }
    if phentsize < 56 {
        return Err(ElfError::Unsupported);
    }
    let ph_table_bytes = phnum
        .checked_mul(phentsize)
        .ok_or(ElfError::InvalidSegment)?;
    let ph_end = phoff
        .checked_add(ph_table_bytes)
        .ok_or(ElfError::InvalidSegment)?;
    if ph_end > bytes.len() as u64 {
        return Err(ElfError::Truncated);
    }

    let mut parsed = ParsedElf {
        entry_point,
        segments: [EMPTY_SEGMENT; MAX_LOAD_SEGMENTS],
        segment_count: 0,
    };

    for i in 0..phnum {
        let base = (phoff + i * phentsize) as usize;
        if read_u32(bytes, base)? != 1 {
            // Not PT_LOAD: ignored, as is conventional for other types.
            continue;
        }
        let segment = LoadSegment {
            flags: read_u32(bytes, base + 4)?,
            offset: read_u64(bytes, base + 8)?,
            vaddr: read_u64(bytes, base + 16)?,
            filesz: read_u64(bytes, base + 32)?,
            memsz: read_u64(bytes, base + 40)?,
        };
        if segment.filesz > segment.memsz {
            return Err(ElfError::InvalidSegment);
        }
        let file_end = segment
            .offset
            .checked_add(segment.filesz)
            .ok_or(ElfError::InvalidSegment)?;
        if file_end > bytes.len() as u64 {
            return Err(ElfError::Truncated);
        }
        let mem_end = segment
            .vaddr
            .checked_add(segment.memsz)
            .ok_or(ElfError::InvalidSegment)?;
        let _ = mem_end;
        if parsed.segment_count == MAX_LOAD_SEGMENTS {
            return Err(ElfError::TooManySegments);
        }
        parsed.segments[parsed.segment_count] = segment;
        parsed.segment_count += 1;
    }

    if parsed.segment_count == 0 {
        return Err(ElfError::NoLoadableSegments);
    }
    Ok(parsed)
}

/// Page-aligned placement for one segment: the page-aligned load address
/// and the number of 4 KiB pages `allocate_pages(Address(..))` must reserve
/// so the whole memory image is covered. `None` on overflow.
pub fn segment_pages(segment: &LoadSegment) -> Option<(u64, usize)> {
    let base = segment.vaddr & !0xfffu64;
    let end = segment
        .vaddr
        .checked_add(segment.memsz)?
        .checked_add(0xfff)?;
    if base == 0 && segment.memsz > 0 {
        return None;
    }
    let count = end.checked_sub(base)? / 4096;
    let count = usize::try_from(count).ok()?;
    if count == 0 {
        return None;
    }
    Some((base, count))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER_SIZE: usize = 64;
    const PHDR_SIZE: usize = 56;

    fn put_u16(buf: &mut [u8], offset: usize, value: u16) {
        buf[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn put_u32(buf: &mut [u8], offset: usize, value: u32) {
        buf[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn put_u64(buf: &mut [u8], offset: usize, value: u64) {
        buf[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
    }

    /// Builds a one-segment ELF: header + one program header at offset 64,
    /// segment bytes at `file_offset`.
    fn one_segment_file(file_offset: usize, total: usize) -> [u8; 512] {
        let mut buf = [0u8; 512];
        buf[0..4].copy_from_slice(b"\x7fELF");
        buf[4] = 2;
        buf[5] = 1;
        put_u16(&mut buf, 16, 2);
        put_u16(&mut buf, 18, 0x3e);
        put_u64(&mut buf, 24, 0x10_0000);
        put_u64(&mut buf, 32, HEADER_SIZE as u64);
        put_u64(&mut buf, 54, PHDR_SIZE as u64);
        put_u64(&mut buf, 56, 1);
        let ph = HEADER_SIZE;
        put_u32(&mut buf, ph, 1);
        put_u32(&mut buf, ph + 4, 5);
        put_u64(&mut buf, ph + 8, file_offset as u64);
        put_u64(&mut buf, ph + 16, 0x10_0000);
        put_u64(&mut buf, ph + 32, 16);
        put_u64(&mut buf, ph + 40, 0x2000);
        assert!(total <= buf.len());
        buf
    }

    #[test]
    fn parses_a_valid_one_segment_image() {
        let buf = one_segment_file(0x100, 0x110);
        let parsed = parse(&buf[..0x110]).unwrap();
        assert_eq!(parsed.entry_point, 0x10_0000);
        assert_eq!(parsed.segment_count, 1);
        let segment = &parsed.load_segments()[0];
        assert_eq!(segment.offset, 0x100);
        assert_eq!(segment.vaddr, 0x10_0000);
        assert_eq!(segment.filesz, 16);
        assert_eq!(segment.memsz, 0x2000);
    }

    #[test]
    fn rejects_short_and_bad_magic_files() {
        assert_eq!(parse(&[0u8; 32]), Err(ElfError::Truncated));
        let mut buf = one_segment_file(0x100, 0x110);
        buf[0] = 0;
        assert_eq!(parse(&buf[..0x110]), Err(ElfError::Unsupported));
    }

    #[test]
    fn rejects_wrong_machine_and_type() {
        let mut buf = one_segment_file(0x100, 0x110);
        put_u16(&mut buf, 18, 0x28);
        assert_eq!(parse(&buf[..0x110]), Err(ElfError::Unsupported));

        let mut buf = one_segment_file(0x100, 0x110);
        put_u16(&mut buf, 16, 1);
        assert_eq!(parse(&buf[..0x110]), Err(ElfError::Unsupported));
    }

    #[test]
    fn rejects_segment_extending_past_the_file() {
        let buf = one_segment_file(0x100, 0x110);
        assert_eq!(parse(&buf[..0x108]), Err(ElfError::Truncated));
    }

    #[test]
    fn rejects_filesz_larger_than_memsz() {
        let mut buf = one_segment_file(0x100, 0x110);
        put_u64(&mut buf, HEADER_SIZE + 40, 8);
        assert_eq!(parse(&buf[..0x110]), Err(ElfError::InvalidSegment));
    }

    #[test]
    fn rejects_zero_entry_and_missing_load_segments() {
        let mut buf = one_segment_file(0x100, 0x110);
        put_u64(&mut buf, 24, 0);
        assert_eq!(parse(&buf[..0x110]), Err(ElfError::NoLoadableSegments));

        let mut buf = one_segment_file(0x100, 0x110);
        put_u32(&mut buf, HEADER_SIZE, 2);
        assert_eq!(parse(&buf[..0x110]), Err(ElfError::NoLoadableSegments));
    }

    #[test]
    fn segment_pages_aligns_down_and_covers_the_image() {
        let segment = LoadSegment {
            offset: 0x100,
            vaddr: 0x10_0123,
            filesz: 16,
            memsz: 0x2000,
            flags: 5,
        };
        assert_eq!(segment_pages(&segment), Some((0x10_0000, 3)));
    }
}
