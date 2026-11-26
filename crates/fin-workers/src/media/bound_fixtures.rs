//! Test fixtures of [`Inputs`]: inputs bound as `--replay` binds them, or with one place
//! replaced.

use std::path::Path;
use std::sync::Arc;

use fin_media::jobs::{Bound, BoundFile, InputBinding, InputName, JobInputs, Scheme};

#[cfg(unix)]
use super::FileInput;
use super::{DirInput, Inputs, Place, absent, bind_replay};

impl Inputs {
    /// `names` listed and bound as `--replay` binds them from the job directory `root`.
    #[cfg_attr(not(unix), expect(dead_code, reason = "its tests are unix-only"))]
    pub(crate) fn replayed(names: &[InputName], root: &Path) -> Inputs {
        use fin_media::jobs::{CacheEntry, InputSource, JobInput};
        let list = JobInputs::new(
            names
                .iter()
                .map(|n| JobInput {
                    name: n.clone(),
                    kind: n.kind(),
                    source: match n.scheme() {
                        Scheme::Cache => InputSource::Cache {
                            key: n.id().into(),
                            entry: CacheEntry::Pcm48,
                        },
                        Scheme::Fonts => InputSource::Fonts {},
                        _ => InputSource::Asset {
                            asset: n.id().into(),
                            location: None,
                            legacy: true,
                        },
                    },
                    identity: None,
                })
                .collect(),
        );
        Inputs {
            places: Arc::new(bind_replay(&list, root)),
            list: Arc::new(list),
        }
    }

    /// These inputs with `name` bound to the directory `dir`.
    pub(crate) fn with_dir(&self, name: &InputName, dir: &Path) -> Inputs {
        let mut places = (*self.places).clone();
        places.insert(name.clone(), Place::Dir(DirInput::at(dir.to_path_buf())));
        Inputs {
            places: Arc::new(places),
            list: self.list.clone(),
        }
    }

    /// These inputs with `name` absent for `why`.
    pub(crate) fn with_absent(&self, name: &InputName, why: Option<&str>) -> Inputs {
        let mut places = (*self.places).clone();
        places.insert(name.clone(), absent(why));
        Inputs {
            places: Arc::new(places),
            list: self.list.clone(),
        }
    }

    /// These inputs with `name` bound to the file `f` (its one test is Unix-only).
    #[cfg(unix)]
    pub(crate) fn with_file(&self, name: &InputName, f: BoundFile) -> Inputs {
        let mut places = (*self.places).clone();
        places.insert(name.clone(), Place::File(FileInput::at(f)));
        Inputs {
            places: Arc::new(places),
            list: self.list.clone(),
        }
    }
}

/// Inputs binding each asset's original (`None`: absent, not found), for tests.
pub(crate) fn inputs_for(assets: &[(fin_media::jobs::ManifestAsset, Option<BoundFile>)]) -> Inputs {
    let mut b = InputBinding::new();
    for (a, f) in assets {
        let bound = f.clone().map_or(Bound::absent(None), Bound::Present);
        b.inputs.insert(a.input.clone(), bound);
    }
    Inputs::of(b)
}
