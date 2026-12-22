use chl_util::identifier::CHLIdent;

use crate::module::NamespacePath;

#[derive(Debug, Clone)]
pub struct ImportScope {
    mounts: Vec<(CHLIdent, NamespacePath)>,
}

impl ImportScope {
    pub fn new(mounts: Vec<(CHLIdent, NamespacePath)>) -> Self {
        Self { mounts }
    }

    pub fn resolve(&self, written: &NamespacePath) -> Option<NamespacePath> {
        written.segments().split_first().and_then(|(first, rest)| {
            self.mounts
                .iter()
                .find(|(prefix, _)| prefix == first)
                .map(|(_, target)| target.clone().join(NamespacePath::new(rest.to_vec())))
        })
    }

    pub fn aliases(&self) -> impl Iterator<Item = (NamespacePath, NamespacePath)> + '_ {
        self.mounts
            .iter()
            .map(|(prefix, target)| (NamespacePath::new(vec![prefix.clone()]), target.clone()))
            .filter(|(prefix, target)| prefix != target)
    }
}
