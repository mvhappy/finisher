//! Font pins that follow a font asset's file (plan 7G OD11): when `asset.update` gives a font
//! asset a new file, every pin naming the asset on another file moves to the face of the new
//! file with the pin's family, weight and slope (at the pin's old face index when that is still
//! the same face, else the first such face), read from the new file's probe fields (the
//! op never reads font bytes). An inverse carries the pins it puts back as they were.

use std::collections::BTreeMap;

use serde_json::json;

use crate::error::CoreError;
use crate::model::{FontFace, FontFile, FontPin, FontSource, Project};

/// Whether `pin` names asset `id`.
fn names(pin: &FontPin, id: &str) -> bool {
    matches!(&pin.source, FontSource::Asset { asset } if asset == id)
}

/// `pin` on face `face` of `file`.
fn on_face(pin: &FontPin, file: &FontFile, face: u32, scripts: &[String]) -> FontPin {
    FontPin {
        face,
        sha256: file.sha256.clone(),
        size: file.size,
        format: file.format,
        scripts: scripts.to_vec(),
        ..pin.clone()
    }
}

/// Checks an inverse's pin `given` for `key`: it names asset `id` and a face of `file` with
/// its family, weight and slope (structural, `INVALID_OP`).
fn check_given(id: &str, key: &str, given: &FontPin, file: &FontFile) -> Result<(), CoreError> {
    let face = file.faces.iter().find(|f| f.index == given.face);
    let fits = face.is_some_and(|f| {
        (f.family.as_str(), f.weight, f.italic)
            == (given.family.as_str(), given.weight, given.italic)
    });
    if names(given, id) && given.sha256 == file.sha256 && fits {
        return Ok(());
    }
    Err(CoreError::new(
        "INVALID_OP",
        format!("the pin of {key} that the update of asset {id} puts back is not on its file"),
    )
    .with_details(json!({ "op": "asset.update", "field": "pins", "key": key }))
    .with_fix("send the update without `pins`: only an inverse carries them"))
}

/// The moved pins with their new values (`Ok`), or the keys whose face the file lacks (`Err`).
pub(crate) type Moves = Result<Vec<(String, FontPin)>, Vec<String>>;

/// The pins naming asset `id` that move when its file becomes `file`, each with its new value:
/// `given`'s pin for its key (an inverse's), else the pin on the face of `file` with its
/// family, weight and slope. `Ok(Err(keys))`: the pins whose face `file` lacks.
pub(crate) fn follow(
    project: &Project,
    id: &str,
    file: Option<&FontFile>,
    given: &BTreeMap<String, FontPin>,
) -> Result<Moves, CoreError> {
    let mut moves = Vec::new();
    let mut missing = Vec::new();
    for (key, pin) in &project.fonts.pins {
        if !names(pin, id) || file.is_some_and(|f| f.sha256 == pin.sha256) {
            continue;
        }
        let Some(file) = file else {
            missing.push(key.clone());
            continue;
        };
        if let Some(g) = given.get(key) {
            check_given(id, key, g, file)?;
            moves.push((key.clone(), g.clone()));
            continue;
        }
        // The face at the pin's old index when it is still the same face, else the first.
        let same = |f: &&FontFace| {
            (f.family.as_str(), f.weight, f.italic) == (pin.family.as_str(), pin.weight, pin.italic)
        };
        let at_index = file.faces.iter().filter(same).find(|f| f.index == pin.face);
        let face = at_index.or_else(|| file.faces.iter().find(same));
        match face {
            Some(f) => moves.push((key.clone(), on_face(pin, file, f.index, &f.scripts))),
            None => missing.push(key.clone()),
        }
    }
    Ok(if missing.is_empty() {
        Ok(moves)
    } else {
        Err(missing)
    })
}
