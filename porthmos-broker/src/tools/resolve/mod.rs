use porthmos_vfs::CommandOutput;

use super::{failed, plain_text, run};
use crate::quote::shell_quote;
use crate::tool::{ToolContext, ToolError};

const PREVIEW_PATH: &str = "<resolved path>";
const READ_FOLLOWS: &str = "the read command follows once the server has resolved the path: ";

pub(super) struct Resolved {
    pub path: String,
    pub output: CommandOutput,
}

fn resolve_script(path: &str) -> String {
    format!(
        "p={}; if r=$(readlink -f -- \"$p\" 2>/dev/null) && [ -n \"$r\" ]; then printf '%s\\n' \"$r\"; elif r=$(realpath -- \"$p\" 2>/dev/null) && [ -n \"$r\" ]; then printf '%s\\n' \"$r\"; else case \"$p\" in */) false;; *) [ ! -L \"$p\" ] && d=$(cd -P -- \"$(dirname -- \"$p\")\" 2>/dev/null && pwd -P) && r=\"${{d%/}}/$(basename -- \"$p\")\" && [ ! -L \"$r\" ] && printf '%s\\n' \"$r\";; esac; fi",
        shell_quote(path)
    )
}

pub(super) fn preview(path: &str, read: impl FnOnce(&str) -> String) -> String {
    format!("{}\n{READ_FOLLOWS}{}", resolve_script(path), read(PREVIEW_PATH))
}

pub(super) async fn read_resolved(
    context: &ToolContext<'_>, path: &str, read: impl FnOnce(&str) -> String,
) -> Result<Resolved, ToolError> {
    if context.rules.withheld(path) {
        return Err(ToolError::Withheld);
    }
    let resolved = resolved_path(context, path).await?;
    let output = run(context, &read(&shell_quote(&resolved))).await?;
    Ok(Resolved { path: resolved, output })
}

pub(super) async fn resolved_path(context: &ToolContext<'_>, path: &str) -> Result<String, ToolError> {
    let found = run(context, &resolve_script(path)).await?;
    if found.status != Some(0) {
        return Err(failed("the path could not be resolved"));
    }
    let text = plain_text(found.stdout)?;
    let resolved = match text.strip_suffix('\n') {
        Some(resolved) if resolved.starts_with('/') => resolved,
        _ => return Err(failed("the path could not be resolved")),
    };
    if context.rules.withheld(resolved) {
        return Err(ToolError::Withheld);
    }
    Ok(resolved.to_string())
}

#[cfg(test)]
mod tests;
