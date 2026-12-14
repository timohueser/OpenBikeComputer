//! The landmark links of one leaf as a file: the map step writes it from its ingest, and the
//! landmark step joins the compiled content to it. No client reads it.
//!
//! The file is the links in their order. A link is its metadata and its hours blob as the landmark
//! artifact holds them (`obcm-map.md` §7.3 and §7.5), around its Wiki references:
//!
//! | Bytes | Field |
//! | --- | --- |
//! | 28 | The metadata |
//! | 1 | Flags: 1 `wikidata`, 2 `wikipedia`, 4 hours |
//! | 4 + n | `wikidata`, when flagged: a little-endian `u32` length and its UTF-8 bytes |
//! | 4 + n | `wikipedia`, when flagged, in the same form |
//! | 29 | The hours blob, when flagged |

use obc_formats::obcm::{PoiMetadata, POI_HOURS_BLOB_LEN};

use crate::hours::Schedule;
use crate::metadata::LandmarkLink;

const WIKIDATA: u8 = 1;
const WIKIPEDIA: u8 = 2;
const HOURS: u8 = 4;

pub fn encode(links: &[LandmarkLink]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for link in links {
        bytes.extend(link.metadata.encode());
        let texts = [(&link.wikidata, WIKIDATA), (&link.wikipedia, WIKIPEDIA)];
        let flags = texts.iter().filter(|(text, _)| text.is_some()).fold(0, |flags, (_, flag)| flags | flag);
        bytes.push(flags | if link.hours.is_some() { HOURS } else { 0 });
        for text in texts.iter().filter_map(|(text, _)| text.as_ref()) {
            let len = u32::try_from(text.len()).expect("an OSM tag value is shorter than 4 GiB");
            bytes.extend(len.to_le_bytes());
            bytes.extend(text.as_bytes());
        }
        bytes.extend(link.hours.iter().flat_map(Schedule::encode));
    }
    bytes
}

pub fn decode(mut bytes: &[u8]) -> Result<Vec<LandmarkLink>, String> {
    let mut links = Vec::new();
    while !bytes.is_empty() {
        let metadata =
            PoiMetadata::decode(take(&mut bytes, PoiMetadata::LEN)?).ok_or("a landmark link has invalid metadata")?;
        let flags = take(&mut bytes, 1)?[0];
        if flags & !(WIKIDATA | WIKIPEDIA | HOURS) != 0 {
            return Err("a landmark link has unknown flags".into());
        }
        let mut text = |flag: u8| -> Result<Option<String>, String> {
            if flags & flag == 0 {
                return Ok(None);
            }
            let len = u32::from_le_bytes(take(&mut bytes, 4)?.try_into().expect("four bytes"));
            let text = take(&mut bytes, len as usize)?.to_vec();
            String::from_utf8(text).map(Some).map_err(|_| "a landmark link is not UTF-8".into())
        };
        let (wikidata, wikipedia) = (text(WIKIDATA)?, text(WIKIPEDIA)?);
        let hours = match flags & HOURS {
            0 => None,
            _ => Some(Schedule::decode(take(&mut bytes, POI_HOURS_BLOB_LEN)?.try_into().expect("a hours blob"))),
        };
        links.push(LandmarkLink { metadata, wikidata, wikipedia, hours });
    }
    Ok(links)
}

fn take<'a>(bytes: &mut &'a [u8], len: usize) -> Result<&'a [u8], String> {
    let (head, tail) = bytes.split_at_checked(len).ok_or("the landmark links end inside a link")?;
    *bytes = tail;
    Ok(head)
}

#[cfg(test)]
mod tests {
    use obc_formats::obcm::{PoiApproach, SourceId};

    use super::*;

    #[test]
    fn links_decode_to_what_was_encoded_and_a_cut_file_fails() {
        let approach = PoiApproach { source: SourceId::osm(1, 7), lat: 46_610_000, lon: 8_440_000, profile_mask: 3 };
        let links = [
            LandmarkLink {
                metadata: PoiMetadata { source: SourceId::osm(2, 20), approach: Some(approach) },
                wikidata: Some("Q1".into()),
                wikipedia: Some("de:Zürich".into()),
                hours: crate::hours::parse("Mo-Fr 08:00-12:00,13:30-18:00; Jun-Aug Sa 22:00-02:00"),
            },
            // An empty reference is not an absent one: an empty `wikidata` still hides `wikipedia`.
            LandmarkLink {
                metadata: PoiMetadata { source: SourceId::osm(3, 1 << 40), approach: None },
                wikidata: Some(String::new()),
                wikipedia: None,
                hours: None,
            },
            LandmarkLink {
                metadata: PoiMetadata { source: SourceId::osm(1, 5), approach: None },
                wikidata: None,
                wikipedia: Some("en:Grimsel Pass".into()),
                hours: None,
            },
        ];
        assert!(links[0].hours.as_ref().is_some_and(|hours| hours.flags != 0), "the blob has every field set");
        let bytes = encode(&links);
        assert_eq!(decode(&bytes).unwrap(), links);
        assert!(decode(&[]).unwrap().is_empty());
        assert!(decode(&bytes[..bytes.len() - 1]).is_err());
    }
}
