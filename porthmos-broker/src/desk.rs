use porthmos_vfs::async_trait;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TunnelWay {
    Local,
    Socks,
    Remote,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelRequest {
    pub name: String,
    pub way: TunnelWay,
    pub listen_port: u16,
    pub target: Option<(String, u16)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeskRequest {
    Upload { file: String, folder: String },
    Download { file: String },
    Tunnels,
    OpenTunnel(TunnelRequest),
}

#[async_trait]
pub trait Desk: Send + Sync {
    async fn perform(&self, request: DeskRequest) -> Result<String, String>;
}
