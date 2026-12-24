//! Texture paths from Fallout 4 and 76 `.bgsm` (lit) and `.bgem` (effect)
//! materials. The layout was checked against those of Fallout 4 (version 2);
//! the branches for later versions are untested.

use std::convert::TryInto;

use super::mat::MatTextureSet;

/// Whether a normalized path names one of these materials.
pub(crate) fn is_material(path: &str) -> bool {
    path.ends_with(".bgsm") || path.ends_with(".bgem")
}

/// Data-relative path of a material. Shader names can lack the `materials/`
/// folder, or start with a path on the machine that exported the model.
pub(super) fn material_path(name: &str) -> String {
    match name.rfind("materials/") {
        Some(at) => name[at..].to_string(),
        None => format!("materials/{}", name),
    }
}

/// `None` when `bytes` are not such a material, or are cut short.
pub(super) fn texture_set(bytes: &[u8]) -> Option<MatTextureSet> {
    let effect = match bytes.get(..4)? {
        b"BGSM" => false,
        b"BGEM" => true,
        _ => return None,
    };
    let version = u32_at(bytes, 4)?;
    // Tile flags, UV offset and scale, alpha, blend mode, alpha test, eleven
    // flags and the refraction power end at byte 57. Then come environment
    // mapping and its scale, or from version 10 a depth bias, and greyscale to
    // palette, with the write masks from version 6.
    let mut at = 57 + if version < 10 { 5 } else { 1 } + if version < 6 { 1 } else { 2 };
    let mut next = || {
        let length = u32_at(bytes, at)? as usize;
        let start = at + 4;
        let text = bytes.get(start..start.checked_add(length)?)?;
        at = start + length;
        Some(texture_path(&String::from_utf8_lossy(text)))
    };
    let albedo = next()?;
    if effect {
        // The greyscale palette and environment map come before the normal map.
        next()?;
        next()?;
    }
    let normal = next()?;
    Some(MatTextureSet {
        albedo,
        normal,
        ..Default::default()
    })
}

/// Paths in materials leave out the `textures/` folder.
fn texture_path(text: &str) -> Option<String> {
    let path = text
        .trim_end_matches('\0')
        .to_lowercase()
        .replace('\\', "/");
    if path.is_empty() {
        None
    } else if path.starts_with("textures/") || path.starts_with("data/") {
        Some(path)
    } else {
        Some(format!("textures/{}", path))
    }
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let bytes = bytes.get(at..at.checked_add(4)?)?;
    bytes.try_into().ok().map(u32::from_le_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn material(magic: &[u8], version: u32, header: usize, textures: &[&str]) -> Vec<u8> {
        let mut bytes = magic.to_vec();
        bytes.extend(version.to_le_bytes());
        bytes.resize(header, 0);
        for texture in textures {
            bytes.extend((texture.len() as u32 + 1).to_le_bytes());
            bytes.extend(texture.as_bytes());
            bytes.push(0);
        }
        bytes
    }

    #[test]
    fn reads_lit_and_effect_materials() {
        let bytes = material(b"BGSM", 2, 63, &["Set\\A_d.DDS", "Textures\\Set/A_n.dds"]);
        let lit = texture_set(&bytes).unwrap();
        assert_eq!(lit.albedo.as_deref(), Some("textures/set/a_d.dds"));
        assert_eq!(lit.normal.as_deref(), Some("textures/set/a_n.dds"));

        let bytes = material(b"BGEM", 2, 63, &["a.dds", "", "cube.dds", ""]);
        let effect = texture_set(&bytes).unwrap();
        assert_eq!(effect.albedo.as_deref(), Some("textures/a.dds"));
        assert_eq!(effect.normal, None);
    }

    #[test]
    fn rejects_other_and_truncated_files() {
        assert!(texture_set(b"{}").is_none());
        let whole = material(b"BGSM", 2, 63, &["a.dds", "b.dds"]);
        assert!(texture_set(&whole).is_some());
        for length in 0..whole.len() {
            assert!(texture_set(&whole[..length]).is_none());
        }
        let mut huge = whole;
        huge[63..67].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(texture_set(&huge).is_none());
    }

    #[test]
    fn finds_the_data_relative_path() {
        assert_eq!(material_path("a/b.bgsm"), "materials/a/b.bgsm");
        assert_eq!(
            material_path("c:/build/data/materials/a.bgsm"),
            "materials/a.bgsm"
        );
    }
}
