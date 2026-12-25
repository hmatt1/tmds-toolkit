//! Every file that `tmds` writes itself goes through here, so that no command can write over somebody's game or save ([`tmds_rpc::never_over`]). What `tmds call`
//! and its like write goes through `tmds-rpc`, which asks the same function.

use std::path::Path;

use tmds_rpc::never_over;

use crate::Result;

/// Writes for one command.
pub struct Writer<'a> {
    /// What the command reads.
    inputs: Vec<&'a Path>,
}

impl<'a> Writer<'a> {
    pub fn new(inputs: impl IntoIterator<Item = &'a Path>) -> Self {
        let inputs = inputs.into_iter().collect();
        Self { inputs }
    }

    fn look(&self, at: &Path) -> Result<()> {
        never_over(at, &self.inputs)
            .map_err(|why| format!("{}: {why}, also not with --force", at.display()).into())
    }

    /// Before anything is worked out for a single file: whether it can be written.
    ///
    /// # Errors
    /// It never can, or something is there and nobody has said `--force`.
    pub fn look_first(&self, at: &Path, force: bool) -> Result<()> {
        self.look(at)?;
        if at.exists() && !force {
            return Err(format!("{} exists already; --force writes over it", at.display()).into());
        }
        Ok(())
    }

    /// # Errors
    /// It never can be, or the system does not write it.
    pub fn write(&self, at: &Path, bytes: &[u8]) -> Result<()> {
        // Looked at once more: much time may have gone by.
        self.look(at)?;
        std::fs::write(at, bytes).map_err(|e| format!("writing {}: {e}", at.display()).into())
    }
}
