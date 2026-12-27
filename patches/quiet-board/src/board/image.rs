//! Image IDs and embedded data from Excalidraw data/blob.ts at 3a317b5,
//! via Quiet MD.

use base64::Engine;

pub fn generate_id_from_file(bytes: &[u8]) -> String { sha1_smol::Sha1::from(bytes).digest().to_string() }

/// `getDataURL_sync`.
pub fn get_data_url(bytes: &[u8], mime_type: &str) -> String {
    format!("data:{mime_type};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
}
