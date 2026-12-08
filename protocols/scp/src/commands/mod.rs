pub(crate) use porthmos_vfs::posix::{
    append, chmod, create, failure, free_space, list, mkdir, read_from, remove, remove_dir, remove_tree, rename, stat,
    touch,
};
use porthmos_vfs::{VfsPath, shell_quote};

pub(crate) const PROBE: &str =
    "printf 'porthmos\\n%s\\n' \"$HOME\"; if command -v scp >/dev/null 2>&1; then echo scp; fi";
pub(crate) const PROBE_MARKER: &str = "porthmos";

fn quoted(path: &VfsPath) -> String {
    shell_quote(&path.to_string_lossy())
}

pub(crate) fn scp_source(path: &VfsPath) -> String {
    format!("scp -f -- {}", quoted(path))
}

pub(crate) fn scp_sink(path: &VfsPath) -> String {
    format!(": > {} && scp -t -- {}", quoted(path), quoted(path))
}

#[cfg(test)]
mod tests;
