//! Pure-Rust lossless single & bulk image metadata & AI provenance editor.
//!
//! Reads, updates, and strips XMP, EXIF, and IPTC DigitalSourceType (AI-Generated Content)
//! metadata directly inside JPEG (`APP1`), PNG (`iTXt`/`eXIf`), and WebP (`RIFF XMP`/`VP8X`)
//! containers with zero pixel re-encoding.

use std::path::{Path, PathBuf};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::audio_tags::FieldPatch;
use crate::error::{Result, WandelError};
use crate::settings::{CustomMetadataTag, MediaBrandingSettings};

const JPEG_XMP_PREFIX: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const JPEG_EXIF_PREFIX: &[u8] = b"Exif\0\0";
const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
const PNG_XMP_PREFIX: &[u8] = b"XML:com.adobe.xmp\0\0\0\0\0";

/// Official IPTC `DigitalSourceType` vocabulary for AI-generated & photographic provenance.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DigitalSourceType {
    #[default]
    Unspecified,
    DigitalCapture,
    TrainedAlgorithmicMedia,
    CompositeWithTrainedAlgorithmicMedia,
    AlgorithmicMedia,
    DigitalArt,
}

impl DigitalSourceType {
    pub fn to_iptc_uri(self) -> Option<&'static str> {
        match self {
            Self::Unspecified => None,
            Self::DigitalCapture => {
                Some("http://cv.iptc.org/newscodes/digitalsourcetype/digitalCapture")
            }
            Self::TrainedAlgorithmicMedia => {
                Some("http://cv.iptc.org/newscodes/digitalsourcetype/trainedAlgorithmicMedia")
            }
            Self::CompositeWithTrainedAlgorithmicMedia => Some(
                "http://cv.iptc.org/newscodes/digitalsourcetype/compositeWithTrainedAlgorithmicMedia",
            ),
            Self::AlgorithmicMedia => {
                Some("http://cv.iptc.org/newscodes/digitalsourcetype/algorithmicMedia")
            }
            Self::DigitalArt => Some("http://cv.iptc.org/newscodes/digitalsourcetype/digitalArt"),
        }
    }

    pub fn from_iptc_uri(uri: &str) -> Self {
        let low = uri.trim().to_ascii_lowercase().replace(['_', '-', ' '], "");
        if low.contains("compositewithtrainedalgorithmicmedia") || low == "compositeai" {
            Self::CompositeWithTrainedAlgorithmicMedia
        } else if low.contains("trainedalgorithmicmedia") || low == "ai" || low == "aigenerated" {
            Self::TrainedAlgorithmicMedia
        } else if low.contains("algorithmicmedia") || low == "algorithmic" {
            Self::AlgorithmicMedia
        } else if low.contains("digitalcapture") || low == "camera" || low == "photo" {
            Self::DigitalCapture
        } else if low.contains("digitalart") || low == "art" {
            Self::DigitalArt
        } else {
            Self::Unspecified
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unspecified => "unspecified",
            Self::DigitalCapture => "digital_capture",
            Self::TrainedAlgorithmicMedia => "trained_algorithmic_media",
            Self::CompositeWithTrainedAlgorithmicMedia => {
                "composite_with_trained_algorithmic_media"
            }
            Self::AlgorithmicMedia => "algorithmic_media",
            Self::DigitalArt => "digital_art",
        }
    }
}

/// Complete image metadata & AI provenance summary for a single picture.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageMetaInfo {
    pub path: String,
    pub file_name: String,
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub size_bytes: u64,
    pub has_exif: bool,
    pub has_gps: bool,
    pub has_xmp: bool,
    pub title: Option<String>,
    pub description: Option<String>,
    pub creator: Option<String>,
    pub copyright: Option<String>,
    pub credit: Option<String>,
    pub keywords: Vec<String>,
    pub rating: Option<u8>,
    pub software: Option<String>,
    pub date_created: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    pub web_statement: Option<String>,
    pub digital_source_type: DigitalSourceType,
    pub ai_generator: Option<String>,
    pub ai_model: Option<String>,
    pub ai_prompt: Option<String>,
    pub ai_seed: Option<String>,
    pub allow_ai_training: Option<bool>,
    #[serde(default)]
    pub custom_tags: Vec<CustomMetadataTag>,
}

/// Tri-state metadata patch applied losslessly to 1 or N images in parallel.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageMetaPatch {
    #[serde(default)]
    pub title: FieldPatch<String>,
    #[serde(default)]
    pub description: FieldPatch<String>,
    #[serde(default)]
    pub creator: FieldPatch<String>,
    #[serde(default)]
    pub copyright: FieldPatch<String>,
    #[serde(default)]
    pub credit: FieldPatch<String>,
    #[serde(default)]
    pub keywords: FieldPatch<Vec<String>>,
    #[serde(default)]
    pub rating: FieldPatch<u8>,
    #[serde(default)]
    pub software: FieldPatch<String>,
    #[serde(default)]
    pub date_created: FieldPatch<String>,
    #[serde(default)]
    pub city: FieldPatch<String>,
    #[serde(default)]
    pub country: FieldPatch<String>,
    #[serde(default)]
    pub web_statement: FieldPatch<String>,
    #[serde(default)]
    pub digital_source_type: FieldPatch<DigitalSourceType>,
    #[serde(default)]
    pub ai_generator: FieldPatch<String>,
    #[serde(default)]
    pub ai_model: FieldPatch<String>,
    #[serde(default)]
    pub ai_prompt: FieldPatch<String>,
    #[serde(default)]
    pub ai_seed: FieldPatch<String>,
    #[serde(default)]
    pub allow_ai_training: FieldPatch<bool>,
    #[serde(default)]
    pub custom_tags: FieldPatch<Vec<CustomMetadataTag>>,
    #[serde(default)]
    pub strip_exif_gps: bool,
}

/// Result summary for batch image metadata mutations.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchMetaWriteResult {
    pub updated: usize,
    pub failed: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContainerKind {
    Jpeg,
    Png,
    Webp,
    Unsupported,
}

fn detect_container(bytes: &[u8]) -> ContainerKind {
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        ContainerKind::Jpeg
    } else if bytes.len() >= 8 && &bytes[..8] == PNG_SIG {
        ContainerKind::Png
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        ContainerKind::Webp
    } else {
        ContainerKind::Unsupported
    }
}

fn crc32_ieee(chunk_type: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in chunk_type.iter().chain(data.iter()) {
        crc ^= u32::from(b);
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

fn exif_contains_gps(exif_payload: &[u8]) -> bool {
    // Look for standard TIFF GPSInfoIFDPointer tag (0x8825) in either endianness
    exif_payload
        .windows(2)
        .any(|w| w == [0x88, 0x25] || w == [0x25, 0x88])
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn xml_unescape(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn extract_xml_tag_text(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let start_idx = xml.find(&open)?;
    let after_open = &xml[start_idx + open.len()..];
    let gt = after_open.find('>')?;
    let body_start = &after_open[gt + 1..];
    let end_idx = body_start.find(&close)?;
    let inner = &body_start[..end_idx];
    // Handle rdf:Alt / rdf:Seq / rdf:Bag nested <rdf:li>
    if let Some(li_start) = inner.find("<rdf:li") {
        let after_li = &inner[li_start + 7..];
        let li_gt = after_li.find('>')?;
        let li_body = &after_li[li_gt + 1..];
        let li_end = li_body.find("</rdf:li>")?;
        let val = xml_unescape(li_body[..li_end].trim());
        return (!val.is_empty()).then_some(val);
    }
    let val = xml_unescape(inner.trim());
    (!val.is_empty()).then_some(val)
}

fn extract_xml_list(xml: &str, tag: &str) -> Vec<String> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let Some(start_idx) = xml.find(&open) else {
        return Vec::new();
    };
    let after_open = &xml[start_idx + open.len()..];
    let Some(gt) = after_open.find('>') else {
        return Vec::new();
    };
    let body_start = &after_open[gt + 1..];
    let Some(end_idx) = body_start.find(&close) else {
        return Vec::new();
    };
    let mut cursor = &body_start[..end_idx];
    let mut out = Vec::new();
    while let Some(li_pos) = cursor.find("<rdf:li") {
        let rest = &cursor[li_pos + 7..];
        let Some(li_gt) = rest.find('>') else {
            break;
        };
        let li_body = &rest[li_gt + 1..];
        let Some(li_end) = li_body.find("</rdf:li>") else {
            break;
        };
        let val = xml_unescape(li_body[..li_end].trim());
        if !val.is_empty() {
            out.push(val);
        }
        cursor = &li_body[li_end + 9..];
    }
    out
}

fn extract_xml_attr(xml: &str, attr: &str) -> Option<String> {
    let needle = format!("{attr}=\"");
    let pos = xml.find(&needle)?;
    let rest = &xml[pos + needle.len()..];
    let end = rest.find('"')?;
    let val = xml_unescape(rest[..end].trim());
    (!val.is_empty()).then_some(val)
}

fn parse_xmp_into_info(xmp: &str, info: &mut ImageMetaInfo) {
    info.has_xmp = true;
    if let Some(v) = extract_xml_tag_text(xmp, "dc:title") {
        info.title = Some(v);
    }
    if let Some(v) = extract_xml_tag_text(xmp, "dc:description") {
        info.description = Some(v);
    }
    if let Some(v) = extract_xml_tag_text(xmp, "dc:creator") {
        info.creator = Some(v);
    }
    if let Some(v) = extract_xml_tag_text(xmp, "dc:rights") {
        info.copyright = Some(v);
    }
    let kw = extract_xml_list(xmp, "dc:subject");
    if !kw.is_empty() {
        info.keywords = kw;
    }
    if let Some(v) = extract_xml_tag_text(xmp, "photoshop:Credit")
        .or_else(|| extract_xml_attr(xmp, "photoshop:Credit"))
    {
        info.credit = Some(v);
    }
    if let Some(v) =
        extract_xml_tag_text(xmp, "xmp:Rating").or_else(|| extract_xml_attr(xmp, "xmp:Rating"))
    {
        info.rating = v.parse::<u8>().ok().map(|r| r.min(5));
    }
    if let Some(v) = extract_xml_tag_text(xmp, "xmp:CreatorTool")
        .or_else(|| extract_xml_attr(xmp, "xmp:CreatorTool"))
    {
        info.software = Some(v);
    }
    if let Some(v) = extract_xml_tag_text(xmp, "photoshop:DateCreated")
        .or_else(|| extract_xml_tag_text(xmp, "xmp:CreateDate"))
        .or_else(|| extract_xml_attr(xmp, "photoshop:DateCreated"))
    {
        info.date_created = Some(v);
    }
    if let Some(v) = extract_xml_tag_text(xmp, "photoshop:City")
        .or_else(|| extract_xml_attr(xmp, "photoshop:City"))
    {
        info.city = Some(v);
    }
    if let Some(v) = extract_xml_tag_text(xmp, "photoshop:Country")
        .or_else(|| extract_xml_attr(xmp, "photoshop:Country"))
    {
        info.country = Some(v);
    }
    if let Some(v) = extract_xml_tag_text(xmp, "xmpRights:WebStatement")
        .or_else(|| extract_xml_attr(xmp, "xmpRights:WebStatement"))
    {
        info.web_statement = Some(v);
    }
    if let Some(v) = extract_xml_tag_text(xmp, "Iptc4xmpExt:DigitalSourceType")
        .or_else(|| extract_xml_attr(xmp, "Iptc4xmpExt:DigitalSourceType"))
    {
        info.digital_source_type = DigitalSourceType::from_iptc_uri(&v);
    }
    if let Some(v) = extract_xml_tag_text(xmp, "wandel:AiGenerator") {
        info.ai_generator = Some(v);
    }
    if let Some(v) = extract_xml_tag_text(xmp, "wandel:AiModel") {
        info.ai_model = Some(v);
    }
    if let Some(v) = extract_xml_tag_text(xmp, "wandel:AiPrompt") {
        info.ai_prompt = Some(v);
    }
    if let Some(v) = extract_xml_tag_text(xmp, "wandel:AiSeed") {
        info.ai_seed = Some(v);
    }
    if let Some(v) = extract_xml_tag_text(xmp, "plus:DataMining")
        .or_else(|| extract_xml_attr(xmp, "plus:DataMining"))
    {
        let low = v.to_ascii_lowercase();
        if low.contains("prohibited") {
            info.allow_ai_training = Some(false);
        } else if low.contains("allowed") {
            info.allow_ai_training = Some(true);
        }
    }
    // Parse custom key-value tags: <wandel:CustomTag key="...">value</wandel:CustomTag>
    let mut cursor = xmp;
    while let Some(pos) = cursor.find("<wandel:CustomTag") {
        let rest = &cursor[pos + 17..];
        let Some(gt) = rest.find('>') else { break };
        let attrs = &rest[..gt];
        let body = &rest[gt + 1..];
        let Some(end) = body.find("</wandel:CustomTag>") else {
            break;
        };
        if let Some(k) = extract_xml_attr(attrs, "key") {
            let v = xml_unescape(body[..end].trim());
            if !k.is_empty() && !v.is_empty() {
                info.custom_tags
                    .push(CustomMetadataTag { key: k, value: v });
            }
        }
        cursor = &body[end + 19..];
    }
}

fn build_xmp_packet(info: &ImageMetaInfo) -> String {
    let mut body = String::new();
    if let Some(ref v) = info.title {
        body.push_str(&format!(
            "      <dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:title>\n",
            xml_escape(v)
        ));
    }
    if let Some(ref v) = info.description {
        body.push_str(&format!(
            "      <dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:description>\n",
            xml_escape(v)
        ));
    }
    if let Some(ref v) = info.creator {
        body.push_str(&format!(
            "      <dc:creator><rdf:Seq><rdf:li>{}</rdf:li></rdf:Seq></dc:creator>\n",
            xml_escape(v)
        ));
    }
    if let Some(ref v) = info.copyright {
        body.push_str(&format!(
            "      <dc:rights><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:rights>\n",
            xml_escape(v)
        ));
    }
    if !info.keywords.is_empty() {
        body.push_str("      <dc:subject><rdf:Bag>\n");
        for kw in &info.keywords {
            let trimmed = kw.trim();
            if !trimmed.is_empty() {
                body.push_str(&format!(
                    "        <rdf:li>{}</rdf:li>\n",
                    xml_escape(trimmed)
                ));
            }
        }
        body.push_str("      </rdf:Bag></dc:subject>\n");
    }
    if let Some(ref v) = info.credit {
        body.push_str(&format!(
            "      <photoshop:Credit>{}</photoshop:Credit>\n",
            xml_escape(v)
        ));
    }
    if let Some(r) = info.rating {
        body.push_str(&format!("      <xmp:Rating>{}</xmp:Rating>\n", r.min(5)));
    }
    if let Some(ref v) = info.software {
        body.push_str(&format!(
            "      <xmp:CreatorTool>{}</xmp:CreatorTool>\n",
            xml_escape(v)
        ));
    }
    if let Some(ref v) = info.date_created {
        body.push_str(&format!(
            "      <photoshop:DateCreated>{}</photoshop:DateCreated>\n",
            xml_escape(v)
        ));
    }
    if let Some(ref v) = info.city {
        body.push_str(&format!(
            "      <photoshop:City>{}</photoshop:City>\n",
            xml_escape(v)
        ));
    }
    if let Some(ref v) = info.country {
        body.push_str(&format!(
            "      <photoshop:Country>{}</photoshop:Country>\n",
            xml_escape(v)
        ));
    }
    if let Some(ref v) = info.web_statement {
        body.push_str(&format!(
            "      <xmpRights:WebStatement>{}</xmpRights:WebStatement>\n",
            xml_escape(v)
        ));
    }
    if let Some(uri) = info.digital_source_type.to_iptc_uri() {
        body.push_str(&format!(
            "      <Iptc4xmpExt:DigitalSourceType>{}</Iptc4xmpExt:DigitalSourceType>\n",
            uri
        ));
    }
    if let Some(ref v) = info.ai_generator {
        body.push_str(&format!(
            "      <wandel:AiGenerator>{}</wandel:AiGenerator>\n",
            xml_escape(v)
        ));
    }
    if let Some(ref v) = info.ai_model {
        body.push_str(&format!(
            "      <wandel:AiModel>{}</wandel:AiModel>\n",
            xml_escape(v)
        ));
    }
    if let Some(ref v) = info.ai_prompt {
        body.push_str(&format!(
            "      <wandel:AiPrompt>{}</wandel:AiPrompt>\n",
            xml_escape(v)
        ));
    }
    if let Some(ref v) = info.ai_seed {
        body.push_str(&format!(
            "      <wandel:AiSeed>{}</wandel:AiSeed>\n",
            xml_escape(v)
        ));
    }
    if let Some(allow) = info.allow_ai_training {
        let uri = if allow {
            "http://ns.useplus.org/ldf/vocab/DMI-ALLOWED"
        } else {
            "http://ns.useplus.org/ldf/vocab/DMI-PROHIBITED-AIML"
        };
        body.push_str(&format!("      <plus:DataMining>{uri}</plus:DataMining>\n"));
    }
    for ct in &info.custom_tags {
        let k = ct.key.trim();
        let v = ct.value.trim();
        if !k.is_empty() && !v.is_empty() {
            body.push_str(&format!(
                "      <wandel:CustomTag key=\"{}\">{}</wandel:CustomTag>\n",
                xml_escape(k),
                xml_escape(v)
            ));
        }
    }

    format!(
        "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n\
<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n\
  <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
    <rdf:Description rdf:about=\"\"\n\
      xmlns:dc=\"http://purl.org/dc/elements/1.1/\"\n\
      xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\"\n\
      xmlns:photoshop=\"http://ns.adobe.com/photoshop/1.0/\"\n\
      xmlns:xmpRights=\"http://ns.adobe.com/xap/1.0/rights/\"\n\
      xmlns:Iptc4xmpExt=\"http://iptc.org/std/Iptc4xmpExt/2008-02-29/\"\n\
      xmlns:plus=\"http://ns.useplus.org/ldf/xmp/1.0/\"\n\
      xmlns:wandel=\"https://wandel.app/ns/ai/1.0/\">\n\
{body}    </rdf:Description>\n\
  </rdf:RDF>\n\
</x:xmpmeta>\n\
<?xpacket end=\"w\"?>"
    )
}

fn read_jpeg_meta(bytes: &[u8], info: &mut ImageMetaInfo) {
    let mut pos = 2usize;
    while pos + 4 <= bytes.len() {
        if bytes[pos] != 0xFF {
            break;
        }
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        let marker = bytes[pos];
        pos += 1;
        if marker == 0xDA || marker == 0xD9 {
            break;
        }
        if pos + 2 > bytes.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > bytes.len() {
            break;
        }
        let payload = &bytes[pos + 2..pos + seg_len];
        if marker == 0xE1 {
            if let Some(xmp_raw) = payload.strip_prefix(JPEG_XMP_PREFIX) {
                let xmp_str = String::from_utf8_lossy(xmp_raw);
                parse_xmp_into_info(&xmp_str, info);
            } else if let Some(exif_raw) = payload.strip_prefix(JPEG_EXIF_PREFIX) {
                info.has_exif = true;
                if exif_contains_gps(exif_raw) {
                    info.has_gps = true;
                }
            }
        }
        pos += seg_len;
    }
}

fn write_jpeg_meta(
    bytes: &[u8],
    xmp_packet: Option<&str>,
    strip_exif: bool,
    strip_all: bool,
) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(bytes.len() + 2048);
    out.extend_from_slice(&[0xFF, 0xD8]);

    if let Some(xmp) = xmp_packet {
        let mut payload = Vec::with_capacity(JPEG_XMP_PREFIX.len() + xmp.len());
        payload.extend_from_slice(JPEG_XMP_PREFIX);
        payload.extend_from_slice(xmp.as_bytes());
        let seg_len = payload.len() + 2;
        if seg_len > u16::MAX as usize {
            return Err(WandelError::ImageEncode(
                "XMP metadata packet exceeds 64 KB JPEG APP1 limit".into(),
            ));
        }
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&(seg_len as u16).to_be_bytes());
        out.extend_from_slice(&payload);
    }

    let mut pos = 2usize;
    while pos < bytes.len() {
        if bytes[pos] != 0xFF {
            out.extend_from_slice(&bytes[pos..]);
            break;
        }
        let marker_start = pos;
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            out.extend_from_slice(&bytes[marker_start..]);
            break;
        }
        let marker = bytes[pos];
        pos += 1;
        // Start of Scan or EOI -> copy remainder untouched (zero pixel re-encoding)
        if marker == 0xDA || marker == 0xD9 {
            out.extend_from_slice(&bytes[marker_start..]);
            break;
        }
        if pos + 2 > bytes.len() {
            out.extend_from_slice(&bytes[marker_start..]);
            break;
        }
        let seg_len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > bytes.len() {
            out.extend_from_slice(&bytes[marker_start..]);
            break;
        }
        let payload = &bytes[pos + 2..pos + seg_len];
        let drop_seg = match marker {
            0xE1 => {
                if payload.starts_with(JPEG_XMP_PREFIX) {
                    true
                } else if payload.starts_with(JPEG_EXIF_PREFIX) {
                    strip_exif || strip_all
                } else {
                    strip_all
                }
            }
            0xED | 0xFE => strip_all, // IPTC APP13 / COM
            _ => false,
        };
        if !drop_seg {
            out.extend_from_slice(&bytes[marker_start..pos + seg_len]);
        }
        pos += seg_len;
    }

    Ok(out)
}

fn read_png_meta(bytes: &[u8], info: &mut ImageMetaInfo) {
    let mut pos = 8usize;
    while pos + 12 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
            as usize;
        let ctype = &bytes[pos + 4..pos + 8];
        if pos + 12 + len > bytes.len() {
            break;
        }
        let data = &bytes[pos + 8..pos + 8 + len];
        if ctype == b"iTXt" {
            if let Some(xmp_raw) = data.strip_prefix(PNG_XMP_PREFIX) {
                let xmp_str = String::from_utf8_lossy(xmp_raw);
                parse_xmp_into_info(&xmp_str, info);
            }
        } else if ctype == b"eXIf" {
            info.has_exif = true;
            if exif_contains_gps(data) {
                info.has_gps = true;
            }
        }
        pos += 12 + len;
    }
}

fn write_png_meta(
    bytes: &[u8],
    xmp_packet: Option<&str>,
    strip_exif: bool,
    strip_all: bool,
) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(bytes.len() + 2048);
    out.extend_from_slice(PNG_SIG);

    let mut pos = 8usize;
    let mut inserted_xmp = false;
    while pos + 12 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
            as usize;
        let ctype: [u8; 4] = [
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ];
        if pos + 12 + len > bytes.len() {
            break;
        }
        let data = &bytes[pos + 8..pos + 8 + len];
        let drop_chunk = match &ctype {
            b"iTXt" => data.starts_with(PNG_XMP_PREFIX) || strip_all,
            b"eXIf" => strip_exif || strip_all,
            b"tEXt" | b"zTXt" => strip_all,
            _ => false,
        };
        if !drop_chunk {
            out.extend_from_slice(&bytes[pos..pos + 12 + len]);
        }
        if &ctype == b"IHDR" && !inserted_xmp {
            if let Some(xmp) = xmp_packet {
                let mut payload = Vec::with_capacity(PNG_XMP_PREFIX.len() + xmp.len());
                payload.extend_from_slice(PNG_XMP_PREFIX);
                payload.extend_from_slice(xmp.as_bytes());
                let crc = crc32_ieee(b"iTXt", &payload);
                out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
                out.extend_from_slice(b"iTXt");
                out.extend_from_slice(&payload);
                out.extend_from_slice(&crc.to_be_bytes());
            }
            inserted_xmp = true;
        }
        pos += 12 + len;
    }

    Ok(out)
}

fn read_webp_meta(bytes: &[u8], info: &mut ImageMetaInfo) {
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let fourcc = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        if pos + 8 + size > bytes.len() {
            break;
        }
        let data = &bytes[pos + 8..pos + 8 + size];
        if fourcc == b"XMP " {
            let xmp_str = String::from_utf8_lossy(data);
            parse_xmp_into_info(&xmp_str, info);
        } else if fourcc == b"EXIF" {
            info.has_exif = true;
            if exif_contains_gps(data) {
                info.has_gps = true;
            }
        }
        pos += 8 + size + (size & 1);
    }
}

fn write_webp_meta(
    bytes: &[u8],
    width: u32,
    height: u32,
    xmp_packet: Option<&str>,
    strip_exif: bool,
    strip_all: bool,
) -> Result<Vec<u8>> {
    let mut chunks: Vec<([u8; 4], Vec<u8>)> = Vec::new();
    let mut has_vp8x = false;
    let mut has_alpha = false;
    let mut has_anim = false;
    let mut has_iccp = false;
    let mut kept_exif = false;

    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let fourcc: [u8; 4] = [bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]];
        let size = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        if pos + 8 + size > bytes.len() {
            break;
        }
        let data = &bytes[pos + 8..pos + 8 + size];
        match &fourcc {
            b"VP8X" => {
                has_vp8x = true;
                if !data.is_empty() {
                    let flags = data[0];
                    has_alpha = (flags & 0x10) != 0;
                    has_anim = (flags & 0x02) != 0;
                    has_iccp = (flags & 0x20) != 0;
                }
                chunks.push((fourcc, data.to_vec()));
            }
            b"XMP " => {
                // Dropped; replaced below if xmp_packet is Some
            }
            b"EXIF" => {
                if !strip_exif && !strip_all {
                    kept_exif = true;
                    chunks.push((fourcc, data.to_vec()));
                }
            }
            b"ALPH" => {
                has_alpha = true;
                chunks.push((fourcc, data.to_vec()));
            }
            b"ICCP" => {
                has_iccp = true;
                chunks.push((fourcc, data.to_vec()));
            }
            _ => {
                chunks.push((fourcc, data.to_vec()));
            }
        }
        pos += 8 + size + (size & 1);
    }

    let has_xmp = xmp_packet.is_some();
    if let Some(xmp) = xmp_packet {
        chunks.push((*b"XMP ", xmp.as_bytes().to_vec()));
    }

    let need_vp8x = has_vp8x || has_xmp || kept_exif || has_alpha || has_anim || has_iccp;
    if need_vp8x {
        let mut flags = 0u8;
        if has_iccp {
            flags |= 0x20;
        }
        if has_alpha {
            flags |= 0x10;
        }
        if kept_exif {
            flags |= 0x08;
        }
        if has_xmp {
            flags |= 0x04;
        }
        if has_anim {
            flags |= 0x02;
        }
        let w_m1 = width.saturating_sub(1);
        let h_m1 = height.saturating_sub(1);
        let vp8x_data = vec![
            flags,
            0,
            0,
            0,
            (w_m1 & 0xFF) as u8,
            ((w_m1 >> 8) & 0xFF) as u8,
            ((w_m1 >> 16) & 0xFF) as u8,
            (h_m1 & 0xFF) as u8,
            ((h_m1 >> 8) & 0xFF) as u8,
            ((h_m1 >> 16) & 0xFF) as u8,
        ];
        if let Some(existing) = chunks.iter_mut().find(|(c, _)| c == b"VP8X") {
            existing.1 = vp8x_data;
        } else {
            chunks.insert(0, (*b"VP8X", vp8x_data));
        }
    }

    let mut body = Vec::with_capacity(bytes.len() + 2048);
    body.extend_from_slice(b"WEBP");
    for (fourcc, data) in chunks {
        body.extend_from_slice(&fourcc);
        body.extend_from_slice(&(data.len() as u32).to_le_bytes());
        body.extend_from_slice(&data);
        if (data.len() & 1) == 1 {
            body.push(0);
        }
    }

    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}

/// Reads metadata, EXIF/GPS presence, and IPTC AI provenance tags from a single image.
pub fn read_image_meta(path: &Path) -> Result<ImageMetaInfo> {
    let bytes = std::fs::read(path)?;
    let size_bytes = bytes.len() as u64;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string();
    let (width, height) = image::image_dimensions(path).unwrap_or((0, 0));
    let kind = detect_container(&bytes);
    let format = match kind {
        ContainerKind::Jpeg => "JPEG".to_string(),
        ContainerKind::Png => "PNG".to_string(),
        ContainerKind::Webp => "WebP".to_string(),
        ContainerKind::Unsupported => path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("IMAGE")
            .to_ascii_uppercase(),
    };

    let mut info = ImageMetaInfo {
        path: path.to_string_lossy().into_owned(),
        file_name,
        format,
        width,
        height,
        size_bytes,
        has_exif: false,
        has_gps: false,
        has_xmp: false,
        title: None,
        description: None,
        creator: None,
        copyright: None,
        credit: None,
        keywords: Vec::new(),
        rating: None,
        software: None,
        date_created: None,
        city: None,
        country: None,
        web_statement: None,
        digital_source_type: DigitalSourceType::Unspecified,
        ai_generator: None,
        ai_model: None,
        ai_prompt: None,
        ai_seed: None,
        allow_ai_training: None,
        custom_tags: Vec::new(),
    };

    match kind {
        ContainerKind::Jpeg => read_jpeg_meta(&bytes, &mut info),
        ContainerKind::Png => read_png_meta(&bytes, &mut info),
        ContainerKind::Webp => read_webp_meta(&bytes, &mut info),
        ContainerKind::Unsupported => {}
    }

    Ok(info)
}

/// Reads metadata for multiple pictures in parallel via `rayon`.
pub fn read_image_meta_batch(paths: &[PathBuf]) -> Vec<ImageMetaInfo> {
    paths
        .par_iter()
        .filter_map(|p| read_image_meta(p).ok())
        .collect()
}

fn apply_field_opt<T>(slot: &mut Option<T>, patch: &FieldPatch<T>)
where
    T: Clone,
{
    match patch {
        FieldPatch::Keep => {}
        FieldPatch::Set(v) => *slot = Some(v.clone()),
        FieldPatch::Clear => *slot = None,
    }
}

fn apply_meta_patch_single(path: &Path, patch: &ImageMetaPatch) -> Result<()> {
    let bytes = std::fs::read(path)?;
    let kind = detect_container(&bytes);
    if kind == ContainerKind::Unsupported {
        return Err(WandelError::ImageEncode(format!(
            "Lossless metadata editing supports JPEG, PNG, and WebP (got '{}')",
            path.display()
        )));
    }

    let mut info = read_image_meta(path)?;
    apply_field_opt(&mut info.title, &patch.title);
    apply_field_opt(&mut info.description, &patch.description);
    apply_field_opt(&mut info.creator, &patch.creator);
    apply_field_opt(&mut info.copyright, &patch.copyright);
    apply_field_opt(&mut info.credit, &patch.credit);
    match &patch.keywords {
        FieldPatch::Keep => {}
        FieldPatch::Set(v) => info.keywords = v.clone(),
        FieldPatch::Clear => info.keywords.clear(),
    }
    apply_field_opt(&mut info.rating, &patch.rating);
    apply_field_opt(&mut info.software, &patch.software);
    apply_field_opt(&mut info.date_created, &patch.date_created);
    apply_field_opt(&mut info.city, &patch.city);
    apply_field_opt(&mut info.country, &patch.country);
    apply_field_opt(&mut info.web_statement, &patch.web_statement);
    match &patch.digital_source_type {
        FieldPatch::Keep => {}
        FieldPatch::Set(v) => info.digital_source_type = *v,
        FieldPatch::Clear => info.digital_source_type = DigitalSourceType::Unspecified,
    }
    apply_field_opt(&mut info.ai_generator, &patch.ai_generator);
    apply_field_opt(&mut info.ai_model, &patch.ai_model);
    apply_field_opt(&mut info.ai_prompt, &patch.ai_prompt);
    apply_field_opt(&mut info.ai_seed, &patch.ai_seed);
    apply_field_opt(&mut info.allow_ai_training, &patch.allow_ai_training);
    match &patch.custom_tags {
        FieldPatch::Keep => {}
        FieldPatch::Set(v) => {
            info.custom_tags = v
                .iter()
                .filter(|t| !t.key.trim().is_empty() && !t.value.trim().is_empty())
                .cloned()
                .collect();
        }
        FieldPatch::Clear => info.custom_tags.clear(),
    }

    let xmp = build_xmp_packet(&info);
    let updated = match kind {
        ContainerKind::Jpeg => write_jpeg_meta(&bytes, Some(&xmp), patch.strip_exif_gps, false)?,
        ContainerKind::Png => write_png_meta(&bytes, Some(&xmp), patch.strip_exif_gps, false)?,
        ContainerKind::Webp => write_webp_meta(
            &bytes,
            info.width,
            info.height,
            Some(&xmp),
            patch.strip_exif_gps,
            false,
        )?,
        ContainerKind::Unsupported => unreachable!(),
    };
    std::fs::write(path, updated)?;
    Ok(())
}

/// Losslessly stamps Wandel branding (CreatorTool, Creator, Copyright, Credit & custom tags)
/// onto a JPEG, PNG, or WebP file. Silently skips unsupported formats.
pub fn stamp_image_branding(path: &Path, branding: &MediaBrandingSettings) -> Result<()> {
    if !branding.embed_wandel_branding {
        return Ok(());
    }
    let bytes = std::fs::read(path)?;
    if detect_container(&bytes) == ContainerKind::Unsupported {
        return Ok(());
    }
    let patch = ImageMetaPatch {
        creator: if branding.creator_name.trim().is_empty() {
            FieldPatch::Keep
        } else {
            FieldPatch::Set(branding.creator_name.trim().to_string())
        },
        copyright: if branding.copyright.trim().is_empty() {
            FieldPatch::Keep
        } else {
            FieldPatch::Set(branding.copyright.trim().to_string())
        },
        credit: if branding.credit.trim().is_empty() {
            FieldPatch::Keep
        } else {
            FieldPatch::Set(branding.credit.trim().to_string())
        },
        software: FieldPatch::Set("Wandel".into()),
        custom_tags: if branding.custom_tags.is_empty() {
            FieldPatch::Keep
        } else {
            FieldPatch::Set(branding.custom_tags.clone())
        },
        ..Default::default()
    };
    apply_meta_patch_single(path, &patch)
}

/// Applies a tri-state `ImageMetaPatch` across 1 or N images in parallel via `rayon` with zero
/// pixel re-encoding.
pub fn write_image_meta_batch(paths: &[PathBuf], patch: &ImageMetaPatch) -> BatchMetaWriteResult {
    let results: Vec<(String, Result<()>)> = paths
        .par_iter()
        .map(|p| {
            (
                p.to_string_lossy().into_owned(),
                apply_meta_patch_single(p, patch),
            )
        })
        .collect();
    collect_meta_results(results)
}

/// Strips EXIF / GPS location segments while preserving XMP Copyright, Author, and AI disclosure.
pub fn strip_image_gps_batch(paths: &[PathBuf]) -> BatchMetaWriteResult {
    let patch = ImageMetaPatch {
        strip_exif_gps: true,
        ..Default::default()
    };
    write_image_meta_batch(paths, &patch)
}

/// Strips ALL metadata segments (EXIF, XMP, IPTC, comments, PNG text chunks) losslessly in place.
pub fn strip_image_meta_batch(paths: &[PathBuf]) -> BatchMetaWriteResult {
    let results: Vec<(String, Result<()>)> = paths
        .par_iter()
        .map(|p| {
            let res = (|| -> Result<()> {
                let bytes = std::fs::read(p)?;
                let kind = detect_container(&bytes);
                let (w, h) = image::image_dimensions(p).unwrap_or((0, 0));
                let updated = match kind {
                    ContainerKind::Jpeg => write_jpeg_meta(&bytes, None, true, true)?,
                    ContainerKind::Png => write_png_meta(&bytes, None, true, true)?,
                    ContainerKind::Webp => write_webp_meta(&bytes, w, h, None, true, true)?,
                    ContainerKind::Unsupported => {
                        return Err(WandelError::ImageEncode(format!(
                            "Unsupported container for lossless strip: {}",
                            p.display()
                        )));
                    }
                };
                std::fs::write(p, updated)?;
                Ok(())
            })();
            (p.to_string_lossy().into_owned(), res)
        })
        .collect();
    collect_meta_results(results)
}

fn collect_meta_results(results: Vec<(String, Result<()>)>) -> BatchMetaWriteResult {
    let mut updated = 0usize;
    let mut failed = Vec::new();
    for (p, r) in results {
        match r {
            Ok(()) => updated += 1,
            Err(e) => failed.push((p, e.to_string())),
        }
    }
    BatchMetaWriteResult { updated, failed }
}

fn csv_escape(val: &str) -> String {
    if val.contains(',') || val.contains('"') || val.contains('\n') || val.contains('\r') {
        format!("\"{}\"", val.replace('"', "\"\""))
    } else {
        val.to_string()
    }
}

fn parse_csv_row(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cur.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                cur.push(c);
            }
        } else if c == '"' {
            in_quotes = true;
        } else if c == ',' {
            fields.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    fields.push(cur);
    fields
}

/// Exports photo metadata & AI provenance tags of 1 or N images to an RFC-4180 CSV spreadsheet.
pub fn export_image_meta_csv(paths: &[PathBuf], output_csv: &Path) -> Result<(usize, u64)> {
    let infos = read_image_meta_batch(paths);
    let mut out = String::from(
        "path,file_name,title,description,creator,copyright,credit,keywords,rating,software,date_created,city,country,web_statement,digital_source_type,ai_generator,ai_model,ai_prompt,ai_seed,allow_ai_training\n",
    );
    for info in &infos {
        let kw = info.keywords.join("; ");
        let rating = info.rating.map(|r| r.to_string()).unwrap_or_default();
        let allow_ai = info
            .allow_ai_training
            .map(|b| b.to_string())
            .unwrap_or_default();
        let row = [
            info.path.as_str(),
            info.file_name.as_str(),
            info.title.as_deref().unwrap_or(""),
            info.description.as_deref().unwrap_or(""),
            info.creator.as_deref().unwrap_or(""),
            info.copyright.as_deref().unwrap_or(""),
            info.credit.as_deref().unwrap_or(""),
            kw.as_str(),
            rating.as_str(),
            info.software.as_deref().unwrap_or(""),
            info.date_created.as_deref().unwrap_or(""),
            info.city.as_deref().unwrap_or(""),
            info.country.as_deref().unwrap_or(""),
            info.web_statement.as_deref().unwrap_or(""),
            info.digital_source_type.as_str(),
            info.ai_generator.as_deref().unwrap_or(""),
            info.ai_model.as_deref().unwrap_or(""),
            info.ai_prompt.as_deref().unwrap_or(""),
            info.ai_seed.as_deref().unwrap_or(""),
            allow_ai.as_str(),
        ];
        let escaped: Vec<String> = row.iter().map(|f| csv_escape(f)).collect();
        out.push_str(&escaped.join(","));
        out.push('\n');
    }
    if let Some(parent) = output_csv.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(output_csv, out.as_bytes())?;
    Ok((infos.len(), out.len() as u64))
}

/// Bulk-imports edited photo metadata & AI provenance tags from CSV losslessly in parallel.
pub fn import_image_meta_csv(csv_path: &Path) -> Result<BatchMetaWriteResult> {
    let raw = std::fs::read_to_string(csv_path)?;
    let mut lines = raw.lines().filter(|l| !l.trim().is_empty());
    let Some(header_line) = lines.next() else {
        return Ok(BatchMetaWriteResult {
            updated: 0,
            failed: Vec::new(),
        });
    };
    let headers: Vec<String> = parse_csv_row(header_line)
        .into_iter()
        .map(|h| h.trim().to_ascii_lowercase())
        .collect();
    let col = |name: &str| headers.iter().position(|h| h == name);
    let Some(path_idx) = col("path") else {
        return Err(WandelError::ImageEncode(
            "CSV must include a 'path' column".into(),
        ));
    };

    let rows: Vec<Vec<String>> = lines.map(parse_csv_row).collect();
    let results: Vec<(String, Result<()>)> = rows
        .into_par_iter()
        .filter_map(|cols| {
            let p_str = cols.get(path_idx)?.trim().to_string();
            if p_str.is_empty() {
                return None;
            }
            let get_str = |name: &str| -> FieldPatch<String> {
                col(name)
                    .and_then(|i| cols.get(i))
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .map_or(FieldPatch::Keep, |s| FieldPatch::Set(s.to_string()))
            };
            let keywords = col("keywords")
                .and_then(|i| cols.get(i))
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map_or(FieldPatch::Keep, |s| {
                    FieldPatch::Set(
                        s.split([';', ','])
                            .map(|k| k.trim().to_string())
                            .filter(|k| !k.is_empty())
                            .collect(),
                    )
                });
            let rating = col("rating")
                .and_then(|i| cols.get(i))
                .and_then(|s| s.trim().parse::<u8>().ok())
                .map_or(FieldPatch::Keep, |r| FieldPatch::Set(r.min(5)));
            let digital_source_type = col("digital_source_type")
                .and_then(|i| cols.get(i))
                .map(|s| s.trim())
                .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("unspecified"))
                .map_or(FieldPatch::Keep, |s| {
                    FieldPatch::Set(DigitalSourceType::from_iptc_uri(s))
                });
            let allow_ai_training = col("allow_ai_training")
                .and_then(|i| cols.get(i))
                .map(|s| s.trim().to_ascii_lowercase())
                .and_then(|s| match s.as_str() {
                    "true" | "1" | "yes" => Some(FieldPatch::Set(true)),
                    "false" | "0" | "no" => Some(FieldPatch::Set(false)),
                    _ => None,
                })
                .unwrap_or(FieldPatch::Keep);

            let patch = ImageMetaPatch {
                title: get_str("title"),
                description: get_str("description"),
                creator: get_str("creator"),
                copyright: get_str("copyright"),
                credit: get_str("credit"),
                keywords,
                rating,
                software: get_str("software"),
                date_created: get_str("date_created"),
                city: get_str("city"),
                country: get_str("country"),
                web_statement: get_str("web_statement"),
                digital_source_type,
                ai_generator: get_str("ai_generator"),
                ai_model: get_str("ai_model"),
                ai_prompt: get_str("ai_prompt"),
                ai_seed: get_str("ai_seed"),
                allow_ai_training,
                custom_tags: FieldPatch::Keep,
                strip_exif_gps: false,
            };
            let res = apply_meta_patch_single(Path::new(&p_str), &patch);
            Some((p_str, res))
        })
        .collect();

    Ok(collect_meta_results(results))
}

/// Auto-detected AI generation parameters extracted from PNG `tEXt` chunks (Automatic1111, Forge, ComfyUI, Midjourney, Flux).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedAiParams {
    pub generator: Option<String>,
    pub model: Option<String>,
    pub prompt: Option<String>,
    pub seed: Option<String>,
}

/// Inspect raw PNG `tEXt` chunks for Stable Diffusion / Automatic1111 / ComfyUI / Midjourney generation parameters.
pub fn extract_png_ai_params(path: &Path) -> Option<DetectedAiParams> {
    let data = std::fs::read(path).ok()?;
    if data.len() < 8 || &data[..8] != PNG_SIG {
        return None;
    }

    let mut texts: Vec<(String, String)> = Vec::new();
    let mut pos = 8usize;
    while pos + 12 <= data.len() {
        let len =
            u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        let ctype = &data[pos + 4..pos + 8];
        let payload_start = pos + 8;
        let payload_end = payload_start.checked_add(len)?;
        if payload_end + 4 > data.len() {
            break;
        }
        if ctype == b"tEXt" {
            let payload = &data[payload_start..payload_end];
            if let Some(nul) = payload.iter().position(|&b| b == 0) {
                let key = String::from_utf8_lossy(&payload[..nul]).to_string();
                let val = String::from_utf8_lossy(&payload[nul + 1..]).to_string();
                texts.push((key, val));
            }
        }
        pos = payload_end + 4;
    }

    let mut out = DetectedAiParams::default();
    let mut found = false;

    for (key, val) in &texts {
        let low = key.to_ascii_lowercase();
        if low == "parameters" {
            found = true;
            out.generator = Some("Stable Diffusion / A1111".into());
            // Split prompt before "Negative prompt:" or "Steps:"
            let prompt_end = val
                .find("\nNegative prompt:")
                .or_else(|| val.find("\nSteps:"))
                .unwrap_or(val.len());
            let prompt_txt = val[..prompt_end].trim();
            if !prompt_txt.is_empty() {
                out.prompt = Some(prompt_txt.to_string());
            }
            for segment in val.split([',', '\n']) {
                let s = segment.trim();
                if let Some(rest) = s.strip_prefix("Seed:") {
                    let seed = rest.trim();
                    if !seed.is_empty() {
                        out.seed = Some(seed.to_string());
                    }
                } else if let Some(rest) = s.strip_prefix("Model:") {
                    let model = rest.trim();
                    if !model.is_empty() {
                        out.model = Some(model.to_string());
                    }
                }
            }
        } else if low == "prompt" && val.trim_start().starts_with('{') {
            found = true;
            if out.generator.is_none() {
                out.generator = Some("ComfyUI".into());
            }
            if out.prompt.is_none() {
                out.prompt = Some(val.chars().take(500).collect());
            }
        } else if low == "description" && val.contains("Job ID:") {
            found = true;
            out.generator = Some("Midjourney".into());
            out.prompt = Some(val.trim().to_string());
        } else if low == "software" {
            let vlow = val.to_ascii_lowercase();
            if vlow.contains("midjourney")
                || vlow.contains("novelai")
                || vlow.contains("comfyui")
                || vlow.contains("invokeai")
                || vlow.contains("flux")
            {
                found = true;
                out.generator = Some(val.trim().to_string());
            }
        }
    }

    if found {
        Some(out)
    } else {
        None
    }
}

/// Auto-detect PNG AI generation parameters (`tEXt`) across 1 or N images and write standardized IPTC XMP AI provenance tags losslessly.
pub fn auto_detect_and_apply_ai_meta_batch(paths: &[PathBuf]) -> BatchMetaWriteResult {
    let results: Vec<(String, Result<()>)> = paths
        .par_iter()
        .map(|p| {
            let p_str = p.to_string_lossy().into_owned();
            let Some(det) = extract_png_ai_params(p) else {
                return (
                    p_str,
                    Err(WandelError::ImageEncode(
                        "No AI PNG tEXt parameters found".into(),
                    )),
                );
            };
            let patch = ImageMetaPatch {
                digital_source_type: FieldPatch::Set(DigitalSourceType::TrainedAlgorithmicMedia),
                ai_generator: det.generator.map_or(FieldPatch::Keep, FieldPatch::Set),
                ai_model: det.model.map_or(FieldPatch::Keep, FieldPatch::Set),
                ai_prompt: det.prompt.map_or(FieldPatch::Keep, FieldPatch::Set),
                ai_seed: det.seed.map_or(FieldPatch::Keep, FieldPatch::Set),
                ..Default::default()
            };
            (p_str, apply_meta_patch_single(p, &patch))
        })
        .collect();
    collect_meta_results(results)
}

/// Preview entry for batch renaming photos from their embedded metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageRenamePreview {
    pub path: String,
    pub old_name: String,
    pub new_name: String,
    pub changed: bool,
}

fn sanitize_filename_token(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            out.push('_');
        } else if !c.is_control() {
            out.push(c);
        }
    }
    out.trim().to_string()
}

fn render_image_rename_pattern(pattern: &str, info: &ImageMetaInfo, seq: usize) -> String {
    let date = sanitize_filename_token(info.date_created.as_deref().unwrap_or("undated"));
    let creator = sanitize_filename_token(info.creator.as_deref().unwrap_or("unknown"));
    let title = sanitize_filename_token(info.title.as_deref().unwrap_or("photo"));
    let city = sanitize_filename_token(info.city.as_deref().unwrap_or(""));
    let country = sanitize_filename_token(info.country.as_deref().unwrap_or(""));
    let source = info.digital_source_type.as_str();

    let mut out = pattern
        .replace("{date}", &date)
        .replace("{creator}", &creator)
        .replace("{title}", &title)
        .replace("{city}", &city)
        .replace("{country}", &country)
        .replace("{source}", source)
        .replace("{seq:04}", &format!("{:04}", seq))
        .replace("{seq:03}", &format!("{:03}", seq))
        .replace("{seq:02}", &format!("{:02}", seq))
        .replace("{seq}", &seq.to_string());

    while out.contains("__") {
        out = out.replace("__", "_");
    }
    out = out.trim_matches([' ', '_', '-']).to_string();
    if out.is_empty() {
        format!("photo_{:03}", seq)
    } else {
        out
    }
}

/// Preview renaming 1 or N photos from their embedded metadata without touching disk.
pub fn preview_rename_images_from_meta(
    paths: &[PathBuf],
    pattern: &str,
) -> Result<Vec<ImageRenamePreview>> {
    let infos = read_image_meta_batch(paths);
    let mut previews = Vec::with_capacity(infos.len());
    for (idx, info) in infos.iter().enumerate() {
        let p = Path::new(&info.path);
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("jpg");
        let stem = render_image_rename_pattern(pattern, info, idx + 1);
        let new_name = format!("{}.{}", stem, ext);
        let changed = new_name != info.file_name;
        previews.push(ImageRenamePreview {
            path: info.path.clone(),
            old_name: info.file_name.clone(),
            new_name,
            changed,
        });
    }
    Ok(previews)
}

/// Rename 1 or N photos on disk using their embedded metadata pattern, returning `(old_path, new_path)` pairs.
pub fn apply_rename_images_from_meta(
    paths: &[PathBuf],
    pattern: &str,
) -> Result<Vec<(PathBuf, PathBuf)>> {
    let previews = preview_rename_images_from_meta(paths, pattern)?;
    let mut renamed = Vec::new();
    for prev in previews {
        if !prev.changed {
            continue;
        }
        let old_path = PathBuf::from(&prev.path);
        let parent = old_path.parent().unwrap_or_else(|| Path::new("."));
        let mut candidate = parent.join(&prev.new_name);
        if candidate.exists() && candidate != old_path {
            let stem = candidate
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("photo")
                .to_string();
            let ext = candidate
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("jpg")
                .to_string();
            let mut n = 2usize;
            while candidate.exists() {
                candidate = parent.join(format!("{}_{}.{}", stem, n, ext));
                n += 1;
            }
        }
        std::fs::rename(&old_path, &candidate)?;
        renamed.push((old_path, candidate));
    }
    Ok(renamed)
}
