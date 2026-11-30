use super::*;

#[test]
fn a_scaled_offset_resolves_only_against_its_own_files_unit() {
    let coarse = OffsetScale::new(9).unwrap();
    let fine = OffsetScale::new(0).unwrap();
    assert_eq!(coarse.unit(), 512);
    assert_eq!(fine.unit(), 1);
    // The same stored `uint32` names two different bytes in two files.
    assert_eq!(coarse.offset(3).bytes(), 1536);
    assert_eq!(fine.offset(3).bytes(), 3);
    assert_eq!(OffsetScale::DEFAULT.offset(3).bytes(), 48);
    assert_eq!(fine.offset(u32::MAX).bytes(), u32::MAX as u64);
    // …and the widening is real: `u32(field) * U` would wrap to 0xFFFFFFF0 here.
    assert_eq!(OffsetScale::DEFAULT.offset(u32::MAX).bytes(), 0xF_FFFF_FFF0);
}

#[test]
fn offset_scale_admits_zero_through_nine_and_nothing_else() {
    for log2 in 0..=OFFSET_SCALE_MAX {
        assert_eq!(OffsetScale::new(log2).unwrap().log2(), log2);
    }
    for log2 in [OFFSET_SCALE_MAX + 1, 16, 255] {
        // Layout, not Version: an unresolvable scale is an unreadable file, not an old one.
        assert_eq!(OffsetScale::new(log2), Err(DecodeError::Layout));
    }
    // The producer rule: `2^32 × U` must be at least the file's total length.
    assert!(OffsetScale::DEFAULT.covers(1 << 36));
    assert!(!OffsetScale::DEFAULT.covers((1 << 36) + 1));
}

#[test]
fn align_up_and_scaled_are_the_two_halves_of_one_boundary_rule() {
    let scale = OffsetScale::DEFAULT;
    assert_eq!(scale.align_up(0), Some(0));
    assert_eq!(scale.align_up(49), Some(64));
    assert_eq!(scale.align_up(64), Some(64));
    assert_eq!(scale.align_up(65), Some(80));
    // A writer may not name a byte that is not a multiple of `U`.
    assert!(scale.scaled(49).is_none());
    assert_eq!(scale.scaled(64).map(ScaledOffset::units), Some(4));
    // …nor one past the `uint32` field's reach.
    assert!(scale.scaled(1 << 36).is_none());
    assert_eq!(scale.scaled((1u64 << 36) - 16).map(ScaledOffset::units), Some(u32::MAX));
}

/// One call must do all three steps of a boundary. The last is the pin that matters: the
/// offset a field stores names the byte the bytes landed on.
#[test]
fn begin_section_pads_the_gap_and_names_the_boundary_it_reached() {
    let mut out: std::vec::Vec<u8> = std::vec::Vec::new();
    let boundary = {
        let mut sink = |bytes: &[u8]| -> Result<(), core::convert::Infallible> {
            out.extend_from_slice(bytes);
            Ok(())
        };
        let mut w = UnitWriter::new(OffsetScale::DEFAULT, 0, &mut sink);
        w.put(&[0u8; HEADER_LEN]).unwrap();
        assert_eq!(w.at(), 71);
        let boundary = w.begin_section().unwrap();
        assert_eq!(w.at(), boundary, "the cursor is the boundary it just reached");
        w.put(b"style").unwrap();
        // …and a cursor already on a boundary writes no filler at all.
        assert_eq!(w.at(), 85);
        let next = w.begin_section().unwrap();
        assert_eq!(next, 96);
        assert_eq!(w.begin_section().unwrap(), 96, "a second call at a boundary is a no-op");
        boundary
    };
    assert_eq!(boundary, 80, "§1.2: the style table is the first unit boundary past the 71-byte header");
    assert_eq!(OffsetScale::DEFAULT.scaled(boundary).map(ScaledOffset::units), Some(5), "…which is `5` in units");
    assert_eq!(&out[71..80], &[FILLER; 9], "the gap is the format's one fill byte");
    assert_eq!(&out[85..96], &[FILLER; 11]);
    assert_eq!(out.len(), 96);
}

/// [`UnitWriter::pad`] must exceed one [`FILLER_RUN`]. No gap does today, so the loop is
/// otherwise unreached and an off-by-one in it would sit unseen.
#[test]
fn pad_spans_more_than_one_filler_run() {
    let mut out: std::vec::Vec<u8> = std::vec::Vec::new();
    {
        let mut sink = |bytes: &[u8]| -> Result<(), core::convert::Infallible> {
            out.extend_from_slice(bytes);
            Ok(())
        };
        let mut w = UnitWriter::new(OffsetScale::DEFAULT, 0, &mut sink);
        w.pad(1_500).unwrap();
        assert_eq!(w.at(), 1_500);
        w.pad(0).unwrap();
        assert_eq!(w.at(), 1_500, "an empty run writes nothing and moves nothing");
    }
    assert_eq!(out.len(), 1_500, "1500 = 512 + 512 + 476, and the last run is the remainder");
    assert!(out.iter().all(|&b| b == FILLER));
}

/// [`UnitWriter::advance`] moves the cursor without writing. Two properties the type cannot
/// enforce: it moves exactly `n` and hands the sink nothing, and a walk that advances past its
/// bodies lands on the byte the writing walk ends at.
#[test]
fn advance_moves_the_cursor_by_exactly_its_length_and_writes_nothing() {
    // One script, run twice: once putting real bodies, once advancing past them.
    let bodies: [&[u8]; 3] = [&[1u8; 49], &[2u8; 7], &[3u8; 600]];
    let walk = |w: &mut UnitWriter<'_, core::convert::Infallible>, write: bool| {
        for body in bodies {
            if write {
                w.put(body).unwrap();
            } else {
                w.advance(body.len() as u64);
            }
            w.begin_section().unwrap();
        }
        w.at()
    };

    let mut written: std::vec::Vec<u8> = std::vec::Vec::new();
    let emitted_at = {
        let mut sink = |bytes: &[u8]| -> Result<(), core::convert::Infallible> {
            written.extend_from_slice(bytes);
            Ok(())
        };
        walk(&mut UnitWriter::new(OffsetScale::DEFAULT, 96, &mut sink), true)
    };

    let mut skipped: std::vec::Vec<u8> = std::vec::Vec::new();
    let projected_at = {
        let mut sink = |bytes: &[u8]| -> Result<(), core::convert::Infallible> {
            skipped.extend_from_slice(bytes);
            Ok(())
        };
        walk(&mut UnitWriter::new(OffsetScale::DEFAULT, 96, &mut sink), false)
    };

    assert_eq!(emitted_at, projected_at, "the projection lands on the byte the write ends at");
    assert_eq!(written.len(), (emitted_at - 96) as usize, "the write delivered every byte it moved over");
    // …and the projection delivered only the filler, which is the hole a writer would leave.
    assert_eq!(skipped.len(), written.len() - bodies.iter().map(|b| b.len()).sum::<usize>());
    assert!(skipped.iter().all(|&b| b == FILLER));

    let mut discard = |_: &[u8]| -> Result<(), core::convert::Infallible> { panic!("advance writes nothing") };
    let mut w = UnitWriter::new(OffsetScale::DEFAULT, 7, &mut discard);
    w.advance(0);
    assert_eq!(w.at(), 7);
    w.advance(3_000_000_000);
    assert_eq!(w.at(), 3_000_000_007, "and it is `u64` arithmetic, not a loop over a buffer");
}

#[test]
fn nav_index_padding_lands_the_chunks_on_a_sector_and_the_index_on_a_unit() {
    let scale = OffsetScale::DEFAULT;
    // A one-node index whose chunk must begin at S+512.
    let pad = nav_index_padding(scale, 104, 4).unwrap();
    assert_eq!(104 + pad, 496, "the index takes S+496, twelve bytes of filler carry it to S+512");
    for unpadded in [0u64, 40, 104, 500, 1021] {
        for index_len in [4u64, 16, 20, 508, 512, 4096] {
            let pad = nav_index_padding(scale, unpadded, index_len).unwrap();
            assert!(pad < NAV_CHUNK_SIZE, "the run is one sector at most");
            let start = unpadded + pad as u64;
            assert_eq!(start % scale.unit(), 0, "the index must start on a unit boundary");
            let chunks = scale.align_up(start + index_len).unwrap();
            assert_eq!(chunks % NAV_CHUNK_SIZE as u64, 0, "the first chunk must start on a sector");
        }
    }
    // At `U = 1` there is no rounding slack and the index abuts the sector exactly.
    let fine = OffsetScale::new(0).unwrap();
    assert_eq!(nav_index_padding(fine, 104, 4), Some(404));
}

#[test]
fn an_edge_id_is_a_chunk_and_an_ordinal() {
    assert_eq!(nav_edge_id(0, 0), Some(0), "the first record of the first chunk is still id 0");
    assert_eq!(nav_edge_id(1, 0), Some(32));
    assert_eq!(nav_edge_id(0, 1), Some(1));
    for id in [0u32, 1, 32, 0x1234_5678] {
        assert_eq!(nav_edge_id(nav_edge_id_chunk(id), nav_edge_id_ordinal(id)), Some(id));
    }
    // Both halves have a reach, and the sentinel sits outside what a producer may write.
    assert_eq!(nav_edge_id(NAV_EDGE_MAX_CHUNKS as u32, 0), None);
    assert_eq!(nav_edge_id(0, NAV_EDGE_ORDINAL_MASK + 1), None);
    assert_eq!(nav_edge_id_ordinal(NAV_EDGE_ID_NONE), NAV_EDGE_ORDINAL_MASK);
    assert_eq!(NAV_EDGE_MAX_CHUNKS * NAV_CHUNK_SIZE as u64, 1 << 36, "the pool reaches the interior");
}

/// The edge walk, including the two transcription traps, because this block is the one a
/// reader copies verbatim.
#[test]
fn the_edge_resolve_walk_applies_its_four_refusals_every_step() {
    /// A chunk holding records of the given point counts, `0xFF`-filled after.
    fn chunk_of(counts: &[u16]) -> std::vec::Vec<u8> {
        let mut out = std::vec![FILLER; NAV_CHUNK_SIZE];
        let mut p = 0usize;
        for &n in counts {
            let len = NAV_EDGE_FIXED_LEN + 4 * (n as usize - 1);
            out[p..p + len].fill(0);
            out[p + 4..p + 6].copy_from_slice(&n.to_le_bytes());
            p += len;
        }
        out
    }

    let chunk = chunk_of(&[2, 5, 2]);
    assert_eq!(nav_edge_record_range(&chunk, 0), Some((0, 19)));
    assert_eq!(nav_edge_record_range(&chunk, 1), Some((19, 50)));
    assert_eq!(nav_edge_record_range(&chunk, 2), Some((50, 69)));
    // The walk must not pass the chunk's last record: the filler behind it spells the sentinel.
    assert_eq!(nav_edge_record_range(&chunk, 3), None);
    assert_eq!(nav_edge_record_range(&chunk, NAV_EDGE_ORDINAL_MASK), None);

    // A record claiming bytes past its chunk is refused rather than truncated.
    let mut overrun = std::vec![FILLER; NAV_CHUNK_SIZE];
    overrun[..NAV_EDGE_MIN_LEN].fill(0);
    overrun[4..6].copy_from_slice(&200u16.to_le_bytes()); // 15 + 4*199 = 811 > 512
    assert_eq!(nav_edge_step(&overrun, 0), None);

    // `Pt Count` below 2 is impossible, and is also what stops `4 * (n - 1)` underflowing.
    for n in [0u16, 1] {
        let mut bad = std::vec![FILLER; NAV_CHUNK_SIZE];
        bad[..NAV_EDGE_MIN_LEN].fill(0);
        bad[4..6].copy_from_slice(&n.to_le_bytes());
        assert_eq!(nav_edge_step(&bad, 0), None);
    }

    // The `512 - p` trap: a position past the chunk must refuse, not wrap into a huge span.
    assert_eq!(nav_edge_step(&chunk, NAV_CHUNK_SIZE), None);
    assert_eq!(nav_edge_step(&chunk, NAV_CHUNK_SIZE - NAV_EDGE_MIN_LEN + 1), None);
    assert_eq!(nav_edge_step(&chunk, usize::MAX), None);
    // The last position a record can start at is admitted, so the guard is not off by one.
    let mut edge_case = std::vec![FILLER; NAV_CHUNK_SIZE];
    let last = NAV_CHUNK_SIZE - NAV_EDGE_MIN_LEN;
    edge_case[last..].fill(0);
    edge_case[last + 4..last + 6].copy_from_slice(&2u16.to_le_bytes());
    assert_eq!(nav_edge_step(&edge_case, last), Some(NAV_EDGE_MIN_LEN));

    // The `len` trap: `0xFFFE` computed in `u16` wraps to 3 and the walk would advance into
    // the middle of a record. Evaluated in 32 bits it is 262 147 and refuses.
    let mut wide = std::vec![FILLER; NAV_CHUNK_SIZE];
    wide[..NAV_EDGE_MIN_LEN].fill(0);
    wide[4..6].copy_from_slice(&0xFFFEu16.to_le_bytes());
    assert_eq!(nav_edge_step(&wide, 0), None);
    assert_eq!(15u32 + 4 * (0xFFFEu32 - 1), 262_147);
    assert_eq!((15u16).wrapping_add(4u16.wrapping_mul(0xFFFEu16 - 1)), 3, "the wrapped value the trap yields");

    // A short buffer is not a chunk: the walk needs the full 512 bytes to bound itself.
    assert_eq!(nav_edge_step(&chunk[..NAV_CHUNK_SIZE - 1], 0), None);
}

/// The refusals above are all taken at ordinal 0, where the refused record is the target. This
/// pins the rest of the claim: a chunk whose record 0 is malformed must not resolve a valid
/// record behind it. A walk that steps over a record it could not parse is guessing where the
/// next one starts, inside attacker-shaped bytes.
#[test]
fn a_malformed_intermediate_record_refuses_the_ordinals_behind_it() {
    // Record 0 is `Pt Count = 0`, refused by the `n < 2` guard. Byte 19 then holds a record
    // that is valid in isolation, exactly where a 2-point record 0 would have ended.
    let mut chunk = std::vec![FILLER; NAV_CHUNK_SIZE];
    chunk[..NAV_EDGE_MIN_LEN].fill(0);
    chunk[4..6].copy_from_slice(&0u16.to_le_bytes());
    chunk[NAV_EDGE_MIN_LEN..NAV_EDGE_MIN_LEN + NAV_EDGE_MIN_LEN].fill(0);
    chunk[NAV_EDGE_MIN_LEN + 4..NAV_EDGE_MIN_LEN + 6].copy_from_slice(&2u16.to_le_bytes());

    // In isolation the record at 19 is well-formed, so the walk is the only thing that can
    // refuse it.
    assert_eq!(nav_edge_step(&chunk, NAV_EDGE_MIN_LEN), Some(NAV_EDGE_MIN_LEN));

    assert_eq!(nav_edge_record_range(&chunk, 0), None);
    // …and so is every ordinal behind the malformed record, which is the new claim.
    assert_eq!(nav_edge_record_range(&chunk, 1), None);
    assert_eq!(nav_edge_record_range(&chunk, 2), None);
    assert_eq!(nav_edge_record_range(&chunk, NAV_EDGE_ORDINAL_MASK), None);
}

#[test]
fn record_widths_pin_spec_arithmetic() {
    assert_eq!(STYLE_RECORD_LEN, 1 + 1 + 2 + 1 + 1 + 2);
    assert_eq!(FEATURE_HEADER_COMPACT_LEN, 1 + 1 + 1 + 2 + 2);
    assert_eq!(FEATURE_HEADER_WIDE_LEN, 1 + 1 + 2 + 4 + 4);
    assert_eq!(POI_RECORD_LEN, 4 + 4 + 1 + 1 + POI_NAME_LEN + 2 + 28);
    assert_eq!(NAV_PROFILE_LEN, NAV_PROFILE_NAME_LEN + 32 + 8 + 1 + NAV_PROFILE_RESERVED_LEN);
    assert_eq!(NAV_PROFILE_CLIMB_WEIGHT_OFF, NAV_PROFILE_NAME_LEN + 32 + 8);
    assert_eq!(NAV_NEIGHBOR_LEN, 4 + 2 + 2 + 4 + 2 + 1 + 2);
    assert_eq!(NAV_NEIGHBOR_ASCENT_OFF, NAV_NEIGHBOR_LEN - 2);
    // The degree-cap derivation: 13 + 17 × 24 = 421 ≤ 512, so the pinned nav chunk still holds
    // a cap-degree record whole.
    assert_eq!(NAV_NODE_FIXED_LEN + NAV_MAX_DEGREE * NAV_NEIGHBOR_LEN, 421);
}

#[test]
fn poi_id_tables_pin_the_append_only_contract() {
    assert_eq!(POI_SUBTYPES.len(), 18);
    assert_eq!(PoiCategory::ALL.map(PoiCategory::id), [1, 2, 3, 4, 5, 6, 8, 10, 11, 12]);
    for (index, row) in POI_SUBTYPES.iter().enumerate() {
        let subtype_id = (index + 1) as u8;
        assert_eq!(poi_subtype_row(subtype_id).map(|value| value.label), Some(row.label));
        assert_eq!(PoiCategory::from_id(row.category.id()), Some(row.category));
        assert!(row.label.len() <= 14);
        assert!(row.label.is_ascii() && row.label.bytes().all(|byte| (0x20..=0x7E).contains(&byte)));
    }
    assert!(poi_subtype_row(0).is_none());
    assert!(poi_subtype_row(CHUNK_END).is_none());
    assert!(poi_subtype_row(19).is_none());
    assert_eq!(PoiCategory::from_id(0), None);
    assert_eq!(PoiCategory::from_id(7), None);
    assert_eq!(poi_directory_category_of(SUMMIT_SUBTYPE_ID), Some(SUMMIT_CATEGORY_ID));
    assert_eq!(poi_category_of(SUMMIT_SUBTYPE_ID), None);
    assert_eq!(poi_label_of(SUMMIT_SUBTYPE_ID), Some("Summit"));
    assert_eq!(poi_directory_category_of(20), Some(TRAIN_CATEGORY_ID));
    assert_eq!(poi_label_of(20), Some("Train station"));
}

#[test]
fn only_version_19_passes_the_header_prefix() {
    assert_eq!(HEADER_LEN, 71);
    let mut header = [0u8; HEADER_LEN];
    header[..4].copy_from_slice(&MAGIC);
    for (version, expected) in [
        (0x13, Ok(())),
        (0x12, Err(DecodeError::Version)),
        (0x14, Err(DecodeError::Version)),
        (0x00, Err(DecodeError::Version)),
        (0xFF, Err(DecodeError::Version)),
    ] {
        header[4] = version;
        assert_eq!(validate_header_prefix(&header), expected, "version {version:#04x}");
    }
}

#[test]
fn settlement_subtypes_21_to_24_map_to_their_class_category_and_label() {
    for (subtype_id, class, label) in [
        (21, SettlementClass::City, "City"),
        (22, SettlementClass::Town, "Town"),
        (23, SettlementClass::Village, "Village"),
        (24, SettlementClass::Hamlet, "Hamlet"),
    ] {
        assert_eq!(class.subtype_id(), subtype_id);
        assert_eq!(settlement_class_of(subtype_id), Some(class));
        assert_eq!(poi_directory_category_of(subtype_id), Some(SETTLEMENT_CATEGORY_ID));
        assert_eq!(poi_category_of(subtype_id), None);
        assert_eq!(poi_label_of(subtype_id), Some(label));
    }
    for subtype_id in [0, 1, 19, 20, 25, CHUNK_END] {
        assert_eq!(settlement_class_of(subtype_id), None, "subtype {subtype_id}");
    }
}
