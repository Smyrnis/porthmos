use std::path::{Component, Path};
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use super::resolve::resolved_path;
use super::{PATH_CHARS, bad_arguments, failed, no_arguments, report};
use crate::arguments::{ArgumentError, Arguments};
use crate::caution::Caution;
use crate::desk::{DeskRequest, TunnelRequest, TunnelWay};
use crate::policy::Risk;
use crate::registry::Registry;
use crate::tool::{Tool, ToolContext, ToolError, ToolOutput};

const TRANSFER_SCHEMA: &str = r#"{"type":"object","properties":{"direction":{"type":"string","enum":["upload","download"]},"file":{"type":"string","maxLength":4096,"description":"Absolute path of the file to send: on the user's computer for upload, on the server for download."},"folder":{"type":"string","maxLength":4096,"description":"Upload only: the absolute folder on the server to put the file in."},"verify":{"type":"string","maxLength":2000},"undo":{"type":"string","maxLength":2000}},"required":["direction","file"],"additionalProperties":false}"#;
const TUNNEL_SCHEMA: &str = r#"{"type":"object","properties":{"name":{"type":"string","maxLength":64},"kind":{"type":"string","enum":["local","socks","remote"]},"listen_port":{"type":"integer","minimum":1,"maximum":65535},"host":{"type":"string","maxLength":253},"port":{"type":"integer","minimum":1,"maximum":65535},"verify":{"type":"string","maxLength":2000},"undo":{"type":"string","maxLength":2000}},"required":["name","kind","listen_port"],"additionalProperties":false}"#;
const NO_SCHEMA: &str = r#"{"type":"object","properties":{},"additionalProperties":false}"#;
const WORD_CHARS: usize = 8;
const NAME_CHARS: usize = 64;
const HOST_CHARS: usize = 253;

pub(super) fn register(registry: &mut Registry) {
    registry.register(Arc::new(TransferFile));
    registry.register(Arc::new(CreateTunnel));
    registry.register(Arc::new(InspectTunnel));
}

fn invalid(field: &str) -> ArgumentError {
    ArgumentError::Invalid(field.to_string())
}

async fn perform(context: &ToolContext<'_>, request: DeskRequest) -> Result<ToolOutput, ToolError> {
    let desk = context.desk.ok_or_else(|| failed("this is not available here"))?;
    desk.perform(request).await.map(|text| report(text, false)).map_err(|reason| failed(&reason))
}

fn plain_path<'a>(parsed: &Arguments<'a>, field: &str) -> Result<&'a str, ArgumentError> {
    let path = parsed.text(field, PATH_CHARS)?;
    if path.chars().any(char::is_control) { Err(invalid(field)) } else { Ok(path) }
}

enum Transfer<'a> {
    Upload { file: &'a str, folder: &'a str },
    Download { file: &'a str },
}

fn transfer(arguments: &Value) -> Result<Transfer<'_>, ArgumentError> {
    let parsed = Arguments::new(arguments)?;
    parsed.reject_unknown(&["direction", "file", "folder", "verify", "undo"])?;
    parsed.follow_up()?;
    let file = plain_path(&parsed, "file")?;
    if file.ends_with(['/', '\\']) {
        return Err(invalid("file"));
    }
    match parsed.text("direction", WORD_CHARS)? {
        "upload" => {
            let folder = plain_path(&parsed, "folder")?;
            let local = Path::new(file);
            if !local.is_absolute() || local.components().any(|part| part == Component::ParentDir) {
                return Err(invalid("file"));
            }
            if !folder.starts_with('/') {
                return Err(invalid("folder"));
            }
            Ok(Transfer::Upload { file, folder })
        }
        "download" if parsed.optional_text("folder", PATH_CHARS)?.is_some() => Err(invalid("folder")),
        "download" if file.starts_with('/') => Ok(Transfer::Download { file }),
        "download" => Err(invalid("file")),
        _ => Err(invalid("direction")),
    }
}

pub(crate) struct TransferFile;

#[async_trait]
impl Tool for TransferFile {
    fn name(&self) -> &'static str {
        "transfer_file"
    }

    fn description(&self) -> &'static str {
        "Copy one file between the user's computer and the connected server through the app's transfer queue. Upload takes the file on the user's computer and a folder on the server; download takes a file on the server and puts it in the user's downloads folder. An existing file is never replaced, and files that commonly hold secrets are refused. Always needs the user's approval."
    }

    fn risk(&self) -> Risk {
        Risk::Execute
    }

    fn schema(&self) -> &'static str {
        TRANSFER_SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        Ok(match transfer(arguments)? {
            Transfer::Upload { file, folder } => {
                format!("upload {file} from this computer into the folder {folder} on the server")
            }
            Transfer::Download { file } => {
                format!("download {file} from the server into the downloads folder of this computer")
            }
        })
    }

    fn caution(&self, _arguments: &Value) -> Option<Caution> {
        Some(Caution::Sends)
    }

    fn elevated(&self, _arguments: &Value) -> bool {
        false
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        let request = match transfer(arguments).map_err(bad_arguments)? {
            Transfer::Upload { file, folder } => {
                if context.rules.withheld(&file.replace('\\', "/")) {
                    return Err(ToolError::Withheld);
                }
                if Path::new(file).ancestors().any(Path::is_symlink) {
                    return Err(failed("the path goes through a link; give the real path instead"));
                }
                DeskRequest::Upload { file: file.to_string(), folder: folder.to_string() }
            }
            Transfer::Download { file } => {
                if context.rules.withheld(file) {
                    return Err(ToolError::Withheld);
                }
                if resolved_path(context, file).await? != file {
                    return Err(failed("the path goes through a link; give the real path instead"));
                }
                DeskRequest::Download { file: file.to_string() }
            }
        };
        perform(context, request).await
    }
}

fn tunnel(arguments: &Value) -> Result<TunnelRequest, ArgumentError> {
    let parsed = Arguments::new(arguments)?;
    parsed.reject_unknown(&["name", "kind", "listen_port", "host", "port", "verify", "undo"])?;
    parsed.follow_up()?;
    let name = parsed.text("name", NAME_CHARS)?;
    if name.chars().any(char::is_control) {
        return Err(invalid("name"));
    }
    let way = match parsed.text("kind", WORD_CHARS)? {
        "local" => TunnelWay::Local,
        "socks" => TunnelWay::Socks,
        "remote" => TunnelWay::Remote,
        _ => return Err(invalid("kind")),
    };
    let port = |field: &str| {
        let found = parsed.number(field, 1..=u64::from(u16::MAX))?;
        Ok::<_, ArgumentError>(found.and_then(|port| u16::try_from(port).ok()))
    };
    let listen_port = port("listen_port")?.ok_or_else(|| ArgumentError::Missing("listen_port".to_string()))?;
    let target = match (parsed.optional_text("host", HOST_CHARS)?, port("port")?) {
        (None, None) if way == TunnelWay::Socks => None,
        (Some(host), Some(port)) if way != TunnelWay::Socks => {
            let allowed = |character: char| character.is_ascii_alphanumeric() || ".-_:".contains(character);
            if host.starts_with('-') || !host.chars().all(allowed) {
                return Err(invalid("host"));
            }
            Some((host.to_string(), port))
        }
        _ => return Err(invalid("host or port")),
    };
    Ok(TunnelRequest { name: name.to_string(), way, listen_port, target })
}

fn described(request: &TunnelRequest) -> String {
    let TunnelRequest { name, way, listen_port, target } = request;
    let target = target.as_ref().map_or_else(String::new, |(host, port)| format!("host {host} port {port}"));
    let path = match way {
        TunnelWay::Local => {
            format!("port {listen_port} on this computer forwards to {target} as the server reaches it")
        }
        TunnelWay::Socks => {
            format!("a SOCKS proxy on port {listen_port} of this computer reaches whatever the server can reach")
        }
        TunnelWay::Remote => {
            format!("port {listen_port} on the server forwards to {target} as this computer reaches it")
        }
    };
    format!("save and start the tunnel \"{name}\": {path}")
}

pub(crate) struct CreateTunnel;

#[async_trait]
impl Tool for CreateTunnel {
    fn name(&self) -> &'static str {
        "create_tunnel"
    }

    fn description(&self) -> &'static str {
        "Save a tunnel for this connection and start it. Kind local listens on the user's computer and forwards to host and port reached from the server; socks is a proxy on the user's computer and takes no host or port; remote listens on the server and forwards to host and port reached from the user's computer. All listen on 127.0.0.1 only. Always needs the user's approval."
    }

    fn risk(&self) -> Risk {
        Risk::Execute
    }

    fn schema(&self) -> &'static str {
        TUNNEL_SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        tunnel(arguments).map(|request| described(&request))
    }

    fn caution(&self, _arguments: &Value) -> Option<Caution> {
        Some(Caution::Opens)
    }

    fn elevated(&self, _arguments: &Value) -> bool {
        false
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        perform(context, DeskRequest::OpenTunnel(tunnel(arguments).map_err(bad_arguments)?)).await
    }
}

pub(crate) struct InspectTunnel;

#[async_trait]
impl Tool for InspectTunnel {
    fn name(&self) -> &'static str {
        "inspect_tunnel"
    }

    fn description(&self) -> &'static str {
        "List the saved tunnels of this connection with where each listens, where it leads and whether it is running."
    }

    fn risk(&self) -> Risk {
        Risk::Read
    }

    fn schema(&self) -> &'static str {
        NO_SCHEMA
    }

    fn preview(&self, arguments: &Value) -> Result<String, ArgumentError> {
        no_arguments(arguments)?;
        Ok("list the saved tunnels of this connection".to_string())
    }

    async fn call(&self, context: &ToolContext<'_>, arguments: &Value) -> Result<ToolOutput, ToolError> {
        no_arguments(arguments).map_err(bad_arguments)?;
        perform(context, DeskRequest::Tunnels).await
    }
}

#[cfg(test)]
mod tests;
